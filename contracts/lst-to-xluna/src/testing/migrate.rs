use cosmwasm_std::{Env, Order, Response, Storage, testing::mock_info};
use cw2::{get_contract_version, set_contract_version};

use super::helpers::*;
use crate::{
    contract::{CONTRACT_NAME, CONTRACT_VERSION, execute, migrate},
    error::ContractError,
    msg::{ExecuteMsg, MigrateMsg, OwnerMsg},
    state::CONFIG,
};

// The config layout stored by PR #25 (3b67185), before treasury removal and the pauser role.
const LEGACY_CONFIG: &[u8] = br#"{
    "treasury": "treasury",
    "governance": "governance",
    "astroport_factory": "astroport_factory",
    "pledge": {"bond_denom": "uluna", "receipt_denom": "uxluna", "delegator_address": "pledge_delegator"},
    "min_pool_backing": "1000000",
    "min_abandon_after": 15552000,
    "mint_refusal_recovery_delay": 604800,
    "ownership_accept_window": 10,
    "intake_paused": false
}"#;

/// A converter that has completed one sale.
fn setup_used() -> (MockDeps, Env) {
    let (mut deps, env) = setup_open(cw20_lst());
    let after = (99_500_000, 90_002_272, pool_of(1_100_099_002_500, 1_000_090_002_272));
    run_sale(&mut deps, &env, &cw20_lst(), 80_000_000, default_convert(), after).unwrap();
    (deps, env)
}

fn run(deps: &mut MockDeps, env: Env) -> Result<Response, ContractError> {
    migrate(deps.as_mut(), env, MigrateMsg {})
}

fn dump(deps: &MockDeps) -> Vec<(Vec<u8>, Vec<u8>)> {
    deps.storage.range(None, None, Order::Ascending).collect()
}

#[test]
fn migrate_preserves_state() {
    let (mut deps, env) = setup_used();
    let expected = dump(&deps);
    // Pretend older code wrote it. Migrating must restore every byte, the version included.
    set_contract_version(&mut deps.storage, CONTRACT_NAME, "0.0.1").unwrap();
    run(&mut deps, env).unwrap();
    assert_eq!(dump(&deps), expected);
    assert_eq!(get_contract_version(&deps.storage).unwrap().version, CONTRACT_VERSION);
}

#[test]
fn migrate_translates_legacy_config_and_preserves_other_state() {
    let (mut deps, env) = setup_used();
    // No pauser existed in the old schema. All other config and stored state must survive.
    let mut expected_config = CONFIG.load(&deps.storage).unwrap();
    expected_config.pauser = None;
    CONFIG.save(&mut deps.storage, &expected_config).unwrap();
    let expected = dump(&deps);
    deps.storage.set(b"config", LEGACY_CONFIG);

    // Both prerelease schemas used 0.1.0, so migration must also work at the same version.
    assert_eq!(get_contract_version(&deps.storage).unwrap().version, "0.1.0");
    run(&mut deps, env.clone()).unwrap();
    assert_eq!(dump(&deps), expected);
    assert_eq!(CONFIG.load(&deps.storage).unwrap(), expected_config);
    crate::queries::config(deps.as_ref()).unwrap();
    for action in [
        OwnerMsg::Pause {
            asset: None,
        },
        OwnerMsg::Resume {
            asset: None,
        },
    ] {
        execute(deps.as_mut(), env.clone(), mock_info("owner", &[]), ExecuteMsg::Owner(action))
            .unwrap();
    }
    convert(&mut deps, &env, &cw20_lst(), 80_000_000, default_convert()).unwrap();
}

#[test]
fn migrate_accepts_config_between_treasury_removal_and_pauser_addition() {
    let (mut deps, env) = setup_used();
    let intermediate =
        std::str::from_utf8(LEGACY_CONFIG).unwrap().replace("\"treasury\": \"treasury\",", "");
    deps.storage.set(b"config", intermediate.as_bytes());
    run(&mut deps, env).unwrap();
    assert_eq!(CONFIG.load(&deps.storage).unwrap().pauser, None);
}

#[test]
fn migrate_rejects_invalid_config_without_changing_state() {
    for invalid in
        [None, Some(b"not json".as_slice()), Some(br#"{"treasury":"treasury"}"#.as_slice())]
    {
        let (mut deps, env) = setup_used();
        set_contract_version(&mut deps.storage, CONTRACT_NAME, "0.0.1").unwrap();
        if let Some(config) = invalid {
            deps.storage.set(b"config", config);
        } else {
            deps.storage.remove(b"config");
        }
        let before = dump(&deps);
        assert!(run(&mut deps, env).is_err());
        assert_eq!(dump(&deps), before);
    }
}

#[test]
fn migrate_rejects_wrong_chain() {
    let (mut deps, mut env) = setup_used();
    env.block.chain_id = "phoenix-1".to_string();
    let err = run(&mut deps, env).unwrap_err();
    assert!(matches!(err, ContractError::WrongChain { .. }), "{err:?}");
}

#[test]
fn migrate_rejects_downgrade_and_other_contracts() {
    for (name, version) in [(CONTRACT_NAME, "99.0.0"), ("crates.io:other", "0.0.1")] {
        let (mut deps, env) = setup_used();
        set_contract_version(&mut deps.storage, name, version).unwrap();
        run(&mut deps, env).unwrap_err();
        assert_eq!(get_contract_version(&deps.storage).unwrap().version, version);
    }
}

#[test]
fn migrate_rejects_active_operation() {
    let (mut deps, env) = setup_open(cw20_lst());
    convert(&mut deps, &env, &cw20_lst(), 80_000_000, default_convert()).unwrap();
    assert_eq!(run(&mut deps, env).unwrap_err(), ContractError::OperationInProgress {});
}
