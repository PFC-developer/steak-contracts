use cosmwasm_std::{StdError, Uint128};
use thiserror::Error;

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

    #[error("duplicate identity: {identity}")]
    DuplicateIdentity {
        identity: String,
    },
}
