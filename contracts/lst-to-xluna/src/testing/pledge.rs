use cosmwasm_std::{Addr, CosmosMsg, QuerierWrapper, Uint128, from_json};
use prost::Message;

use super::{
    helpers::{default_instantiate_msg, rehearsal_env},
    querier::{MockPledge, MockQuerier},
};
use crate::{
    error::ContractError,
    pledge::{
        DepositStatus, Epoch, PoolSnapshot, PreviewOutcome, deposit_msg, query_preview,
        query_snapshot, wire,
    },
};

fn u(amount: u128) -> Uint128 {
    Uint128::new(amount)
}

/// Open pool at the rehearsal height, with 250,000 of allowance and nothing minted.
fn pool() -> PoolSnapshot {
    PoolSnapshot {
        reported_backing: u(1_100_000),
        b_safe: u(1_099_999),
        supply: u(1_000_003),
        paused: false,
        deposits_disabled: false,
        pool_cap: None,
        rewards_held: u(12),
        epoch: Epoch {
            number: 42,
            supply_at_boundary: u(1_000_003),
            bps: 2_500,
            floor: u(0),
            minted: u(0),
            allowance: u(250_000),
        },
        height: 1_000,
    }
}

fn pool_with_remaining(remaining: u128) -> PoolSnapshot {
    let mut pool = pool();
    pool.epoch.minted = u(250_000 - remaining);
    pool
}

fn success(x: u128) -> PreviewOutcome {
    PreviewOutcome::Success {
        x: u(x),
        b_hat: u(1_100_010),
        s_hat: u(1_000_013),
        rate_ceil_bps: u(11_000),
    }
}

fn refused(code: u32, requested: Option<u128>) -> PreviewOutcome {
    PreviewOutcome::Refused {
        code,
        requested: requested.map(u),
    }
}

fn querier(pledge: MockPledge) -> MockQuerier {
    MockQuerier {
        pledge: Some(pledge),
        ..Default::default()
    }
}

fn mock(snapshot: PoolSnapshot) -> MockPledge {
    MockPledge::new(default_instantiate_msg().pledge, snapshot)
}

fn snapshot(pledge: MockPledge) -> Result<PoolSnapshot, ContractError> {
    let querier = querier(pledge);
    query_snapshot(
        &QuerierWrapper::new(&querier),
        &default_instantiate_msg().pledge,
        &rehearsal_env(),
    )
}

fn preview(pledge: MockPledge) -> Result<(PoolSnapshot, PreviewOutcome), ContractError> {
    let querier = querier(pledge);
    query_preview(
        &QuerierWrapper::new(&querier),
        &default_instantiate_msg().pledge,
        &rehearsal_env(),
        &Addr::unchecked("converter"),
        u(10),
    )
}

fn preview_of(
    pool: PoolSnapshot,
    outcome: PreviewOutcome,
) -> Result<(PoolSnapshot, PreviewOutcome), ContractError> {
    let mut pledge = mock(pool);
    pledge.preview = Box::new(move |_| outcome.clone());
    preview(pledge)
}

fn inconsistent_preview<T: std::fmt::Debug>(res: Result<T, ContractError>) {
    let err = res.unwrap_err();
    assert!(matches!(err, ContractError::InconsistentPreview { .. }), "{err:?}");
}

#[test]
fn snapshot_round_trips() {
    assert_eq!(snapshot(mock(pool())).unwrap(), pool());
    let mut capped = pool();
    capped.pool_cap = Some(u(5_000_000));
    assert_eq!(snapshot(mock(capped.clone())).unwrap(), capped);
}

/// The text a contract receives: wasmd converts the protobuf response to proto JSON, with 64-bit
/// integers as strings and 32-bit integers as numbers.
#[test]
fn decodes_proto_json_and_ignores_new_fields() {
    let json = br#"{"snapshot":{"bond_denom":"uluna","receipt_denom":"uxluna",
        "delegator_address":"pledge_delegator","reported_backing":"1100000","b_safe":"1099999",
        "supply":"1000003","paused":false,"deposits_disabled":false,"pool_cap":"",
        "rewards_held":"12","epoch":{"epoch":"42","supply_at_boundary":"1000003",
        "max_epoch_mint_bps":2500,"max_epoch_mint_floor":"0","minted":"0","allowance":"250000"},
        "height":"1000","added_later":"x"},"ok":false,"codespace":"liquidstaking","code":7,
        "requested":"","b_hat":"","s_hat":"","rate_ceil_bps":"","added_later":[1]}"#;
    let res: wire::QueryDepositPreviewResponse = from_json(json).unwrap();
    assert_eq!(res.code, 7);
    assert_eq!(res.snapshot.epoch.max_epoch_mint_bps, 2_500);

    let mut pledge = mock(pool());
    pledge.preview = Box::new(|_| refused(7, None));
    pledge.edit_preview = Box::new(move |sent| *sent = res.clone());
    assert_eq!(preview(pledge).unwrap(), (pool(), refused(7, None)));
}

