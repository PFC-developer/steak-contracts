use cosmwasm_std::{
    Addr, ContractResult, Decimal, OwnedDeps, Response, StdResult, SystemResult, Uint128,
    WasmQuery, from_json,
    testing::{MockApi, MockQuerier, MockStorage, mock_dependencies, mock_env, mock_info},
};
use pfc_lst_adapter::{
    AdapterQueryMsg, AssetRef, InfoResponse, RateUpdateResponse, RedemptionValueResponse,
};

use crate::contract::{InstantiateMsg, instantiate, query};

type MockDeps = OwnedDeps<MockStorage, MockApi, MockQuerier>;

const HUB_CONFIG: &str = r#"{"steak_token":"token","denom":"uluna","fee_rate":"0.1"}"#;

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

fn state(native: u128, supply: u128) -> String {
    let rate = if supply == 0 {
        Decimal::one()
    } else {
        Decimal::checked_from_ratio(native, supply).unwrap_or_default()
    };
    format!(
        r#"{{"total_usteak":"{supply}","total_native":"{native}","exchange_rate":"{rate}",
        "unlocked_coins":[]}}"#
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
    // Multiplying by the rounded Decimal would return 1, not the exact 2.
    assert_eq!(value(state(2, 3), 3).unwrap(), 2);
}

#[test]
fn vested_swept_shares_do_not_lower_the_sale_floor() {
    // Same state as the hub's submitting_a_batch_releases_due_swept_shares_first fixture,
    // scaled to base units: 1,000 of the 3,000 STEAK are due for burning.
    let snapshot = r#"{"total_usteak":"3000000000","total_native":"3000000000",
        "exchange_rate":"1.5","unlocked_coins":[]}"#;
    assert_eq!(value(snapshot.to_string(), 1_000_000).unwrap(), 1_500_000);
}

#[test]
fn partially_vested_swept_shares_use_the_exact_pricing_supply() {
    // 1,000 of 4,000 shares are due; the recurring rate cannot be multiplied directly.
    let snapshot = r#"{"total_usteak":"4000000000","total_native":"4000000000",
        "exchange_rate":"1.333333333333333333","unlocked_coins":[]}"#;
    assert_eq!(value(snapshot.to_string(), 3_000_000).unwrap(), 4_000_000);
}

#[test]
fn rejects_inconsistent_or_ambiguous_pricing_supply() {
    for (native, supply, rate) in [
        (125u128, 100u128, "0"),
        (125, 100, "1"),             // Would need more shares than exist.
        (125, 100, "9"),             // No integer supply produces this rate.
        (u128::MAX, u128::MAX, "1"), // Many supplies round to the same rate.
    ] {
        let snapshot = format!(
            r#"{{"total_usteak":"{supply}","total_native":"{native}",
                "exchange_rate":"{rate}","unlocked_coins":[]}}"#
        );
        assert!(value(snapshot, 1_000_000).is_err(), "{native} {supply} {rate}");
    }
}

#[test]
fn recovers_integer_supply_across_rates_and_vesting() {
    for native in [1u128, 2, 125, 1_000_000, 2_170_383_148_125] {
        for priced in [1u128, 3, 100, 1_000_000, 1_226_306_680_452] {
            let rate = Decimal::from_ratio(native, priced);
            let numerator = Uint128::new(native).full_mul(Decimal::one().atomics());
            let q = cosmwasm_std::Uint256::from(rate.atomics());
            for due in [0u128, 1, 1_000_000_000] {
                let total = priced + due;
                let snapshot = format!(
                    r#"{{"total_usteak":"{total}","total_native":"{native}",
                        "exchange_rate":"{rate}","unlocked_coins":[]}}"#
                );
                // If even the adjacent integer has the same reported rate, the query must fail.
                let ambiguous = (priced > 1
                    && numerator / cosmwasm_std::Uint256::from(priced - 1) == q)
                    || (due > 0 && numerator / cosmwasm_std::Uint256::from(priced + 1) == q);
                let result = value(snapshot, priced);
                if ambiguous {
                    assert!(result.is_err());
                } else {
                    assert_eq!(result.unwrap(), native);
                }
            }
        }
    }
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
    assert_eq!(value(state(2, 2), u128::MAX).unwrap(), u128::MAX);
    assert!(value(state(2, 1), u128::MAX).is_err());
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

/// The bLUNA hub on Pledge-2, `steak-hub` 3.0.16, on 21 December 2026.
#[test]
fn parses_live_bluna_3_0_16_state() {
    let state = r#"{"total_usteak":"1226306680452","total_native":"2170383148125",
        "exchange_rate":"1.769853481777516066","unlocked_coins":[]}"#;
    assert_eq!(value(state.to_string(), 1_000_000).unwrap(), 1_769_853);
}

#[test]
fn setup_rejects_a_token_the_hub_does_not_issue() {
    let mut deps = mock_hub(HUB_CONFIG, state(125, 100));
    let err = init(&mut deps, "hub", "other").unwrap_err();
    assert!(err.to_string().contains("does not issue this token"), "{err}");
}

#[test]
fn setup_rejects_a_hub_for_another_chain() {
    let config = r#"{"steak_token":"token","denom":"uosmo"}"#;
    let err = init(&mut mock_hub(config, state(125, 100)), "hub", "token").unwrap_err();
    assert!(err.to_string().contains("does not stake uluna"), "{err}");
}
