use cosmwasm_std::{Addr, DepsMut, Env, MessageInfo, Response, Storage, Uint128, from_json};
use cw20::Cw20ReceiveMsg;
use pfc_lst_adapter::AssetRef;

use crate::{
    error::ContractError,
    markets::{asset_key, load_open_market},
    math::{min_sale_output, quote_bound},
    msg::{ConvertParams, Cw20HookMsg, RouteMode},
    quote::evaluate_sale,
    sale::dispatch_swap,
    state::{ACTIVE_OP, ActiveOp, CONFIG, MARKETS, OP_SEQ},
};

/// A CW20 `Send` to the converter. Only the token contract can vouch for the transfer, so the
/// caller must be a registered token.
pub fn receive(
    deps: DepsMut,
    env: Env,
    info: MessageInfo,
    msg: Cw20ReceiveMsg,
) -> Result<Response, ContractError> {
    let Cw20HookMsg::Convert(params) = from_json(&msg.msg)?;
    assert_deadline(&env, &params)?;
    let key = asset_key(&AssetRef::Cw20(info.sender));
    assert_registered(deps.storage, &key)?;
    if !info.funds.is_empty() {
        return Err(ContractError::InvalidFunds {});
    }
    let holder = deps.api.addr_validate(&msg.sender)?;
    accept(deps, env, holder, key, msg.amount, params)
}

/// Conversion of a bank LST, attached as the only coin.
pub fn convert_native(
    deps: DepsMut,
    env: Env,
    info: MessageInfo,
    params: ConvertParams,
) -> Result<Response, ContractError> {
    assert_deadline(&env, &params)?;
    let [coin] = info.funds.as_slice() else {
        return Err(ContractError::InvalidFunds {});
    };
    let key = asset_key(&AssetRef::Native(coin.denom.clone()));
    assert_registered(deps.storage, &key)?;
    accept(deps, env, info.sender, key, coin.amount, params)
}

/// The deadline expires at equality.
fn assert_deadline(env: &Env, params: &ConvertParams) -> Result<(), ContractError> {
    if env.block.height >= params.deadline_height {
        return Err(ContractError::DeadlineExpired {});
    }
    Ok(())
}

fn assert_registered(storage: &dyn Storage, key: &str) -> Result<(), ContractError> {
    if !MARKETS.has(storage, key) {
        return Err(ContractError::UnsupportedToken {});
    }
    Ok(())
}

/// Check the holder's signed terms against the state of this call, then start the sale. The
/// caller has verified that `amount` of the asset arrived from `holder`.
fn accept(
    deps: DepsMut,
    env: Env,
    holder: Addr,
    key: String,
    amount: Uint128,
    params: ConvertParams,
) -> Result<Response, ContractError> {
    if amount.is_zero() {
        return Err(ContractError::ZeroAmount {});
    }
    let config = CONFIG.load(deps.storage)?;
    let market = load_open_market(deps.storage, &key)?;
    if params.expected_terms_version != market.terms_version {
        return Err(ContractError::StaleTerms {
            expected: params.expected_terms_version,
            current: market.terms_version,
        });
    }
    // No market can redeem yet, so `Auto` follows the rules of `SwapOnly` and reverts when the
    // sale does not qualify.
    if params.route == RouteMode::RedeemOnly {
        return Err(ContractError::RouteDisabled {});
    }
    if params.min_xluna.is_zero() || params.quoted_luna.is_zero() {
        return Err(ContractError::MissingSignedTerms {});
    }

    let terms = evaluate_sale(deps.as_ref(), &env, &config, &market, amount)?;
    let quote_floor = quote_bound(params.quoted_luna, market.params.swap_tolerance_bps)?;
    let min_out = min_sale_output(terms.f, quote_floor);
    if terms.d_sim < min_out {
        return Err(ContractError::BelowMinSaleOutput {
            min: min_out,
            actual: terms.d_sim,
        });
    }
    if terms.x < params.min_xluna {
        return Err(ContractError::BelowMinXluna {
            min: params.min_xluna,
            actual: terms.x,
        });
    }

    let id = OP_SEQ.may_load(deps.storage)?.unwrap_or_default() + 1;
    OP_SEQ.save(deps.storage, &id)?;
    let balance = |denom: &str| deps.querier.query_balance(&env.contract.address, denom);
    let op = ActiveOp {
        id,
        holder,
        asset_key: key,
        h: terms.h,
        r: terms.r,
        min_out,
        min_xluna: params.min_xluna,
        luna_before: balance(&config.pledge.bond_denom)?.amount,
        xluna_before: balance(&config.pledge.receipt_denom)?.amount,
        m: Uint128::zero(),
        p: Uint128::zero(),
        // Pledge scopes IDs to the signer and allows 64 bytes, so the contract address is left out.
        operation_id: format!("lst2x-{id}"),
    };
    ACTIVE_OP.save(deps.storage, &op)?;

    Ok(Response::new()
        .add_submessage(dispatch_swap(&market, &op, terms.d_sim)?)
        .add_attribute("action", "lst2x/convert")
        .add_attribute("op_id", id.to_string()))
}
