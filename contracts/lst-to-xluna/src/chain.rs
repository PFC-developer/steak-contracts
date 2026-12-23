use cosmwasm_std::Env;

use crate::error::ContractError;

#[cfg(all(feature = "pledge-rehearsal", feature = "phoenix"))]
compile_error!("features `pledge-rehearsal` and `phoenix` are mutually exclusive");

#[cfg(not(any(feature = "pledge-rehearsal", feature = "phoenix")))]
compile_error!("enable exactly one of the features `pledge-rehearsal` and `phoenix`");

/// The only chain this build runs on.
#[cfg(feature = "phoenix")]
pub const ALLOWED_CHAIN_ID: &str = "phoenix-1";
/// The only chain this build runs on.
#[cfg(not(feature = "phoenix"))]
pub const ALLOWED_CHAIN_ID: &str = "pledgeway-rehearsal-1";

pub fn assert_chain(env: &Env) -> Result<(), ContractError> {
    if env.block.chain_id != ALLOWED_CHAIN_ID {
        return Err(ContractError::WrongChain {
            expected: ALLOWED_CHAIN_ID.to_string(),
            actual: env.block.chain_id.clone(),
        });
    }
    Ok(())
}
