use cosmwasm_std::{Addr, Order, StdResult, testing::mock_info};

use super::helpers::{default_instantiate_msg, mock_deps, rehearsal_env, setup};
use crate::{
    contract::instantiate,
    error::ContractError,
    msg::ApprovedAdapter,
    state::{APPROVED_ADAPTERS, CONFIG, OWNERSHIP},
};

#[test]
fn instantiate_requires_owner() {
    let mut deps = mock_deps();
    let mut msg = default_instantiate_msg();
    msg.owner = String::new();
    assert!(instantiate(deps.as_mut(), rehearsal_env(), mock_info("deployer", &[]), msg).is_err());
}

#[test]
fn instantiate_rejects_other_chain_ids() {
    for id in ["phoenix-1", "pledgeway-rehearsal-2", ""] {
        let mut deps = mock_deps();
        let mut env = rehearsal_env();
        env.block.chain_id = id.to_string();
        let err =
            instantiate(deps.as_mut(), env, mock_info("deployer", &[]), default_instantiate_msg())
                .unwrap_err();
        assert_eq!(err, ContractError::WrongChain {
            expected: "pledgeway-rehearsal-1".into(),
            actual: id.into(),
        });
    }
}

#[test]
fn instantiate_starts_paused_with_fixed_clocks() {
    let (deps, _) = setup();
    let cfg = CONFIG.load(&deps.storage).unwrap();
    assert!(cfg.intake_paused);
    assert_eq!(cfg.min_abandon_after, 15_552_000);
    assert_eq!(cfg.mint_refusal_recovery_delay, 604_800);

    let ownership = OWNERSHIP.load(&deps.storage).unwrap();
    assert_eq!(ownership.owner, Addr::unchecked("owner"));
    assert_eq!(ownership.pending, None);
}

#[test]
fn instantiate_records_contract_version_and_adapters() {
    let (deps, _) = setup();
    let version = cw2::get_contract_version(&deps.storage).unwrap();
    assert_eq!(version.contract, "crates.io:pfc-lst-to-xluna");
    assert_eq!(version.version, env!("CARGO_PKG_VERSION"));

    let adapters = APPROVED_ADAPTERS
        .range(&deps.storage, None, None, Order::Ascending)
        .collect::<StdResult<Vec<_>>>()
        .unwrap();
    assert_eq!(adapters, vec![(7, "0.1.0".to_string())]);
}

#[test]
fn instantiate_rejects_duplicate_adapter_code_ids() {
    let mut deps = mock_deps();
    let mut msg = default_instantiate_msg();
    msg.approved_adapters = vec![
        ApprovedAdapter {
            code_id: 7,
            version: "0.1.0".to_string(),
        },
        ApprovedAdapter {
            code_id: 7,
            version: "0.2.0".to_string(),
        },
    ];
    let err =
        instantiate(deps.as_mut(), rehearsal_env(), mock_info("deployer", &[]), msg).unwrap_err();
    assert!(matches!(err, ContractError::DuplicateIdentity { .. }));
}
