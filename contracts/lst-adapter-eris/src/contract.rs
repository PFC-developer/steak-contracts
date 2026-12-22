use cosmwasm_schema::cw_serde;
use cosmwasm_std::{
    Addr, Binary, Deps, DepsMut, Env, MessageInfo, Response, StdError, StdResult, Uint128, Uint256,
    entry_point, to_json_binary,
};
use cw_storage_plus::Item;
use cw2::set_contract_version;
use pfc_lst_adapter::{
    AdapterQueryMsg, AssetRef, InfoResponse, RateUpdateResponse, RedemptionValueResponse,
};

use crate::state_msg::{ErisConfigResponse, ErisQueryMsg, ErisStateResponse};

pub const CONTRACT_NAME: &str = "crates.io:pfc-lst-adapter-eris";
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
    let hub_config: ErisConfigResponse =
        deps.querier.query_wasm_smart(&hub, &ErisQueryMsg::Config {})?;
    if hub_config.stake_token != token.as_str() {
        return Err(StdError::generic_err("the hub does not issue this token"));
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

/// `floor(amount × total_uluna / total_ustake)`, as the hub's `compute_unbond_amount` pays; Eris
/// charges no unbond fee. It ignores `exchange_rate`, a rounded `Decimal`, and `tvl_uluna`, which
/// adds unbonding and idle LUNA not owed to new unbonds.
fn redemption_value(deps: Deps, amount: Uint128) -> StdResult<Uint128> {
    let config = CONFIG.load(deps.storage)?;
    let state: ErisStateResponse =
        deps.querier.query_wasm_smart(config.hub, &ErisQueryMsg::State {})?;
    // At zero supply the hub reports a rate of 1, which prices nothing.
    if state.total_ustake.is_zero() || state.total_uluna.is_zero() {
        return Err(StdError::generic_err("the hub has no supply or no backing"));
    }
    let value = amount.full_mul(state.total_uluna) / Uint256::from(state.total_ustake);
    Ok(value.try_into()?)
}
