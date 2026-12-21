use cosmwasm_std::{DepsMut, Env, MessageInfo, Response, entry_point};
use cw2::set_contract_version;

use crate::{
    chain::assert_chain,
    error::ContractError,
    msg::InstantiateMsg,
    state::{
        APPROVED_ADAPTERS, CONFIG, Config, MIN_ABANDON_AFTER, MINT_REFUSAL_RECOVERY_DELAY,
        OWNERSHIP, Ownership,
    },
};

pub const CONTRACT_NAME: &str = "crates.io:pfc-lst-to-xluna";
pub const CONTRACT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[entry_point]
pub fn instantiate(
    deps: DepsMut,
    env: Env,
    _info: MessageInfo,
    msg: InstantiateMsg,
) -> Result<Response, ContractError> {
    assert_chain(&env)?;
    set_contract_version(deps.storage, CONTRACT_NAME, CONTRACT_VERSION)?;

    OWNERSHIP.save(deps.storage, &Ownership {
        owner: deps.api.addr_validate(&msg.owner)?,
        pending: None,
    })?;

    CONFIG.save(deps.storage, &Config {
        treasury: deps.api.addr_validate(&msg.treasury)?,
        governance: deps.api.addr_validate(&msg.governance)?,
        astroport_factory: deps.api.addr_validate(&msg.astroport_factory)?,
        pledge: msg.pledge,
        min_pool_backing: msg.min_pool_backing,
        min_abandon_after: MIN_ABANDON_AFTER,
        mint_refusal_recovery_delay: MINT_REFUSAL_RECOVERY_DELAY,
        ownership_accept_window: msg.ownership_accept_window,
        intake_paused: true,
    })?;

    for adapter in msg.approved_adapters {
        if APPROVED_ADAPTERS.has(deps.storage, adapter.code_id) {
            return Err(ContractError::DuplicateIdentity {
                identity: format!("adapter code {}", adapter.code_id),
            });
        }
        APPROVED_ADAPTERS.save(deps.storage, adapter.code_id, &adapter.version)?;
    }

    Ok(Response::new())
}
