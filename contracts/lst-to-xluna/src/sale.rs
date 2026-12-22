//! The sale, after intake accepts it: swap, deposit the proceeds, pay the holder. Every step is a
//! `reply_on_success` submessage in one transaction, so any error returns the holder's LST.

use cosmwasm_std::{
    Coin, Decimal, DepsMut, Env, Response, StdResult, SubMsg, Uint128, WasmMsg, to_json_binary,
};
use cw20::Cw20ExecuteMsg;
use pfc_lst_adapter::AssetRef;

use crate::{
    astroport::{Asset, AssetInfo, Cw20HookMsg, MAX_ALLOWED_SPREAD, PairExecuteMsg},
    error::ContractError,
    markets::load_market,
    math::{fee_legs_proceeds, ratio_ceil},
    pledge::deposit_msg,
    quote::preview_deposit,
    state::{ACTIVE_OP, ActiveOp, CONFIG, Market},
};

pub const REPLY_SWAP: u64 = 1;
pub const REPLY_DEPOSIT: u64 = 2;

/// Sell `op.r` through the market's pair.
///
/// The measured output decides whether the sale stands. The pair's own check must never be
/// stricter, or it would refuse sales that qualify, so both parameters round in the sale's favor.
/// Both are always set, because the pair's default allows only 0.5%.
pub fn dispatch_swap(
    market: &Market,
    op: &ActiveOp,
    sim_return: Uint128,
) -> Result<SubMsg, ContractError> {
    let belief_price = Some(ratio_ceil(op.r, sim_return)?);
    let kept = Decimal::checked_from_ratio(op.min_out, sim_return)
        .map_err(|_| ContractError::ZeroDenominator {})?;
    let max_spread = Some(Decimal::one().saturating_sub(kept).min(MAX_ALLOWED_SPREAD));

    let msg = match &market.asset {
        AssetRef::Cw20(token) => WasmMsg::Execute {
            contract_addr: token.to_string(),
            msg: to_json_binary(&Cw20ExecuteMsg::Send {
                contract: market.pair.to_string(),
                amount: op.r,
                msg: to_json_binary(&Cw20HookMsg::Swap {
                    belief_price,
                    max_spread,
                    to: None,
                })?,
            })?,
            funds: vec![],
        },
        AssetRef::Native(denom) => WasmMsg::Execute {
            contract_addr: market.pair.to_string(),
            msg: to_json_binary(&PairExecuteMsg::Swap {
                offer_asset: Asset {
                    info: AssetInfo::native(denom),
                    amount: op.r,
                },
                belief_price,
                max_spread,
                to: None,
            })?,
            funds: vec![Coin {
                denom: denom.clone(),
                amount: op.r,
            }],
        },
    };
    Ok(SubMsg::reply_on_success(msg, REPLY_SWAP))
}

/// Load the operation a reply belongs to. A deposit follows a swap, which sets the principal.
fn load_op(deps: &DepsMut, reply_id: u64) -> Result<ActiveOp, ContractError> {
    let unknown = ContractError::UnknownReply {
        id: reply_id,
    };
    let Some(op) = ACTIVE_OP.may_load(deps.storage)? else {
        return Err(unknown);
    };
    let expected = if op.p.is_zero() {
        REPLY_SWAP
    } else {
        REPLY_DEPOSIT
    };
    if reply_id != expected {
        return Err(unknown);
    }
    Ok(op)
}

/// Measure the sale's output and deposit it, less the fee.
pub fn on_swap_reply(deps: DepsMut, env: Env) -> Result<Response, ContractError> {
    let mut op = load_op(&deps, REPLY_SWAP)?;
    let config = CONFIG.load(deps.storage)?;
    let market = load_market(deps.storage, &op.asset_key)?;
    let balance = |denom: &str| -> StdResult<Uint128> {
        Ok(deps.querier.query_balance(&env.contract.address, denom)?.amount)
    };

    // Only what this sale added counts, whatever the contract already held.
    let d = balance(&config.pledge.bond_denom)?.saturating_sub(op.luna_before);
    if d < op.min_out {
        return Err(ContractError::InsufficientFill {
            min: op.min_out,
            actual: d,
        });
    }
    let (m, p) = fee_legs_proceeds(d)?;
    if p < market.params.min_claim_luna {
        return Err(ContractError::BelowMinClaim {
            min: market.params.min_claim_luna,
            actual: p,
        });
    }

    let (x, ..) = preview_deposit(&deps.querier, &config.pledge, &env, p).map_err(|e| {
        ContractError::PreviewRejected {
            reason: e.to_string(),
        }
    })?;
    if x < op.min_xluna {
        return Err(ContractError::PreviewRejected {
            reason: format!("{x} uxluna is below the signed minimum of {}", op.min_xluna),
        });
    }
    if market.module_fault {
        return Err(ContractError::ModuleFault {});
    }

    op.m = m;
    op.p = p;
    // Measured again here, so nothing that arrived during the swap can pass for a mint.
    op.xluna_before = balance(&config.pledge.receipt_denom)?;
    ACTIVE_OP.save(deps.storage, &op)?;

    let converter = &env.contract.address;
    let deposit =
        deposit_msg(converter, converter, p, op.min_xluna, env.block.height + 1, &op.operation_id);
    Ok(Response::new().add_submessage(SubMsg::reply_on_success(deposit, REPLY_DEPOSIT)))
}
