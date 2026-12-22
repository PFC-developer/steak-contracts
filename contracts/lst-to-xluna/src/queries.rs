use cosmwasm_std::{Deps, Order, StdResult};

use crate::{
    error::ContractError,
    markets::load_market,
    msg::{ApprovedAdapter, ConfigResponse, MarketResponse},
    state::{APPROVED_ADAPTERS, CONFIG, OWNERSHIP},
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
