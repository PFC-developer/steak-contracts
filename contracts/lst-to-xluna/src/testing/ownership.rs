use cosmwasm_std::{Addr, Env, Event, Order, Response, StdResult, testing::mock_info};

use super::helpers::{LST, MockDeps, cw20_lst, default_params, setup, setup_open};
use crate::{
    contract::{execute, sudo},
    error::ContractError,
    msg::{ExecuteMsg, OwnerMsg, SudoMsg},
    state::{APPROVED_ADAPTERS, CONFIG, MARKETS, OWNERSHIP, Ownership},
};

fn exec_at(
    deps: &mut MockDeps,
    env: &Env,
    height: u64,
    sender: &str,
    msg: ExecuteMsg,
) -> Result<Response, ContractError> {
    let mut env = env.clone();
    env.block.height = height;
    execute(deps.as_mut(), env, mock_info(sender, &[]), msg)
}

fn transfer_to(new_owner: &str) -> ExecuteMsg {
    ExecuteMsg::TransferOwnership {
        new_owner: new_owner.to_string(),
    }
}

/// Instantiated at height 1,000 with a window of 10, and "new" nominated in the same block.
fn setup_nominated() -> (MockDeps, Env) {
    let (mut deps, env) = setup();
    exec_at(&mut deps, &env, 1_000, "owner", transfer_to("new")).unwrap();
    (deps, env)
}

fn ownership(deps: &MockDeps) -> Ownership {
    OWNERSHIP.load(&deps.storage).unwrap()
}

fn owned_by(owner: &str) -> Ownership {
    Ownership {
        owner: Addr::unchecked(owner),
        pending: None,
    }
}

#[test]
fn nomination_records_deadline_and_keeps_owner() {
    let (deps, _) = setup_nominated();
    assert_eq!(ownership(&deps), Ownership {
        owner: Addr::unchecked("owner"),
        pending: Some((Addr::unchecked("new"), 1_010)),
    });
}

#[test]
fn accept_within_window_succeeds() {
    let (mut deps, env) = setup_nominated();
    exec_at(&mut deps, &env, 1_005, "new", ExecuteMsg::AcceptOwnership {}).unwrap();
    assert_eq!(ownership(&deps), owned_by("new"));
}

#[test]
fn accept_at_last_eligible_block_succeeds() {
    let (mut deps, env) = setup_nominated();
    exec_at(&mut deps, &env, 1_010, "new", ExecuteMsg::AcceptOwnership {}).unwrap();
    assert_eq!(ownership(&deps), owned_by("new"));
}

#[test]
fn accept_one_block_after_window_fails() {
    let (mut deps, env) = setup_nominated();
    let err = exec_at(&mut deps, &env, 1_011, "new", ExecuteMsg::AcceptOwnership {}).unwrap_err();
    assert_eq!(err, ContractError::OwnershipWindowExpired {});
    assert_eq!(ownership(&deps).owner, Addr::unchecked("owner"));
}

#[test]
fn non_nominee_cannot_accept() {
    let (mut deps, env) = setup_nominated();
    for sender in ["mallory", "owner"] {
        let err =
            exec_at(&mut deps, &env, 1_005, sender, ExecuteMsg::AcceptOwnership {}).unwrap_err();
        assert_eq!(err, ContractError::Unauthorized {});
    }
}

#[test]
fn new_nomination_replaces_pending() {
    let (mut deps, env) = setup_nominated();
    exec_at(&mut deps, &env, 1_004, "owner", transfer_to("other")).unwrap();
    let err = exec_at(&mut deps, &env, 1_005, "new", ExecuteMsg::AcceptOwnership {}).unwrap_err();
    assert_eq!(err, ContractError::Unauthorized {});
    // The replacement gets its own full window.
    exec_at(&mut deps, &env, 1_014, "other", ExecuteMsg::AcceptOwnership {}).unwrap();
    assert_eq!(ownership(&deps), owned_by("other"));
}

#[test]
fn cancel_clears_pending() {
    let (mut deps, env) = setup_nominated();
    exec_at(&mut deps, &env, 1_002, "owner", ExecuteMsg::CancelOwnershipTransfer {}).unwrap();
    assert_eq!(ownership(&deps), owned_by("owner"));
    let err = exec_at(&mut deps, &env, 1_003, "new", ExecuteMsg::AcceptOwnership {}).unwrap_err();
    assert_eq!(err, ContractError::NoPendingOwner {});
    let err = exec_at(&mut deps, &env, 1_003, "owner", ExecuteMsg::CancelOwnershipTransfer {})
        .unwrap_err();
    assert_eq!(err, ContractError::NoPendingOwner {});
}

#[test]
fn only_owner_can_use_owner_entry_points() {
    let (mut deps, env) = setup_nominated();
    let before = ownership(&deps);
    for sender in ["mallory", "new", "deployer", "governance", "pauser"] {
        for msg in [
            transfer_to("mallory"),
            ExecuteMsg::CancelOwnershipTransfer {},
            ExecuteMsg::Owner(OwnerMsg::Resume {
                asset: None,
            }),
        ] {
            let err = exec_at(&mut deps, &env, 1_001, sender, msg).unwrap_err();
            assert_eq!(err, ContractError::Unauthorized {});
        }
    }
    assert_eq!(ownership(&deps), before);
    assert!(CONFIG.load(&deps.storage).unwrap().intake_paused);
}

