use cosmwasm_schema::cw_serde;
use cosmwasm_std::{
    Addr, Binary, Decimal, Deps, DepsMut, Env, MessageInfo, Response, StdError, StdResult, Uint128,
    Uint256, entry_point, to_json_binary,
};
use cw_storage_plus::Item;
use cw2::set_contract_version;
use pfc_lst_adapter::{
    AdapterQueryMsg, AssetRef, InfoResponse, RateUpdateResponse, RedemptionValueResponse,
};
use pfc_steak::hub::{QueryMsg, StateResponse};
use serde::Deserialize;

pub const CONTRACT_NAME: &str = "crates.io:pfc-lst-adapter-steak";
pub const CONTRACT_VERSION: &str = env!("CARGO_PKG_VERSION");

pub const CONFIG: Item<Config> = Item::new("config");

#[cw_serde]
pub struct InstantiateMsg {
    /// The issuer's hub.
    pub hub: String,
    /// The CW20 receipt that hub issues.
    pub token: String,
}

#[cw_serde]
pub struct Config {
    pub hub: Addr,
    pub token: Addr,
}

/// The part of the hub's config checked at setup. Hub versions differ in the other fields.
#[derive(Deserialize)]
struct HubConfig {
    steak_token: String,
    denom: String,
}

#[entry_point]
pub fn instantiate(
    deps: DepsMut,
    _env: Env,
    _info: MessageInfo,
    msg: InstantiateMsg,
) -> StdResult<Response> {
    set_contract_version(deps.storage, CONTRACT_NAME, CONTRACT_VERSION)?;
    let hub = deps.api.addr_validate(&msg.hub)?;
    let token = deps.api.addr_validate(&msg.token)?;

    // A token from another issuer would be sold at this hub's price.
    let hub_config: HubConfig = deps.querier.query_wasm_smart(&hub, &QueryMsg::Config {})?;
    if hub_config.steak_token != token.as_str() {
        return Err(StdError::generic_err("the hub does not issue this token"));
    }
    if hub_config.denom != "uluna" {
        return Err(StdError::generic_err("the hub does not stake uluna"));
    }

    CONFIG.save(deps.storage, &Config {
        hub,
        token,
    })?;
    Ok(Response::new())
}

#[entry_point]
pub fn query(deps: Deps, _env: Env, msg: AdapterQueryMsg) -> StdResult<Binary> {
    match msg {
        AdapterQueryMsg::Info {} => {
            let config = CONFIG.load(deps.storage)?;
            to_json_binary(&InfoResponse {
                version: CONTRACT_VERSION.to_string(),
                issuer: config.hub,
                receipt: AssetRef::Cw20(config.token),
                redemption_supported: false,
            })
        },
        AdapterQueryMsg::RedemptionValue {
            amount,
        } => to_json_binary(&RedemptionValueResponse {
            luna: redemption_value(deps, amount)?,
        }),
        // The hub prices from its live delegations, so the value has no age.
        AdapterQueryMsg::RateUpdate {} => to_json_binary(&RateUpdateResponse {
            live: true,
            height: None,
            time: None,
        }),
    }
}

/// Price against the supply the hub actually uses, excluding swept shares due for burning.
/// Recover that integer supply from the rounded rate, then perform the valuation exactly.
fn redemption_value(deps: Deps, amount: Uint128) -> StdResult<Uint128> {
    let config = CONFIG.load(deps.storage)?;
    let state: StateResponse = deps.querier.query_wasm_smart(config.hub, &QueryMsg::State {})?;
    // At zero supply the hub reports a rate of 1, which prices nothing.
    if state.total_usteak.is_zero() || state.total_native.is_zero() {
        return Err(StdError::generic_err("the hub has no supply or no backing"));
    }
    let supply = pricing_supply(&state)?;
    let value = amount.full_mul(state.total_native) / supply;
    Ok(value.try_into()?)
}

/// The hub reports q = floor(B * 10^18 / S), where S excludes shares due for burning.
/// Therefore floor(B * 10^18 / (q + 1)) + 1 <= S <= floor(B * 10^18 / q).
/// Intersect with 1..=total_usteak and require exactly one integer. Multiplying the rounded
/// rate by the amount instead could underprice even an ordinary fractional rate by one uluna.
fn pricing_supply(state: &StateResponse) -> StdResult<Uint256> {
    let q = Uint256::from(state.exchange_rate.atomics());
    if q.is_zero() {
        return Err(StdError::generic_err("the hub has a zero exchange rate"));
    }
    let numerator = state.total_native.full_mul(Decimal::one().atomics());
    // Both additions fit Uint256: q came from Uint128 and numerator is at most 188 bits.
    let min = numerator / (q + Uint256::one()) + Uint256::one();
    let max = (numerator / q).min(Uint256::from(state.total_usteak));
    if min != max {
        return Err(StdError::generic_err("the hub's pricing supply is inconsistent or ambiguous"));
    }
    Ok(min)
}
