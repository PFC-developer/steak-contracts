use cosmwasm_std::{Addr, Deps, DepsMut, Order, Response, StdResult, Storage};
use pfc_lst_adapter::{AdapterQueryMsg, AssetRef, InfoResponse};

use crate::{
    astroport::{AssetInfo, FactoryQueryMsg, PairInfo, PairQueryMsg},
    error::ContractError,
    math::{BPS, min_claim_bounds},
    msg::MarketParams,
    state::{APPROVED_ADAPTERS, CONFIG, Config, MARKETS, Market, Qualifications},
};

/// A market's key, as callers name it: `cw20:<address>` or `native:<denom>`.
pub fn asset_key(asset: &AssetRef) -> String {
    match asset {
        AssetRef::Cw20(addr) => format!("cw20:{addr}"),
        AssetRef::Native(denom) => format!("native:{denom}"),
    }
}

pub fn load_market(storage: &dyn Storage, key: &str) -> Result<Market, ContractError> {
    MARKETS.may_load(storage, key)?.ok_or_else(|| ContractError::UnknownMarket {
        asset: key.to_string(),
    })
}

/// Load a market that accepts conversions now.
pub fn load_open_market(storage: &dyn Storage, key: &str) -> Result<Market, ContractError> {
    let market = load_market(storage, key)?;
    assert_open(&CONFIG.load(storage)?, &market)?;
    Ok(market)
}

pub fn assert_open(config: &Config, market: &Market) -> Result<(), ContractError> {
    if config.intake_paused || market.paused {
        return Err(ContractError::IntakePaused {});
    }
    if market.module_fault {
        return Err(ContractError::ModuleFault {});
    }
    if !market.qualified.pricing {
        return Err(ContractError::RouteDisabled {});
    }
    Ok(())
}

/// Register a market, paused and with redemption disabled. The caller checks authority.
pub fn register(
    deps: DepsMut,
    asset: AssetRef,
    adapter: String,
    pair: String,
    decimals: u8,
    pricing: bool,
    params: MarketParams,
) -> Result<Response, ContractError> {
    let config = CONFIG.load(deps.storage)?;
    let asset = validate_asset(deps.as_ref(), &config, asset)?;
    let adapter = deps.api.addr_validate(&adapter)?;
    let pair = deps.api.addr_validate(&pair)?;
    let key = asset_key(&asset);

    assert_unused(deps.storage, &key, &adapter, &pair)?;
    validate_params(&config, &params)?;
    let (adapter_code_id, info) = check_adapter(deps.as_ref(), &adapter, &asset)?;
    let lp = check_pair(deps.as_ref(), &config, &pair, &asset)?;

    let market = Market {
        asset,
        adapter,
        adapter_code_id,
        issuer: info.issuer,
        pair,
        lp,
        decimals,
        qualified: Qualifications {
            pricing,
            holder_redemption: false,
            protocol_redemption: false,
        },
        params,
        terms_version: 1,
        paused: true,
        module_fault: false,
    };
    MARKETS.save(deps.storage, &key, &market)?;

    Ok(Response::new()
        .add_attribute("action", "lst2x/register_market")
        .add_attribute("asset", key)
        .add_attribute("terms_version", "1"))
}

/// Replace a market's parameters. Always advances the terms version, even for a value the market
/// has had before, so a signature over older terms cannot become valid again.
pub fn set_limits(
    deps: DepsMut,
    key: String,
    params: MarketParams,
) -> Result<Response, ContractError> {
    validate_params(&CONFIG.load(deps.storage)?, &params)?;
    let mut market = load_market(deps.storage, &key)?;
    market.params = params;
    market.terms_version += 1;
    MARKETS.save(deps.storage, &key, &market)?;

    Ok(Response::new()
        .add_attribute("action", "lst2x/set_limits")
        .add_attribute("asset", key)
        .add_attribute("terms_version", market.terms_version.to_string()))
}

/// Enable or disable sales. Routes are part of the signed terms, so this always advances the terms
/// version, as `set_limits` does.
pub fn set_pricing(deps: DepsMut, key: String, enabled: bool) -> Result<Response, ContractError> {
    let mut market = load_market(deps.storage, &key)?;
    market.qualified.pricing = enabled;
    market.terms_version += 1;
    MARKETS.save(deps.storage, &key, &market)?;

    Ok(Response::new()
        .add_attribute("action", "lst2x/set_pricing")
        .add_attribute("asset", key)
        .add_attribute("enabled", enabled.to_string())
        .add_attribute("terms_version", market.terms_version.to_string()))
}