#[test]
fn sudo_force_owner_clears_pending_within_window() {
    let (mut deps, env) = setup_nominated();
    let force = SudoMsg::ForceOwner {
        owner: "gov_pick".to_string(),
    };
    sudo(deps.as_mut(), env.clone(), force).unwrap();
    assert_eq!(ownership(&deps), owned_by("gov_pick"));

    let err = exec_at(&mut deps, &env, 1_003, "new", ExecuteMsg::AcceptOwnership {}).unwrap_err();
    assert_eq!(err, ContractError::NoPendingOwner {});
    let err = exec_at(&mut deps, &env, 1_003, "owner", transfer_to("owner")).unwrap_err();
    assert_eq!(err, ContractError::Unauthorized {});

    exec_at(&mut deps, &env, 1_004, "gov_pick", transfer_to("next")).unwrap();
    exec_at(&mut deps, &env, 1_014, "next", ExecuteMsg::AcceptOwnership {}).unwrap();
    assert_eq!(ownership(&deps), owned_by("next"));
}

#[test]
fn only_sudo_approves_adapter_code() {
    let (mut deps, env) = setup();
    // Exhaustive on purpose: a new variant must be checked here before it compiles.
    let cannot_approve = |msg: &ExecuteMsg| match msg {
        ExecuteMsg::TransferOwnership {
            ..
        }
        | ExecuteMsg::AcceptOwnership {}
        | ExecuteMsg::CancelOwnershipTransfer {}
        | ExecuteMsg::Owner(
            OwnerMsg::Pause {
                ..
            }
            | OwnerMsg::Resume {
                ..
            }
            | OwnerMsg::RegisterMarket {
                ..
            }
            | OwnerMsg::SetLimits {
                ..
            }
            | OwnerMsg::SetPricing {
                ..
            }
            | OwnerMsg::SetPauser {
                ..
            },
        )
        | ExecuteMsg::Receive(_)
        | ExecuteMsg::Convert(_) => true,
    };
    assert!(cannot_approve(&transfer_to("new")));

    let approve = |code_id| SudoMsg::ApproveAdapterCode {
        code_id,
        version: "1.0.0".to_string(),
    };
    sudo(deps.as_mut(), env.clone(), approve(9)).unwrap();
    // Code IDs are immutable on chain, so approving one twice is a mistake.
    let err = sudo(deps.as_mut(), env, approve(7)).unwrap_err();
    assert!(matches!(err, ContractError::DuplicateIdentity { .. }));

    let adapters = APPROVED_ADAPTERS
        .range(&deps.storage, None, None, Order::Ascending)
        .collect::<StdResult<Vec<_>>>()
        .unwrap();
    assert_eq!(adapters, vec![(7, "0.1.0".to_string()), (9, "1.0.0".to_string())]);
}

/// Every owner action, one of each. Exhaustive on purpose: a new action must be added here.
fn owner_actions(asset: &str) -> Vec<OwnerMsg> {
    let asset = asset.to_string();
    let actions = vec![
        OwnerMsg::Pause {
            asset: Some(asset.clone()),
        },
        OwnerMsg::Resume {
            asset: Some(asset.clone()),
        },
        OwnerMsg::Resume {
            asset: None,
        },
        OwnerMsg::RegisterMarket {
            asset: cw20_lst(),
            adapter: "adapter".to_string(),
            pair: "pair".to_string(),
            decimals: 6,
            pricing: true,
            params: default_params(),
        },
        OwnerMsg::SetLimits {
            asset: asset.clone(),
            params: default_params(),
        },
        OwnerMsg::SetPricing {
            asset,
            enabled: true,
        },
        OwnerMsg::SetPauser {
            pauser: Some("mallory".to_string()),
        },
    ];
    for action in &actions {
        match action {
            OwnerMsg::Pause {
                ..
            }
            | OwnerMsg::Resume {
                ..
            }
            | OwnerMsg::RegisterMarket {
                ..
            }
            | OwnerMsg::SetLimits {
                ..
            }
            | OwnerMsg::SetPricing {
                ..
            }
            | OwnerMsg::SetPauser {
                ..
            } => {},
        }
    }
    actions
}

