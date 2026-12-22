use cosmwasm_std::{Env, Order, Response, Storage};
use cw2::{get_contract_version, set_contract_version};

use super::helpers::*;
use crate::{
    contract::{CONTRACT_NAME, CONTRACT_VERSION, migrate},
    error::ContractError,
    msg::MigrateMsg,
};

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
