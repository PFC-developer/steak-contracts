use cosmwasm_std::{
    Binary, Deps, DepsMut, Env, MessageInfo, Reply, Response, Storage, entry_point, to_json_binary,
};
use cw2::{ensure_from_older_version, set_contract_version};

use crate::{
    chain::assert_chain,
    error::ContractError,
    intake, markets, migration,
    msg::{ApprovedAdapter, ExecuteMsg, InstantiateMsg, MigrateMsg, OwnerMsg, QueryMsg, SudoMsg},
    ownership, queries, quote, sale,
    state::{
        ACTIVE_OP, APPROVED_ADAPTERS, CONFIG, Config, MIN_ABANDON_AFTER,
        MINT_REFUSAL_RECOVERY_DELAY, OWNERSHIP, Ownership,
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
        governance: deps.api.addr_validate(&msg.governance)?,
        pauser: msg.pauser.map(|pauser| deps.api.addr_validate(&pauser)).transpose()?,
        astroport_factory: deps.api.addr_validate(&msg.astroport_factory)?,
        pledge: msg.pledge,
        min_pool_backing: msg.min_pool_backing,
        min_abandon_after: MIN_ABANDON_AFTER,
        mint_refusal_recovery_delay: MINT_REFUSAL_RECOVERY_DELAY,
        ownership_accept_window: msg.ownership_accept_window,
        intake_paused: true,
    })?;

    for adapter in msg.approved_adapters {
        approve_adapter(deps.storage, adapter)?;
    }

    Ok(Response::new())
}

#[entry_point]
pub fn execute(
    deps: DepsMut,
    env: Env,
    info: MessageInfo,
    msg: ExecuteMsg,
) -> Result<Response, ContractError> {
    // The pair or a token could call back while a sale is in flight.
    if ACTIVE_OP.exists(deps.storage) {
        return Err(ContractError::OperationInProgress {});
    }
    match msg {
        ExecuteMsg::TransferOwnership {
            new_owner,
        } => {
            ownership::assert_owner(deps.storage, &info.sender)?;
            ownership::transfer(deps, env, new_owner)
        },
        ExecuteMsg::AcceptOwnership {} => ownership::accept(deps, env, info.sender),
        ExecuteMsg::CancelOwnershipTransfer {} => {
            ownership::assert_owner(deps.storage, &info.sender)?;
            ownership::cancel(deps)
        },
        ExecuteMsg::Owner(msg) => {
            match msg {
                OwnerMsg::Pause {
                    ..
                } => ownership::assert_can_pause(deps.storage, &info.sender)?,
                _ => ownership::assert_owner(deps.storage, &info.sender)?,
            }
            execute_owner(deps, env, msg)
        },
        ExecuteMsg::Receive(msg) => intake::receive(deps, env, info, msg),
        ExecuteMsg::Convert(params) => intake::convert_native(deps, env, info, params),
    }
}

#[entry_point]
pub fn reply(deps: DepsMut, env: Env, msg: Reply) -> Result<Response, ContractError> {
    match msg.id {
        sale::REPLY_SWAP => sale::on_swap_reply(deps, env),
        sale::REPLY_DEPOSIT => sale::on_deposit_reply(deps, env),
        id => Err(ContractError::UnknownReply {
            id,
        }),
    }
}

#[entry_point]
pub fn sudo(deps: DepsMut, env: Env, msg: SudoMsg) -> Result<Response, ContractError> {
    match msg {
        SudoMsg::ForceOwner {
            owner,
        } => ownership::force(deps, owner),
        SudoMsg::ApproveAdapterCode {
            code_id,
            version,
        } => {
            approve_adapter(deps.storage, ApprovedAdapter {
                code_id,
                version,
            })?;
            Ok(Response::new()
                .add_attribute("action", "lst2x/approve_adapter_code")
                .add_attribute("code_id", code_id.to_string()))
        },
        SudoMsg::SetModuleFault {
            asset,
            faulty,
        } => markets::set_module_fault(deps, asset, faulty),
        SudoMsg::Owner(msg) => execute_owner(deps, env, msg),
    }
}

