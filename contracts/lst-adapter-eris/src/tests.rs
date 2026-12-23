use cosmwasm_std::{
    Addr, ContractResult, OwnedDeps, Response, StdResult, SystemResult, Uint128, WasmQuery,
    from_json,
    testing::{MockApi, MockQuerier, MockStorage, mock_dependencies, mock_env, mock_info},
};
use pfc_lst_adapter::{
    AdapterQueryMsg, AssetRef, InfoResponse, RateUpdateResponse, RedemptionValueResponse,
};

use crate::contract::{InstantiateMsg, instantiate, query};

type MockDeps = OwnedDeps<MockStorage, MockApi, MockQuerier>;

const HUB_CONFIG: &str = r#"{"stake_token":"token","delegation_strategy":"uniform"}"#;

/// A chain whose hub answers `config` and `state`.
fn mock_hub(config: &str, state: String) -> MockDeps {
    let config = config.to_string();
    let mut deps = mock_dependencies();
    deps.querier.update_wasm(move |request| match request {
        WasmQuery::Smart {
            contract_addr,
            msg,
        } => {
            assert_eq!(contract_addr, "hub");
            let answer = match msg.as_slice() {
                br#"{"config":{}}"# => &config,
                br#"{"state":{}}"# => &state,
                _ => panic!("unexpected hub query"),
            };
            SystemResult::Ok(ContractResult::Ok(answer.as_bytes().into()))
        },
        _ => panic!("unexpected query"),
    });
    deps
}

fn init(deps: &mut MockDeps, hub: &str, token: &str) -> StdResult<Response> {
    let msg = InstantiateMsg {
        hub: hub.to_string(),
        token: token.to_string(),
    };
    instantiate(deps.as_mut(), mock_env(), mock_info("deployer", &[]), msg)
}

/// An adapter whose hub answers `{"state":{}}` with `state`.
fn setup(state: String) -> MockDeps {
    let mut deps = mock_hub(HUB_CONFIG, state);
    init(&mut deps, "hub", "token").unwrap();
    deps
}

/// The rate and TVL are always wrong, to show that the adapter never uses them.
fn state(native: u128, supply: u128) -> String {
    format!(
        r#"{{"total_ustake":"{supply}","total_uluna":"{native}","exchange_rate":"9",
        "unlocked_coins":[],"unbonding":"300","available":"75","tvl_uluna":"500"}}"#
    )
}

fn value(state: String, amount: u128) -> StdResult<u128> {
    let deps = setup(state);
    let msg = AdapterQueryMsg::RedemptionValue {
        amount: Uint128::new(amount),
    };
    let res: RedemptionValueResponse = from_json(query(deps.as_ref(), mock_env(), msg)?)?;
    Ok(res.luna.u128())
}

#[test]
fn value_from_live_backing() {
    assert_eq!(value(state(125, 100), 80_000_000).unwrap(), 100_000_000);
}

#[test]
fn value_rounds_down() {
    assert_eq!(value(state(2, 3), 1).unwrap(), 0);
}

#[test]
fn empty_supply_rejected() {
    assert!(value(state(125, 0), 100).is_err());
}

#[test]
fn zero_backing_rejected() {
    assert!(value(state(0, 100), 100).is_err());
}

#[test]
fn u128_max_does_not_overflow() {
    assert_eq!(value(state(u128::MAX, u128::MAX), u128::MAX).unwrap(), u128::MAX);
    assert!(value(state(u128::MAX, 1), 2).is_err());
}

#[test]
fn info_reports_cw20_receipt() {
    let deps = setup(state(125, 100));
    let res = query(deps.as_ref(), mock_env(), AdapterQueryMsg::Info {}).unwrap();
    assert_eq!(from_json::<InfoResponse>(res).unwrap(), InfoResponse {
        version: env!("CARGO_PKG_VERSION").to_string(),
        issuer: Addr::unchecked("hub"),
        receipt: AssetRef::Cw20(Addr::unchecked("token")),
        redemption_supported: false,
    });
}

#[test]
fn rate_update_is_live() {
    let deps = setup(state(125, 100));
    let res = query(deps.as_ref(), mock_env(), AdapterQueryMsg::RateUpdate {}).unwrap();
    assert_eq!(from_json::<RateUpdateResponse>(res).unwrap(), RateUpdateResponse {
        live: true,
        height: None,
        time: None,
    });
}

/// The ampLUNA hub on Pledge-2, Eris 1.8.0, on 21 December 2026. Pricing from TVL would give
/// 2,722,081.
#[test]
fn parses_live_eris_1_8_0_state() {
    let state = r#"{"total_ustake":"14818565048159","total_uluna":"37299332013355",
        "exchange_rate":"2.517067738484497978",
        "unlocked_coins":[{"denom":"uluna","amount":"112628346013"}],
        "unbonding":"1812866287545","available":"1225149778562","tvl_uluna":"40337348079462"}"#;
    assert_eq!(value(state.to_string(), 1_000_000).unwrap(), 2_517_067);
}

#[test]
fn setup_rejects_a_token_the_hub_does_not_issue() {
    let mut deps = mock_hub(HUB_CONFIG, state(125, 100));
    let err = init(&mut deps, "hub", "other").unwrap_err();
    assert!(err.to_string().contains("does not issue this token"), "{err}");
}
