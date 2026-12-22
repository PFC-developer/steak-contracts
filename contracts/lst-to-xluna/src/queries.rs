use cosmwasm_std::{Coin, Deps, Env, Order, StdResult, Uint128};
use pfc_lst_adapter::AssetRef;

use crate::{
    error::ContractError,
    markets::load_market,
    math::overflow,
    msg::{ApprovedAdapter, BalancesResponse, ConfigResponse, MarketResponse},
    state::{APPROVED_ADAPTERS, CONFIG, FEE_INVENTORY, MARKETS, OWNERSHIP},
};

pub fn config(deps: Deps) -> Result<ConfigResponse, ContractError> {
    let approved_adapters = APPROVED_ADAPTERS
        .range(deps.storage, None, None, Order::Ascending)
        .map(|item| {
            item.map(|(code_id, version)| ApprovedAdapter {
                code_id,
                version,
            })
        })
        .collect::<StdResult<_>>()?;
    Ok(ConfigResponse {
        config: CONFIG.load(deps.storage)?,
        ownership: OWNERSHIP.load(deps.storage)?,
        approved_adapters,
    })
}

pub fn market(deps: Deps, asset: String) -> Result<MarketResponse, ContractError> {
    let market = load_market(deps.storage, &asset)?;
    Ok(MarketResponse {
        terms_version: market.terms_version,
        market,
    })
}

pub fn balances(deps: Deps, env: Env) -> Result<BalancesResponse, ContractError> {
    let pledge = CONFIG.load(deps.storage)?.pledge;
    let mut per_market = vec![];
    let mut luna_fees = Uint128::zero();
    let mut lst_fees = vec![];
    for item in MARKETS.range(deps.storage, None, None, Order::Ascending) {
        let (key, market) = item?;
        let fees = FEE_INVENTORY.may_load(deps.storage, &key)?.unwrap_or_default();
        luna_fees = luna_fees.checked_add(fees.luna).map_err(overflow)?;
        if let AssetRef::Native(denom) = market.asset {
            lst_fees.push((denom, fees.lst));
        }
        per_market.push((key, fees));
    }

    // xLUNA passes through to holders, so none is ever owed or kept.
    let mut accounted =
        vec![(pledge.bond_denom, luna_fees), (pledge.receipt_denom, Uint128::zero())];
    accounted.append(&mut lst_fees);

    let mut holdings = vec![];
    let mut unassigned = vec![];
    let mut deficit = false;
    for (denom, owed) in accounted {
        let held = deps.querier.query_balance(&env.contract.address, &denom)?;
        deficit |= held.amount < owed;
        unassigned.push(Coin {
            denom,
            amount: held.amount.saturating_sub(owed),
        });
        holdings.push(held);
    }
    Ok(BalancesResponse {
        per_market,
        holdings,
        unassigned,
        deficit,
    })
}