#[test]
fn pauser_can_only_pause() {
    let (mut deps, env) = setup_open(cw20_lst());
    let global = OwnerMsg::Pause {
        asset: None,
    };
    let err =
        exec_at(&mut deps, &env, 1_001, "mallory", ExecuteMsg::Owner(global.clone())).unwrap_err();
    assert_eq!(err, ContractError::Unauthorized {});
    exec_at(&mut deps, &env, 1_001, "pauser", ExecuteMsg::Owner(global)).unwrap();
    assert!(CONFIG.load(&deps.storage).unwrap().intake_paused);

    for action in owner_actions(LST) {
        let is_pause = matches!(action, OwnerMsg::Pause { .. });
        let result = exec_at(&mut deps, &env, 1_001, "pauser", ExecuteMsg::Owner(action));
        if is_pause {
            result.unwrap();
            assert!(MARKETS.load(&deps.storage, LST).unwrap().paused);
        } else {
            assert_eq!(result.unwrap_err(), ContractError::Unauthorized {});
        }
    }
    for msg in [transfer_to("pauser"), ExecuteMsg::CancelOwnershipTransfer {}] {
        let err = exec_at(&mut deps, &env, 1_001, "pauser", msg).unwrap_err();
        assert_eq!(err, ContractError::Unauthorized {});
    }
}

#[test]
fn owner_and_sudo_replace_the_pauser() {
    let (mut deps, env) = setup();
    let set = |pauser: Option<&str>| OwnerMsg::SetPauser {
        pauser: pauser.map(str::to_string),
    };
    let pause = || {
        ExecuteMsg::Owner(OwnerMsg::Pause {
            asset: None,
        })
    };
    exec_at(&mut deps, &env, 1_001, "owner", ExecuteMsg::Owner(set(Some("second")))).unwrap();
    exec_at(&mut deps, &env, 1_001, "pauser", pause()).unwrap_err();
    exec_at(&mut deps, &env, 1_001, "second", pause()).unwrap();

    sudo(deps.as_mut(), env.clone(), SudoMsg::Owner(set(None))).unwrap();
    exec_at(&mut deps, &env, 1_001, "second", pause()).unwrap_err();
    exec_at(&mut deps, &env, 1_001, "owner", pause()).unwrap();
}

#[test]
fn owner_and_sudo_toggle_global_pause() {
    let (mut deps, env) = setup();
    let resume = OwnerMsg::Resume {
        asset: None,
    };
    let pause = OwnerMsg::Pause {
        asset: None,
    };
    let paused = |deps: &MockDeps| CONFIG.load(&deps.storage).unwrap().intake_paused;

    exec_at(&mut deps, &env, 1_001, "owner", ExecuteMsg::Owner(resume.clone())).unwrap();
    assert!(!paused(&deps));
    exec_at(&mut deps, &env, 1_001, "owner", ExecuteMsg::Owner(pause.clone())).unwrap();
    assert!(paused(&deps));
    sudo(deps.as_mut(), env.clone(), SudoMsg::Owner(resume)).unwrap();
    assert!(!paused(&deps));
    sudo(deps.as_mut(), env, SudoMsg::Owner(pause)).unwrap();
    assert!(paused(&deps));
}

#[test]
fn market_actions_fail_until_the_market_exists() {
    let (mut deps, env) = setup();
    let asset = "uluna_lst".to_string();
    for msg in [
        SudoMsg::SetModuleFault {
            asset: asset.clone(),
            faulty: true,
        },
        SudoMsg::Owner(OwnerMsg::Pause {
            asset: Some(asset.clone()),
        }),
        SudoMsg::Owner(OwnerMsg::Resume {
            asset: Some(asset.clone()),
        }),
    ] {
        let err = sudo(deps.as_mut(), env.clone(), msg).unwrap_err();
        assert_eq!(err, ContractError::UnknownMarket {
            asset: asset.clone(),
        });
    }
    assert!(CONFIG.load(&deps.storage).unwrap().intake_paused);
}

#[test]
fn each_ownership_step_emits_its_event() {
    let (mut deps, env) = setup();
    let res = exec_at(&mut deps, &env, 1_000, "owner", transfer_to("new")).unwrap();
    assert_eq!(res.events, vec![
        Event::new("lst2x/ownership_nominated")
            .add_attribute("owner", "owner")
            .add_attribute("nominee", "new")
            .add_attribute("last_accept_height", "1010")
    ]);
    let res = exec_at(&mut deps, &env, 1_001, "new", ExecuteMsg::AcceptOwnership {}).unwrap();
    assert_eq!(res.events, vec![
        Event::new("lst2x/ownership_accepted")
            .add_attribute("previous_owner", "owner")
            .add_attribute("owner", "new")
    ]);
    exec_at(&mut deps, &env, 1_002, "new", transfer_to("other")).unwrap();
    let res =
        exec_at(&mut deps, &env, 1_003, "new", ExecuteMsg::CancelOwnershipTransfer {}).unwrap();
    assert_eq!(res.events, vec![
        Event::new("lst2x/ownership_cancelled")
            .add_attribute("owner", "new")
            .add_attribute("nominee", "other")
    ]);
    let force = SudoMsg::ForceOwner {
        owner: "gov_pick".to_string(),
    };
    let res = sudo(deps.as_mut(), env, force).unwrap();
    assert_eq!(res.events, vec![
        Event::new("lst2x/ownership_forced")
            .add_attribute("previous_owner", "new")
            .add_attribute("owner", "gov_pick")
    ]);
}
