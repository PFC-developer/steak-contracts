//! The sale, after intake accepts it: swap, deposit the proceeds, pay the holder. Every step is a
//! `reply_on_success` submessage in one transaction, so any error returns the holder's LST.

use cosmwasm_std::{
    BankMsg, Coin, Decimal, DepsMut, Env, Event, Response, StdResult, SubMsg, Uint128, WasmMsg,
    to_json_binary,
};
use cw20::Cw20ExecuteMsg;
use pfc_lst_adapter::AssetRef;

use crate::{
    astroport::{Asset, AssetInfo, Cw20HookMsg, MAX_ALLOWED_SPREAD, PairExecuteMsg},
    error::ContractError,
    markets::load_market,
    math::{fee_legs_proceeds, overflow, swap_belief_price, value_bound_ok},
    pledge::{deposit_msg, query_snapshot},
    quote::{SaleUnavailable::OutOfRange, preview_deposit},
    state::{ACTIVE_OP, ActiveOp, CONFIG, FEE_INVENTORY, Market, POOL_GENERATION},
};

pub const REPLY_SWAP: u64 = 1;
pub const REPLY_DEPOSIT: u64 = 2;

/// Sell `op.r` through the market's pair.
///
/// The measured output decides whether the sale stands. The pair's own check is advisory, but its
/// default allows only 0.5%, so both of its parameters are always set, to match `op.min_out`.
pub fn dispatch_swap(
    market: &Market,
    op: &ActiveOp,
    sim_return: Uint128,
) -> Result<SubMsg, ContractError> {
    let ratio = |a, b| {
        Decimal::checked_from_ratio(a, b).map_err(|_| ContractError::SaleUnavailable(OutOfRange))
    };
    let belief_price = Some(swap_belief_price(op.r, sim_return)?);
    let kept = ratio(op.min_out, sim_return)?;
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

/// Verify the mint, pay all of it to the holder and book the fees.
pub fn on_deposit_reply(deps: DepsMut, env: Env) -> Result<Response, ContractError> {
    let op = load_op(&deps, REPLY_DEPOSIT)?;
    let config = CONFIG.load(deps.storage)?;

    let receipt = &config.pledge.receipt_denom;
    let held = deps.querier.query_balance(&env.contract.address, receipt)?.amount;
    let x = held.saturating_sub(op.xluna_before);
    if x.is_zero() {
        return Err(ContractError::ZeroMint {});
    }
    if x < op.min_xluna {
        return Err(ContractError::BelowMinXluna {
            min: op.min_xluna,
            actual: x,
        });
    }
    let pool = query_snapshot(&deps.querier, &config.pledge, &env)
        .map_err(|_| ContractError::PoolQueryFailed {})?;
    if !value_bound_ok(x, pool.b_safe, pool.supply, op.p)? {
        return Err(ContractError::ValueBoundFailed {});
    }

    let mut fees = FEE_INVENTORY.may_load(deps.storage, &op.asset_key)?.unwrap_or_default();
    fees.lst = fees.lst.checked_add(op.h).map_err(overflow)?;
    fees.luna = fees.luna.checked_add(op.m).map_err(overflow)?;
    FEE_INVENTORY.save(deps.storage, &op.asset_key, &fees)?;
    let generation = POOL_GENERATION.may_load(deps.storage)?.unwrap_or_default() + 1;
    POOL_GENERATION.save(deps.storage, &generation)?;
    ACTIVE_OP.remove(deps.storage);

    let payout = BankMsg::Send {
        to_address: op.holder.to_string(),
        amount: vec![Coin {
            denom: receipt.clone(),
            amount: x,
        }],
    };
    let event = Event::new("lst2x/converted")
        .add_attribute("op_id", op.id.to_string())
        .add_attribute("asset", op.asset_key)
        .add_attribute("holder", op.holder)
        .add_attribute("route", "swap")
        .add_attribute("input", op.h.checked_add(op.r).map_err(overflow)?)
        .add_attribute("h", op.h)
        .add_attribute("r", op.r)
        .add_attribute("d", op.m.checked_add(op.p).map_err(overflow)?)
        .add_attribute("m", op.m)
        .add_attribute("p", op.p)
        .add_attribute("x", x)
        .add_attribute("operation_id", op.operation_id);
    Ok(Response::new().add_message(payout).add_event(event))
}