#[test]
fn a_missing_field_is_an_error_not_a_default() {
    let json = br#"{"bond_denom":"uluna","receipt_denom":"uxluna","delegator_address":"d",
        "reported_backing":"1","b_safe":"1","supply":"1","paused":false,"pool_cap":"",
        "rewards_held":"0","epoch":{"epoch":"1","supply_at_boundary":"1","max_epoch_mint_bps":1,
        "max_epoch_mint_floor":"0","minted":"0","allowance":"0"},"height":"1"}"#;
    let err = from_json::<wire::QueryWasmSnapshotResponse>(json).unwrap_err();
    assert!(err.to_string().contains("deposits_disabled"), "{err}");
}

#[test]
fn closed_when_either_flag_set() {
    for (paused, disabled) in [(true, false), (false, true), (true, true)] {
        let mut pool = pool();
        pool.paused = paused;
        pool.deposits_disabled = disabled;
        assert_eq!(snapshot(mock(pool)).unwrap().status(), DepositStatus::Closed {
            paused,
            disabled,
        });
    }
    assert_eq!(snapshot(mock(pool())).unwrap().status(), DepositStatus::Open);
}

#[test]
fn snapshot_rejects_wrong_identity() {
    type Edit = fn(&mut wire::QueryWasmSnapshotResponse);
    let edits: [Edit; 3] = [
        |s| s.bond_denom = "uother".to_string(),
        |s| s.receipt_denom = "uother".to_string(),
        |s| s.delegator_address = "someone_else".to_string(),
    ];
    for edit in edits {
        let mut pledge = mock(pool());
        pledge.edit_snapshot = Box::new(edit);
        assert_eq!(snapshot(pledge).unwrap_err(), ContractError::PoolIdentityMismatch {});
    }
}

#[test]
fn snapshot_rejects_stale_height() {
    for height in [999, 1_001] {
        let mut pool = pool();
        pool.height = height;
        assert_eq!(snapshot(mock(pool)).unwrap_err(), ContractError::StalePoolData {
            expected: 1_000,
            actual: height,
        });
    }
}

#[test]
fn snapshot_rejects_inconsistent_totals() {
    let mut wrong_allowance = pool();
    wrong_allowance.epoch.allowance = u(250_001);
    let mut unsafe_backing = pool();
    unsafe_backing.b_safe = unsafe_backing.reported_backing + u(1);
    for pool in [wrong_allowance, unsafe_backing] {
        let err = snapshot(mock(pool)).unwrap_err();
        assert!(matches!(err, ContractError::InconsistentPoolData { .. }), "{err:?}");
    }
}

#[test]
fn malformed_integers_are_rejected() {
    // The last value is 2^128.
    for value in ["-1", "+1", "", " 1", "1.0", "0x1", "340282366920938463463374607431768211456"] {
        let mut pledge = mock(pool());
        pledge.edit_snapshot = Box::new(move |s| s.supply = value.to_string());
        assert_eq!(snapshot(pledge).unwrap_err(), ContractError::MalformedPledgeInt {
            field: "supply".to_string(),
            value: value.to_string(),
        });
    }
}

#[test]
fn snapshot_query_failure_is_an_error_not_open() {
    let querier = MockQuerier::default();
    let querier = QuerierWrapper::new(&querier);
    let pin = default_instantiate_msg().pledge;
    let env = rehearsal_env();
    assert!(query_snapshot(&querier, &pin, &env).is_err());
    let depositor = Addr::unchecked("converter");
    assert!(query_preview(&querier, &pin, &env, &depositor, u(10)).is_err());
}

#[test]
fn remaining_clamps_at_zero() {
    let mut pool = pool();
    pool.epoch.bps = 500;
    pool.epoch.allowance = u(50_000);
    pool.epoch.minted = u(250_000);
    assert_eq!(snapshot(mock(pool)).unwrap().remaining(), u(0));
    assert_eq!(pool_with_remaining(9).remaining(), u(9));
}

#[test]
fn preview_returns_success_and_refusals() {
    let ok = pool_with_remaining(9);
    assert_eq!(preview_of(ok.clone(), success(9)).unwrap(), (ok.clone(), success(9)));
    for outcome in [refused(8, Some(10)), refused(9, None), refused(5, None), refused(7, None)] {
        assert_eq!(preview_of(ok.clone(), outcome.clone()).unwrap().1, outcome);
    }
}

