//! The parts of the Astroport pair and factory interfaces the converter uses, defined locally.
//! Response types ignore unknown fields, because deployed pairs differ by version.

use cosmwasm_std::{Decimal, Uint128};
use pfc_lst_adapter::AssetRef;
use serde::{Deserialize, Serialize};

/// The highest `max_spread` a pair accepts.
pub const MAX_ALLOWED_SPREAD: Decimal = Decimal::percent(50);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AssetInfo {
    Token {
        contract_addr: String,
    },
    NativeToken {
        denom: String,
    },
}

impl AssetInfo {
    pub fn native(denom: impl Into<String>) -> Self {
        AssetInfo::NativeToken {
            denom: denom.into(),
        }
    }
}

impl From<&AssetRef> for AssetInfo {
    fn from(asset: &AssetRef) -> Self {
        match asset {
            AssetRef::Cw20(addr) => AssetInfo::Token {
                contract_addr: addr.to_string(),
            },
            AssetRef::Native(denom) => AssetInfo::native(denom),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Asset {
    pub info: AssetInfo,
    pub amount: Uint128,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PairInfo {
    pub asset_infos: Vec<AssetInfo>,
    pub contract_addr: String,
    /// A CW20 address or, for newer pairs, a token factory denom.
    pub liquidity_token: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PairQueryMsg {
    Pair {},
    Simulation {
        offer_asset: Asset,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SimulationResponse {
    /// Output net of commission.
    pub return_amount: Uint128,
    pub spread_amount: Uint128,
    pub commission_amount: Uint128,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum FactoryQueryMsg {
    Pair {
        asset_infos: Vec<AssetInfo>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PairExecuteMsg {
    Swap {
        offer_asset: Asset,
        belief_price: Option<Decimal>,
        max_spread: Option<Decimal>,
        to: Option<String>,
    },
}

/// Sent to the pair inside a CW20 `Send`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Cw20HookMsg {
    Swap {
        belief_price: Option<Decimal>,
        max_spread: Option<Decimal>,
        to: Option<String>,
    },
}
