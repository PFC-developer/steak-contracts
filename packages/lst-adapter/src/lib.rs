//! Interface between the LST to xLUNA converter and its issuer adapters. An adapter prices one
//! issuer's LST; the converter holds all custody and accounting.

use cosmwasm_schema::cw_serde;
use cosmwasm_std::{Addr, Uint128};

#[cw_serde]
pub enum AdapterQueryMsg {
    /// Response: `InfoResponse`
    Info {},
    /// What redeeming `amount` of the LST at the issuer would return now. Response:
    /// `RedemptionValueResponse`
    RedemptionValue {
        amount: Uint128,
    },
    /// When the issuer last updated its rate. Response: `RateUpdateResponse`
    RateUpdate {},
}

#[cw_serde]
pub enum AssetRef {
    Cw20(Addr),
    Native(String),
}

#[cw_serde]
pub struct InfoResponse {
    pub version: String,
    /// The issuer's hub contract.
    pub issuer: Addr,
    /// The LST this adapter prices.
    pub receipt: AssetRef,
    /// Whether the adapter can queue and collect redemptions.
    pub redemption_supported: bool,
}

#[cw_serde]
pub struct RedemptionValueResponse {
    /// uluna after known issuer charges, rounded down.
    pub luna: Uint128,
}

#[cw_serde]
pub struct RateUpdateResponse {
    /// Whether the value is computed from the issuer's live state, so it has no age.
    pub live: bool,
    pub height: Option<u64>,
    /// Block time in seconds.
    pub time: Option<u64>,
}
