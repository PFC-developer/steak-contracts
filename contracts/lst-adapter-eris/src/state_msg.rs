//! The part of the Eris hub interface this adapter reads, copied from `eris::hub` in
//! `erisprotocol/contracts-terra` at `ad7c0cf` (hub 1.8.0, the deployed version).

use cosmwasm_std::{Coin, Decimal, Uint128};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ErisQueryMsg {
    Config {},
    State {},
}

/// Only the field checked at setup.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ErisConfigResponse {
    pub stake_token: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ErisStateResponse {
    pub total_ustake: Uint128,
    /// uluna delegated.
    pub total_uluna: Uint128,
    pub exchange_rate: Decimal,
    pub unlocked_coins: Vec<Coin>,
    pub unbonding: Uint128,
    pub available: Uint128,
    /// Delegated, unbonding and available uluna together.
    pub tvl_uluna: Uint128,
}
