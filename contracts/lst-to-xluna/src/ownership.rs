use cosmwasm_std::{Addr, DepsMut, Env, Event, Response, Storage};

use crate::{
    error::ContractError,
    state::{CONFIG, OWNERSHIP, Ownership},
};

pub fn assert_owner(storage: &dyn Storage, sender: &Addr) -> Result<(), ContractError> {
    if OWNERSHIP.load(storage)?.owner != *sender {
        return Err(ContractError::Unauthorized {});
    }
    Ok(())
}

pub fn assert_can_pause(storage: &dyn Storage, sender: &Addr) -> Result<(), ContractError> {
    if CONFIG.load(storage)?.pauser.as_ref() == Some(sender) {
        return Ok(());
    }
    assert_owner(storage, sender)
}

/// Nominate a new owner, replacing any pending nomination. The caller checks authority.
pub fn transfer(deps: DepsMut, env: Env, new_owner: String) -> Result<Response, ContractError> {
    let nominee = deps.api.addr_validate(&new_owner)?;
    let window = CONFIG.load(deps.storage)?.ownership_accept_window;
    let deadline = env.block.height.saturating_add(window);

    let mut ownership = OWNERSHIP.load(deps.storage)?;
    ownership.pending = Some((nominee.clone(), deadline));
    OWNERSHIP.save(deps.storage, &ownership)?;

    Ok(Response::new().add_event(
        Event::new("lst2x/ownership_nominated")
            .add_attribute("owner", ownership.owner)
            .add_attribute("nominee", nominee)
            .add_attribute("last_accept_height", deadline.to_string()),
    ))
}

/// Take ownership as the current nominee, up to and including the deadline block.
pub fn accept(deps: DepsMut, env: Env, sender: Addr) -> Result<Response, ContractError> {
    let Ownership {
        owner: previous_owner,
        pending,
    } = OWNERSHIP.load(deps.storage)?;
    let (nominee, deadline) = pending.ok_or(ContractError::NoPendingOwner {})?;
    if sender != nominee {
        return Err(ContractError::Unauthorized {});
    }
    if env.block.height > deadline {
        return Err(ContractError::OwnershipWindowExpired {});
    }

    set_owner(deps.storage, nominee.clone())?;

    Ok(Response::new().add_event(
        Event::new("lst2x/ownership_accepted")
            .add_attribute("previous_owner", previous_owner)
            .add_attribute("owner", nominee),
    ))
}

/// Clear the pending nomination. The caller checks authority.
pub fn cancel(deps: DepsMut) -> Result<Response, ContractError> {
    let Ownership {
        owner,
        pending,
    } = OWNERSHIP.load(deps.storage)?;
    let (nominee, _) = pending.ok_or(ContractError::NoPendingOwner {})?;

    set_owner(deps.storage, owner.clone())?;

    Ok(Response::new().add_event(
        Event::new("lst2x/ownership_cancelled")
            .add_attribute("owner", owner)
            .add_attribute("nominee", nominee),
    ))
}

/// Replace the owner immediately, without acceptance. Sudo only.
pub fn force(deps: DepsMut, owner: String) -> Result<Response, ContractError> {
    let owner = deps.api.addr_validate(&owner)?;
    let previous_owner = OWNERSHIP.load(deps.storage)?.owner;

    set_owner(deps.storage, owner.clone())?;

    Ok(Response::new().add_event(
        Event::new("lst2x/ownership_forced")
            .add_attribute("previous_owner", previous_owner)
            .add_attribute("owner", owner),
    ))
}

/// Save the owner and drop any pending nomination in the same write.
fn set_owner(storage: &mut dyn Storage, owner: Addr) -> Result<(), ContractError> {
    OWNERSHIP.save(storage, &Ownership {
        owner,
        pending: None,
    })?;
    Ok(())
}