/// Move to newer code on the same chain, normalizing legacy config and preserving other state.
#[entry_point]
pub fn migrate(deps: DepsMut, env: Env, _msg: MigrateMsg) -> Result<Response, ContractError> {
    assert_chain(&env)?;
    if ACTIVE_OP.exists(deps.storage) {
        return Err(ContractError::OperationInProgress {});
    }
    let config = migration::load_config(deps.storage)?;
    // Refuses another contract's state and any downgrade.
    let from = ensure_from_older_version(deps.storage, CONTRACT_NAME, CONTRACT_VERSION)?;
    CONFIG.save(deps.storage, &config)?;

    Ok(Response::new()
        .add_attribute("action", "lst2x/migrate")
        .add_attribute("from", from.to_string())
        .add_attribute("to", CONTRACT_VERSION))
}

#[entry_point]
pub fn query(deps: Deps, env: Env, msg: QueryMsg) -> Result<Binary, ContractError> {
    let res = match msg {
        QueryMsg::Config {} => to_json_binary(&queries::config(deps)?),
        QueryMsg::Market {
            asset,
        } => to_json_binary(&queries::market(deps, asset)?),
        QueryMsg::Quote {
            asset,
            amount,
            route,
        } => to_json_binary(&quote::quote(deps, env, asset, amount, route)?),
        QueryMsg::Balances {} => to_json_binary(&queries::balances(deps, env)?),
    };
    Ok(res?)
}

/// Run an owner action. The caller checks authority: `execute` requires the owner, or for a pause
/// the pauser, and only the chain can reach `sudo`.
pub fn execute_owner(deps: DepsMut, _env: Env, msg: OwnerMsg) -> Result<Response, ContractError> {
    match msg {
        OwnerMsg::Pause {
            asset,
        } => set_paused(deps, asset, true),
        OwnerMsg::Resume {
            asset,
        } => set_paused(deps, asset, false),
        OwnerMsg::RegisterMarket {
            asset,
            adapter,
            pair,
            decimals,
            pricing,
            params,
        } => markets::register(deps, asset, adapter, pair, decimals, pricing, params),
        OwnerMsg::SetLimits {
            asset,
            params,
        } => markets::set_limits(deps, asset, params),
        OwnerMsg::SetPricing {
            asset,
            enabled,
        } => markets::set_pricing(deps, asset, enabled),
        OwnerMsg::SetPauser {
            pauser,
        } => set_pauser(deps, pauser),
    }
}

fn set_paused(
    deps: DepsMut,
    asset: Option<String>,
    paused: bool,
) -> Result<Response, ContractError> {
    if let Some(asset) = asset {
        return markets::set_paused(deps, asset, paused);
    }
    CONFIG.update(deps.storage, |mut config| -> Result<_, ContractError> {
        config.intake_paused = paused;
        Ok(config)
    })?;
    let action = if paused {
        "lst2x/pause"
    } else {
        "lst2x/resume"
    };
    Ok(Response::new().add_attribute("action", action))
}

fn set_pauser(deps: DepsMut, pauser: Option<String>) -> Result<Response, ContractError> {
    let pauser = pauser.map(|pauser| deps.api.addr_validate(&pauser)).transpose()?;
    let response = Response::new()
        .add_attribute("action", "lst2x/set_pauser")
        .add_attribute("pauser", pauser.as_ref().map_or("none", |pauser| pauser.as_str()));
    CONFIG.update(deps.storage, |mut config| -> Result<_, ContractError> {
        config.pauser = pauser;
        Ok(config)
    })?;
    Ok(response)
}

fn approve_adapter(
    storage: &mut dyn Storage,
    adapter: ApprovedAdapter,
) -> Result<(), ContractError> {
    if APPROVED_ADAPTERS.has(storage, adapter.code_id) {
        return Err(ContractError::DuplicateIdentity {
            identity: format!("adapter code {}", adapter.code_id),
        });
    }
    APPROVED_ADAPTERS.save(storage, adapter.code_id, &adapter.version)?;
    Ok(())
}