pub fn set_paused(deps: DepsMut, key: String, paused: bool) -> Result<Response, ContractError> {
    let mut market = load_market(deps.storage, &key)?;
    if !paused && market.module_fault {
        return Err(ContractError::ModuleFault {});
    }
    market.paused = paused;
    MARKETS.save(deps.storage, &key, &market)?;

    let action = if paused {
        "lst2x/pause"
    } else {
        "lst2x/resume"
    };
    Ok(Response::new().add_attribute("action", action).add_attribute("asset", key))
}

/// Set or clear the module fault. Sudo only. Clearing it leaves the market's pause as it is.
pub fn set_module_fault(
    deps: DepsMut,
    key: String,
    faulty: bool,
) -> Result<Response, ContractError> {
    let mut market = load_market(deps.storage, &key)?;
    market.module_fault = faulty;
    MARKETS.save(deps.storage, &key, &market)?;

    Ok(Response::new()
        .add_attribute("action", "lst2x/set_module_fault")
        .add_attribute("asset", key)
        .add_attribute("faulty", faulty.to_string()))
}

fn validate_asset(deps: Deps, config: &Config, asset: AssetRef) -> Result<AssetRef, ContractError> {
    match asset {
        AssetRef::Cw20(addr) => Ok(AssetRef::Cw20(deps.api.addr_validate(addr.as_str())?)),
        // Neither side of the conversion can be its input.
        AssetRef::Native(denom)
            if denom == config.pledge.bond_denom || denom == config.pledge.receipt_denom =>
        {
            Err(ContractError::UnsupportedToken {})
        },
        native => Ok(native),
    }
}

fn assert_unused(
    storage: &dyn Storage,
    key: &str,
    adapter: &Addr,
    pair: &Addr,
) -> Result<(), ContractError> {
    let markets = MARKETS
        .range(storage, None, None, Order::Ascending)
        .collect::<StdResult<Vec<(String, Market)>>>()?;
    for (other, market) in markets {
        let identity = if other == key {
            key
        } else if market.adapter == *adapter {
            adapter.as_str()
        } else if market.pair == *pair {
            pair.as_str()
        } else {
            continue;
        };
        return Err(ContractError::DuplicateIdentity {
            identity: identity.to_string(),
        });
    }
    Ok(())
}

fn validate_params(config: &Config, params: &MarketParams) -> Result<(), ContractError> {
    for bps in [params.swap_tolerance_bps, params.min_luna_margin_bps] {
        if u128::from(bps) > BPS {
            return Err(ContractError::InvalidBps {
                bps,
            });
        }
    }
    if params.abandon_after < config.min_abandon_after {
        return Err(ContractError::AbandonAfterTooShort {
            min: config.min_abandon_after,
        });
    }
    let (_, _, min) = min_claim_bounds(params.r_max, params.n_val)?;
    if params.min_claim_luna < min {
        return Err(ContractError::MinClaimTooLow {
            min,
        });
    }
    Ok(())
}

/// The adapter must run approved code and price exactly this asset.
fn check_adapter(
    deps: Deps,
    adapter: &Addr,
    asset: &AssetRef,
) -> Result<(u64, InfoResponse), ContractError> {
    let code_id = deps.querier.query_wasm_contract_info(adapter)?.code_id;
    if !APPROVED_ADAPTERS.has(deps.storage, code_id) {
        return Err(ContractError::UnapprovedAdapter {
            code_id,
        });
    }
    let info: InfoResponse = deps.querier.query_wasm_smart(adapter, &AdapterQueryMsg::Info {})?;
    if info.receipt != *asset {
        return Err(ContractError::AdapterMismatch {});
    }
    Ok((code_id, info))
}

/// The pair must hold exactly the asset and uluna, and be the factory's pair for them. Returns
/// its LP token.
fn check_pair(
    deps: Deps,
    config: &Config,
    pair: &Addr,
    asset: &AssetRef,
) -> Result<AssetRef, ContractError> {
    let expected = [AssetInfo::from(asset), AssetInfo::native(&config.pledge.bond_denom)];
    let info: PairInfo = deps.querier.query_wasm_smart(pair, &PairQueryMsg::Pair {})?;
    let listed: PairInfo =
        deps.querier.query_wasm_smart(&config.astroport_factory, &FactoryQueryMsg::Pair {
            asset_infos: expected.to_vec(),
        })?;
    if info.asset_infos.len() != 2
        || !expected.iter().all(|asset| info.asset_infos.contains(asset))
        || info.contract_addr != pair.as_str()
        || listed.contract_addr != pair.as_str()
        || listed.liquidity_token != info.liquidity_token
    {
        return Err(ContractError::PairMismatch {});
    }

    // Bank denoms of LP tokens come from the token factory: `factory/<pair>/<name>`.
    if info.liquidity_token.contains('/') {
        Ok(AssetRef::Native(info.liquidity_token))
    } else {
        Ok(AssetRef::Cw20(deps.api.addr_validate(&info.liquidity_token)?))
    }
}
