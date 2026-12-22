//! Wire types for `proto/binding.proto` and Pledge's `tx.proto`, written by hand.
//!
//! Requests and messages are protobuf. Query responses arrive as proto JSON, because wasmd
//! converts them for `QueryRequest::Stargate`: 64-bit integers and `Int`s are strings, 32-bit
//! integers are numbers. The response types ignore unknown fields, so Pledge can add some, and
//! have no defaults, so a missing one is an error.

use serde::{Deserialize, Serialize};

pub const WASM_SNAPSHOT_PATH: &str = "/phoenix.liquidstaking.v1.Query/WasmSnapshot";
pub const DEPOSIT_PREVIEW_PATH: &str = "/phoenix.liquidstaking.v1.Query/DepositPreview";
pub const MSG_DEPOSIT_TYPE_URL: &str = "/phoenix.liquidstaking.v1.MsgDeposit";

#[derive(Clone, PartialEq, prost::Message)]
pub struct QueryWasmSnapshotRequest {}

#[derive(Clone, PartialEq, prost::Message)]
pub struct QueryDepositPreviewRequest {
    #[prost(string, tag = "1")]
    pub depositor: String,
    #[prost(string, tag = "2")]
    pub amount: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct QueryWasmSnapshotResponse {
    pub bond_denom: String,
    pub receipt_denom: String,
    pub delegator_address: String,
    pub reported_backing: String,
    pub b_safe: String,
    pub supply: String,
    pub paused: bool,
    pub deposits_disabled: bool,
    /// Empty when uncapped.
    pub pool_cap: String,
    pub rewards_held: String,
    pub epoch: EpochCapacity,
    pub height: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EpochCapacity {
    pub epoch: String,
    pub supply_at_boundary: String,
    pub max_epoch_mint_bps: u32,
    pub max_epoch_mint_floor: String,
    pub minted: String,
    pub allowance: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct QueryDepositPreviewResponse {
    pub snapshot: QueryWasmSnapshotResponse,
    pub ok: bool,
    /// Empty on success.
    pub codespace: String,
    pub code: u32,
    /// Empty when not computed.
    pub requested: String,
    /// This and the fields below are empty on refusal.
    pub b_hat: String,
    pub s_hat: String,
    pub rate_ceil_bps: String,
}

/// `phoenix.liquidstaking.v1.MsgDeposit` at Pledge `1c0d213`.
#[derive(Clone, PartialEq, prost::Message)]
pub struct MsgDeposit {
    #[prost(string, tag = "1")]
    pub signer: String,
    #[prost(string, tag = "2")]
    pub recipient: String,
    #[prost(message, optional, tag = "3")]
    pub amount: Option<Coin>,
    #[prost(string, tag = "4")]
    pub min_shares: String,
    #[prost(int64, tag = "5")]
    pub deadline_height: i64,
    #[prost(string, tag = "6")]
    pub operation_id: String,
}

/// `cosmos.base.v1beta1.Coin`
#[derive(Clone, PartialEq, prost::Message)]
pub struct Coin {
    #[prost(string, tag = "1")]
    pub denom: String,
    #[prost(string, tag = "2")]
    pub amount: String,
}
