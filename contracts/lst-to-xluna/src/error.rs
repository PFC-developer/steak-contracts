use cosmwasm_std::{StdError, Uint128};
use thiserror::Error;

use crate::quote::SaleUnavailable;

#[derive(Error, Debug, PartialEq)]
pub enum ContractError {
    #[error(transparent)]
    Std(#[from] StdError),

    #[error("wrong chain: this build runs on {expected}, not {actual}")]
    WrongChain {
        expected: String,
        actual: String,
    },

    #[error("unauthorized")]
    Unauthorized {},

    #[error("no pending owner")]
    NoPendingOwner {},

    #[error("the window to accept ownership has expired")]
    OwnershipWindowExpired {},

    #[error("unknown market: {asset}")]
    UnknownMarket {
        asset: String,
    },

    #[error("zero denominator")]
    ZeroDenominator {},

    #[error("the Pledge pool does not match the configured one")]
    PoolIdentityMismatch {},

    #[error("Pledge pool data is for height {actual}, expected {expected}")]
    StalePoolData {
        expected: u64,
        actual: u64,
    },

    #[error("inconsistent Pledge pool data: {reason}")]
    InconsistentPoolData {
        reason: String,
    },

    #[error("inconsistent Pledge deposit preview: {reason}")]
    InconsistentPreview {
        reason: String,
    },

    #[error("Pledge returned an invalid integer for {field}: {value:?}")]
    MalformedPledgeInt {
        field: String,
        value: String,
    },

    #[error("unsupported token")]
    UnsupportedToken {},

    #[error("adapter code {code_id} is not approved")]
    UnapprovedAdapter {
        code_id: u64,
    },

    #[error("the adapter prices a different token")]
    AdapterMismatch {},

    #[error("the pair does not match the asset, uluna and the factory")]
    PairMismatch {},

    #[error("{bps} basis points is above 10,000")]
    InvalidBps {
        bps: u16,
    },

    #[error("abandon_after is below the minimum of {min} seconds")]
    AbandonAfterTooShort {
        min: u64,
    },

    #[error("min_claim_luna is below the minimum of {min}")]
    MinClaimTooLow {
        min: Uint128,
    },

    #[error("intake is paused")]
    IntakePaused {},

    #[error("the market has a module fault")]
    ModuleFault {},

    #[error("this route is disabled")]
    RouteDisabled {},

    #[error("a conversion is in progress")]
    OperationInProgress {},

    #[error("the deadline height has passed")]
    DeadlineExpired {},

    #[error("attach exactly one supported coin, or none to a CW20 conversion")]
    InvalidFunds {},

    #[error("the amount is zero")]
    ZeroAmount {},

    #[error("signed terms version {expected}, but the market is at {current}")]
    StaleTerms {
        expected: u64,
        current: u64,
    },

    #[error("min_xluna and quoted_luna must be signed and positive")]
    MissingSignedTerms {},

    #[error("sale unavailable: {0}")]
    SaleUnavailable(#[from] SaleUnavailable),

    #[error("the sale would return {actual} uluna, below the minimum of {min}")]
    BelowMinSaleOutput {
        min: Uint128,
        actual: Uint128,
    },

    #[error("{actual} uxluna is below the signed minimum of {min}")]
    BelowMinXluna {
        min: Uint128,
        actual: Uint128,
    },

    #[error("the sale returned {actual} uluna, below the minimum of {min}")]
    InsufficientFill {
        min: Uint128,
        actual: Uint128,
    },

    #[error("the principal of {actual} uluna is below the market minimum of {min}")]
    BelowMinClaim {
        min: Uint128,
        actual: Uint128,
    },

    #[error("Pledge would not accept the proceeds: {reason}")]
    PreviewRejected {
        reason: String,
    },

    #[error("the deposit minted no xLUNA")]
    ZeroMint {},

    #[error("the Pledge pool could not be read after the deposit")]
    PoolQueryFailed {},

    #[error("the xLUNA minted is worth less than 99.99% of the principal")]
    ValueBoundFailed {},

    #[error("unexpected reply {id}")]
    UnknownReply {
        id: u64,
    },

    #[error("duplicate identity: {identity}")]
    DuplicateIdentity {
        identity: String,
    },
}