#[test]
fn preview_validates_its_snapshot() {
    let mut pledge = mock(pool());
    pledge.preview = Box::new(|_| success(9));
    pledge.edit_snapshot = Box::new(|s| s.receipt_denom = "uother".to_string());
    assert_eq!(preview(pledge).unwrap_err(), ContractError::PoolIdentityMismatch {});
}

#[test]
fn preview_success_above_remaining_rejected() {
    inconsistent_preview(preview_of(pool_with_remaining(9), success(10)));
}

#[test]
fn preview_success_needs_positive_quantities() {
    inconsistent_preview(preview_of(pool(), success(0)));
    type Edit = fn(&mut wire::QueryDepositPreviewResponse);
    let edits: [Edit; 3] = [
        |p| p.b_hat = "0".to_string(),
        |p| p.s_hat = "0".to_string(),
        |p| p.rate_ceil_bps = "0".to_string(),
    ];
    for edit in edits {
        let mut pledge = mock(pool());
        pledge.preview = Box::new(|_| success(9));
        pledge.edit_preview = Box::new(edit);
        inconsistent_preview(preview(pledge));
    }
}

#[test]
fn preview_code8_requires_requested_above_remaining() {
    for requested in [None, Some(5), Some(9)] {
        inconsistent_preview(preview_of(pool_with_remaining(9), refused(8, requested)));
    }
}

#[test]
fn preview_other_module_rejected() {
    let mut pledge = mock(pool_with_remaining(9));
    pledge.preview = Box::new(|_| refused(8, Some(10)));
    pledge.edit_preview = Box::new(|p| p.codespace = "bank".to_string());
    inconsistent_preview(preview(pledge));
}

#[test]
fn preview_ok_flag_must_match_the_code() {
    let mut success_with_code = mock(pool());
    success_with_code.preview = Box::new(|_| success(9));
    success_with_code.edit_preview = Box::new(|p| {
        p.codespace = "liquidstaking".to_string();
        p.code = 9;
    });
    inconsistent_preview(preview(success_with_code));
    inconsistent_preview(preview_of(pool(), refused(0, None)));
}

#[test]
fn preview_must_agree_with_deposit_status() {
    // Closure codes while the matching flag is clear.
    inconsistent_preview(preview_of(pool(), refused(2, None)));
    inconsistent_preview(preview_of(pool(), refused(25, None)));

    let mut paused = pool();
    paused.paused = true;
    assert_eq!(preview_of(paused.clone(), refused(2, None)).unwrap().1, refused(2, None));
    inconsistent_preview(preview_of(paused.clone(), refused(25, None)));
    inconsistent_preview(preview_of(paused, success(9)));

    let mut disabled = pool();
    disabled.deposits_disabled = true;
    assert_eq!(preview_of(disabled.clone(), refused(25, None)).unwrap().1, refused(25, None));
    inconsistent_preview(preview_of(disabled, success(9)));
}

#[test]
fn deposit_msg_round_trips() {
    let msg = deposit_msg(
        &Addr::unchecked("converter"),
        &Addr::unchecked("recipient"),
        u(99_002_500),
        u(98_000_000),
        1_020,
        "op-7",
    );
    let CosmosMsg::Stargate {
        type_url,
        value,
    } = msg
    else {
        panic!("not a stargate message");
    };
    assert_eq!(type_url, "/phoenix.liquidstaking.v1.MsgDeposit");
    assert_eq!(wire::MsgDeposit::decode(value.as_slice()).unwrap(), wire::MsgDeposit {
        signer: "converter".to_string(),
        recipient: "recipient".to_string(),
        amount: Some(wire::Coin {
            denom: "uluna".to_string(),
            amount: "99002500".to_string(),
        }),
        min_shares: "98000000".to_string(),
        deadline_height: 1_020,
        operation_id: "op-7".to_string(),
    });
}

/// Pins the field numbers against `tx.proto`; a round trip alone cannot catch a swapped tag.
#[test]
fn deposit_msg_bytes_match_tx_proto() {
    let msg = deposit_msg(&Addr::unchecked("s"), &Addr::unchecked("r"), u(5), u(4), 3, "o");
    let CosmosMsg::Stargate {
        value,
        ..
    } = msg
    else {
        panic!("not a stargate message");
    };
    let expected = b"\x0a\x01s\x12\x01r\x1a\x0a\x0a\x05uluna\x12\x015\x22\x014\x28\x03\x32\x01o";
    assert_eq!(value.as_slice(), expected);
}

#[test]
fn deadline_beyond_i64_never_becomes_negative() {
    let a = Addr::unchecked("a");
    let CosmosMsg::Stargate {
        value,
        ..
    } = deposit_msg(&a, &a, u(1), u(1), u64::MAX, "o")
    else {
        panic!("not a stargate message");
    };
    assert_eq!(wire::MsgDeposit::decode(value.as_slice()).unwrap().deadline_height, i64::MAX);
}
