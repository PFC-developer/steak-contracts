use std::marker::PhantomData;

use cosmwasm_std::{
    Addr, Decimal, Env, OwnedDeps, Reply, Response, SubMsgResponse, SubMsgResult, Uint128, coin,
    from_json,
    testing::{MockApi, MockStorage, mock_env, mock_info},
    to_json_binary,
};
use pfc_lst_adapter::{
    AdapterQueryMsg, AssetRef, InfoResponse, RateUpdateResponse, RedemptionValueResponse,
};

use super::querier::{MockPledge, MockQuerier, answer, unsupported};
use crate::{
    astroport::{AssetInfo, FactoryQueryMsg, PairInfo, PairQueryMsg, SimulationResponse},
    contract::{execute, instantiate, reply, sudo},
    error::ContractError,
    markets::asset_key,
    msg::{
        ApprovedAdapter, ConvertParams, Cw20HookMsg, ExecuteMsg, InstantiateMsg, MarketParams,
        OwnerMsg, PledgePin, RouteMode, SudoMsg,
    },
    pledge::{Epoch, PoolSnapshot, PreviewOutcome},
    sale::{REPLY_DEPOSIT, REPLY_SWAP},
    state::ACTIVE_OP,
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
        governance: "governance".to_string(),
        pauser: Some("pauser".to_string()),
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

pub const LST: &str = "cw20:lst_token";

pub fn cw20_lst() -> AssetRef {
    AssetRef::Cw20(Addr::unchecked("lst_token"))
}

pub fn native_lst() -> AssetRef {
    AssetRef::Native("factory/hub/lst".to_string())
}

/// Limits sized for a one-validator fixture, so amounts from 100,000 uluna qualify.
pub fn default_params() -> MarketParams {
    MarketParams {
        swap_tolerance_bps: 50,
        min_luna_margin_bps: 10,
        max_rate_age: None,
        keeper_tip: Uint128::zero(),
        abandon_after: 15_552_000,
        min_claim_luna: Uint128::new(100_000),
        r_max: Decimal::percent(120),
        n_val: 1,
        force_cap: Uint128::zero(),
        force_window: 0,
    }
}

/// An issuer adapter with code 7 that values the LST at `luna / lst`.
pub fn set_adapter(deps: &mut MockDeps, addr: &str, asset: AssetRef, luna: u128, lst: u128) {
    let rate = RateUpdateResponse {
        live: true,
        height: None,
        time: None,
    };
    set_adapter_with_rate(deps, addr, asset, luna, lst, rate);
}

pub fn set_adapter_with_rate(
    deps: &mut MockDeps,
    addr: &str,
    asset: AssetRef,
    luna: u128,
    lst: u128,
    rate: RateUpdateResponse,
) {
    deps.querier.contract_code_ids.insert(addr.to_string(), 7);
    deps.querier.wasm_smart.insert(
        addr.to_string(),
        Box::new(move |msg| match from_json(msg).unwrap() {
            AdapterQueryMsg::Info {} => answer(&InfoResponse {
                version: "0.1.0".to_string(),
                issuer: Addr::unchecked("hub"),
                receipt: asset.clone(),
                redemption_supported: false,
            }),
            AdapterQueryMsg::RedemptionValue {
                amount,
            } => answer(&RedemptionValueResponse {
                luna: amount.multiply_ratio(luna, lst),
            }),
            AdapterQueryMsg::RateUpdate {} => answer(&rate),
        }),
    );
}

/// A pair that simulates every sale at `returns` uluna, or cannot simulate.
pub fn set_pair(deps: &mut MockDeps, addr: &str, infos: Vec<AssetInfo>, returns: Option<u128>) {
    let pair = addr.to_string();
    deps.querier.wasm_smart.insert(
        addr.to_string(),
        Box::new(move |msg| match (from_json(msg).unwrap(), returns) {
            (PairQueryMsg::Pair {}, _) => answer(&pair_info(&pair, infos.clone())),
            (
                PairQueryMsg::Simulation {
                    ..
                },
                Some(returns),
            ) => answer(&SimulationResponse {
                return_amount: Uint128::new(returns),
                spread_amount: Uint128::zero(),
                commission_amount: Uint128::zero(),
            }),
            _ => unsupported("simulation"),
        }),
    );
}

fn pair_info(pair: &str, asset_infos: Vec<AssetInfo>) -> PairInfo {
    PairInfo {
        asset_infos,
        contract_addr: pair.to_string(),
        liquidity_token: "lp_token".to_string(),
    }
}

/// A factory that lists `pair` for whatever assets it is asked about.
pub fn set_factory(deps: &mut MockDeps, pair: &str) {
    let pair = pair.to_string();
    deps.querier.wasm_smart.insert(
        "astroport_factory".to_string(),
        Box::new(move |msg| {
            let FactoryQueryMsg::Pair {
                asset_infos,
            } = from_json(msg).unwrap();
            answer(&pair_info(&pair, asset_infos))
        }),
    );
}

pub fn pair_assets(asset: &AssetRef) -> Vec<AssetInfo> {
    // The order the live pairs report: uluna first.
    vec![AssetInfo::native("uluna"), asset.into()]
}

pub fn register_msg(asset: AssetRef, adapter: &str, pair: &str) -> OwnerMsg {
    OwnerMsg::RegisterMarket {
        asset,
        adapter: adapter.to_string(),
        pair: pair.to_string(),
        decimals: 6,
        pricing: true,
        params: default_params(),
    }
}

/// Register a market for `asset` with adapter "adapter" and pair "pair", at 1.25 uluna per LST.
pub fn register_test_market(deps: &mut MockDeps, env: &Env, asset: AssetRef) {
    set_adapter(deps, "adapter", asset.clone(), 125, 100);
    set_pair(deps, "pair", pair_assets(&asset), None);
    set_factory(deps, "pair");
    let msg = SudoMsg::Owner(register_msg(asset, "adapter", "pair"));
    sudo(deps.as_mut(), env.clone(), msg).unwrap();
}

/// An open pool at the rehearsal height that may mint a quarter of `supply` this epoch.
pub fn pool_of(backing: u128, supply: u128) -> PoolSnapshot {
    PoolSnapshot {
        reported_backing: Uint128::new(backing),
        b_safe: Uint128::new(backing),
        supply: Uint128::new(supply),
        paused: false,
        deposits_disabled: false,
        pool_cap: None,
        rewards_held: Uint128::zero(),
        epoch: Epoch {
            number: 1,
            supply_at_boundary: Uint128::new(supply),
            bps: 2_500,
            floor: Uint128::zero(),
            minted: Uint128::zero(),
            allowance: Uint128::new(supply / 4),
        },
        height: 1_000,
    }
}

/// Serve `pool` and preview deposits at its rate.
pub fn set_pool(deps: &mut MockDeps, pool: PoolSnapshot) {
    let (backing, supply) = (pool.b_safe, pool.supply);
    let mut pledge = MockPledge::new(default_instantiate_msg().pledge, pool);
    pledge.preview = Box::new(move |p| {
        let x = p.multiply_ratio(supply, backing);
        PreviewOutcome::Success {
            x,
            b_hat: backing + p,
            s_hat: supply + x,
            rate_ceil_bps: backing.multiply_ratio(10_000u128, supply) + Uint128::one(),
        }
    });
    deps.querier.pledge = Some(pledge);
}

/// Make every preview return `outcome`.
pub fn set_preview(deps: &mut MockDeps, outcome: PreviewOutcome) {
    deps.querier.pledge.as_mut().unwrap().preview = Box::new(move |_| outcome.clone());
}

/// Make the test pair's sales return `returns` uluna.
pub fn set_sale_output(deps: &mut MockDeps, asset: &AssetRef, returns: Option<u128>) {
    set_pair(deps, "pair", pair_assets(asset), returns);
}

/// An open market at 1.25 uluna per LST, a pool at 1.10 uluna per uxluna, and sales that return
/// 99,500,000 uluna: the spec's example for 80,000,000 units.
pub fn setup_open(asset: AssetRef) -> (MockDeps, Env) {
    let (mut deps, env) = setup();
    register_test_market(&mut deps, &env, asset.clone());
    for asset in [None, Some(asset_key(&asset))] {
        let resume = SudoMsg::Owner(OwnerMsg::Resume {
            asset,
        });
        sudo(deps.as_mut(), env.clone(), resume).unwrap();
    }
    set_pool(&mut deps, pool_of(1_100_000_000_000, 1_000_000_000_000));
    set_sale_output(&mut deps, &asset, Some(99_500_000));
    (deps, env)
}

/// Signed terms that the example sale meets, down to the lowest fill its tolerance allows.
pub fn default_convert() -> ConvertParams {
    ConvertParams {
        route: RouteMode::SwapOnly,
        min_xluna: Uint128::new(89_500_000),
        min_luna: None,
        quoted_luna: Uint128::new(99_500_000),
        deadline_height: 1_001,
        expected_terms_version: 1,
    }
}

pub fn receive_msg(amount: u128, params: ConvertParams) -> ExecuteMsg {
    ExecuteMsg::Receive(cw20::Cw20ReceiveMsg {
        sender: "holder".to_string(),
        amount: Uint128::new(amount),
        msg: to_json_binary(&Cw20HookMsg::Convert(params)).unwrap(),
    })
}

/// "holder" converts `amount` of `asset`.
pub fn convert(
    deps: &mut MockDeps,
    env: &Env,
    asset: &AssetRef,
    amount: u128,
    params: ConvertParams,
) -> Result<Response, ContractError> {
    let (info, msg) = match asset {
        AssetRef::Cw20(token) => (mock_info(token.as_str(), &[]), receive_msg(amount, params)),
        AssetRef::Native(denom) => {
            (mock_info("holder", &[coin(amount, denom)]), ExecuteMsg::Convert(params))
        },
    };
    execute(deps.as_mut(), env.clone(), info, msg)
}

pub fn reply_ok(deps: &mut MockDeps, env: &Env, id: u64) -> Result<Response, ContractError> {
    let result = SubMsgResult::Ok(SubMsgResponse {
        events: vec![],
        data: None,
    });
    let msg = Reply {
        id,
        result,
    };
    reply(deps.as_mut(), env.clone(), msg)
}

/// Add to the converter's own balance.
pub fn credit(deps: &mut MockDeps, env: &Env, denom: &str, amount: u128) {
    let key = (env.contract.address.to_string(), denom.to_string());
    *deps.querier.bank.entry(key).or_default() += Uint128::new(amount);
}

/// Run a whole sale: the pair pays `luna`, then Pledge mints `minted` and reports `pool_after`.
pub fn run_sale(
    deps: &mut MockDeps,
    env: &Env,
    asset: &AssetRef,
    amount: u128,
    params: ConvertParams,
    (luna, minted, pool_after): (u128, u128, PoolSnapshot),
) -> Result<Response, ContractError> {
    convert(deps, env, asset, amount, params)?;
    credit(deps, env, "uluna", luna);
    reply_ok(deps, env, REPLY_SWAP)?;
    let p = ACTIVE_OP.load(&deps.storage).unwrap().p;
    let key = (env.contract.address.to_string(), "uluna".to_string());
    *deps.querier.bank.get_mut(&key).unwrap() -= p;
    credit(deps, env, "uxluna", minted);
    set_pool(deps, pool_after);
    reply_ok(deps, env, REPLY_DEPOSIT)
}
