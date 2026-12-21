use std::marker::PhantomData;

use cosmwasm_std::{
    Env, OwnedDeps, Uint128,
    testing::{MockApi, MockStorage, mock_env, mock_info},
};

use super::querier::MockQuerier;
use crate::{
    contract::instantiate,
    msg::{ApprovedAdapter, InstantiateMsg, PledgePin},
};

pub type MockDeps = OwnedDeps<MockStorage, MockApi, MockQuerier>;

pub fn mock_deps() -> MockDeps {
    OwnedDeps {
        storage: MockStorage::default(),
        api: MockApi::default(),
        querier: MockQuerier::default(),
        custom_query_type: PhantomData,
    }
}

pub fn rehearsal_env() -> Env {
    let mut env = mock_env();
    env.block.chain_id = "pledgeway-rehearsal-1".to_string();
    env.block.height = 1_000;
    env
}

pub fn default_instantiate_msg() -> InstantiateMsg {
    InstantiateMsg {
        owner: "owner".to_string(),
        ownership_accept_window: 10,
        treasury: "treasury".to_string(),
        governance: "governance".to_string(),
        astroport_factory: "astroport_factory".to_string(),
        pledge: PledgePin {
            bond_denom: "uluna".to_string(),
            receipt_denom: "uxluna".to_string(),
            delegator_address: "pledge_delegator".to_string(),
        },
        min_pool_backing: Uint128::new(1_000_000),
        approved_adapters: vec![ApprovedAdapter {
            code_id: 7,
            version: "0.1.0".to_string(),
        }],
    }
}

/// A converter instantiated by "deployer" with owner "owner" at height 1,000.
pub fn setup() -> (MockDeps, Env) {
    let mut deps = mock_deps();
    let env = rehearsal_env();
    instantiate(deps.as_mut(), env.clone(), mock_info("deployer", &[]), default_instantiate_msg())
        .unwrap();
    (deps, env)
}
