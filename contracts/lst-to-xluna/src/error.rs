use cosmwasm_std::StdError;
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

    #[error("duplicate identity: {identity}")]
    DuplicateIdentity {
        identity: String,
    },
}
