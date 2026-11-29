//! Rewards withdrawn by staking and distribution messages, as on chain: wasmd passes replies to
//! those messages no events, so the hub must not depend on `coin_received` events to record them.

use cosmwasm_std::{
    Coin, CosmosMsg, Env, Event, Reply, StakingMsg, SubMsgResponse, SubMsgResult, Uint128,
    testing::{MOCK_CONTRACT_ADDR, mock_env, mock_info},
};
use pfc_steak::{
    hub::{Batch, PendingBatch},
    hub_tf::ExecuteMsg,
    withdrawals::undelegate_completion,
};

use super::{helpers::mock_env_at_timestamp, tests::setup_test};
use crate::{
    contract::{REPLY_REGISTER_RECEIVED_COINS, REPLY_UNDELEGATE, execute, reply},
    state::{State, previous_batches},
    types::Delegation,
};

/// The reply wasmd delivers on chain for a successful non-wasm submessage.
fn chain_reply(id: u64, data: Option<Vec<u8>>) -> Reply {
    Reply {
        id,
        result: SubMsgResult::Ok(SubMsgResponse {
            events: vec![],
            data: data.map(Into::into),
        }),
    }
}

fn unlocked(
    deps: &cosmwasm_std::OwnedDeps<
        cosmwasm_std::testing::MockStorage,
        cosmwasm_std::testing::MockApi,
        super::custom_querier::CustomQuerier,
    >,
) -> Vec<Coin> {
    State::default().unlocked_coins.load(deps.as_ref().storage).unwrap()
}

#[test]
fn harvest_records_withdrawn_rewards_without_reply_events() {
    let mut deps = setup_test();
    deps.querier.set_staking_delegations(&[
        Delegation::new("alice", 341667, "uxyz"),
        Delegation::new("bob", 341667, "uxyz"),
        Delegation::new("charlie", 341666, "uxyz"),
    ]);
    State::default().steak_minted.save(deps.as_mut().storage, &Uint128::new(1_000_000)).unwrap();
    deps.querier.set_accumulated_rewards("alice", &[Coin::new(100, "uxyz")]);
    deps.querier.set_accumulated_rewards("bob", &[Coin::new(50, "uxyz"), Coin::new(7, "uother")]);

    deps.querier.set_bank_balances(&[Coin::new(500, "uxyz")]);
    let res = execute(deps.as_mut(), mock_env(), mock_info("worker", &[]), ExecuteMsg::Harvest {})
        .unwrap();
    assert_eq!(res.messages.iter().filter(|m| m.id == REPLY_REGISTER_RECEIVED_COINS).count(), 3);
    // Alice pays less than quoted, Bob pays two denoms, Charlie pays nothing.
    for (native, other) in [(98, 0), (148, 7), (148, 7)] {
        deps.querier
            .set_bank_balances(&[Coin::new(500 + native, "uxyz"), Coin::new(other, "uother")]);
        reply(deps.as_mut(), mock_env(), chain_reply(REPLY_REGISTER_RECEIVED_COINS, None)).unwrap();
    }
    assert_eq!(unlocked(&deps), vec![Coin::new(148, "uxyz"), Coin::new(7, "uother")]);
}

#[test]
fn bond_records_the_rewards_its_delegation_withdraws() {
    let mut deps = setup_test();
    deps.querier.set_staking_delegations(&[
        Delegation::new("alice", 100, "uxyz"),
        Delegation::new("bob", 1000, "uxyz"),
        Delegation::new("charlie", 1000, "uxyz"),
    ]);
    State::default().steak_minted.save(deps.as_mut().storage, &Uint128::new(2100)).unwrap();
    deps.querier.set_accumulated_rewards("alice", &[Coin::new(9, "uxyz")]);
    deps.querier.set_accumulated_rewards("bob", &[Coin::new(40, "uxyz")]);

    deps.querier.set_bank_balances(&[Coin::new(1200, "uxyz")]);
    // Alice holds the smallest delegation, so the bond delegates to her.
    let res = execute(
        deps.as_mut(),
        mock_env(),
        mock_info("user_1", &[Coin::new(1000, "uxyz")]),
        ExecuteMsg::Bond {
            receiver: None,
            exec_msg: None,
        },
    )
    .unwrap();
    assert!(res.messages.iter().any(|m| matches!(
        &m.msg,
        CosmosMsg::Staking(StakingMsg::Delegate { validator, .. }) if validator == "alice"
    )));
    deps.querier.set_bank_balances(&[Coin::new(209, "uxyz")]);
    reply(deps.as_mut(), mock_env(), chain_reply(REPLY_REGISTER_RECEIVED_COINS, None)).unwrap();
    assert_eq!(unlocked(&deps), vec![Coin::new(9, "uxyz")]);
}

#[test]
fn overlapping_redelegations_register_only_successful_payments() {
    let mut deps = setup_test();
    deps.querier.set_staking_delegations(&[Delegation::new("alice", 900, "uxyz")]);
    deps.querier.set_accumulated_rewards("alice", &[Coin::new(11, "uxyz")]);
    deps.querier.set_bank_balances(&[Coin::new(500, "uxyz")]);
    let moves =
        execute(deps.as_mut(), mock_env(), mock_info("larry", &[]), ExecuteMsg::Rebalance {
            minimum: Uint128::zero(),
        })
        .unwrap()
        .messages;
    assert_eq!(moves.len(), 2);
    assert!(moves.iter().all(|m| matches!(&m.msg, CosmosMsg::Staking(StakingMsg::Redelegate { src_validator, .. }) if src_validator == "alice")));

    reply(deps.as_mut(), mock_env(), Reply {
        id: moves[0].id,
        result: SubMsgResult::Err("redelegation refused".into()),
    })
    .unwrap();
    assert!(unlocked(&deps).is_empty());
    deps.querier.set_bank_balances(&[Coin::new(511, "uxyz")]);
    reply(deps.as_mut(), mock_env(), chain_reply(moves[1].id, None)).unwrap();
    assert_eq!(unlocked(&deps), vec![Coin::new(11, "uxyz")]);

    // The final reply closed the observation. An unrelated later balance increase is idle.
    deps.querier.set_bank_balances(&[Coin::new(999, "uxyz")]);
    reply(deps.as_mut(), mock_env(), chain_reply(REPLY_REGISTER_RECEIVED_COINS, None)).unwrap();
    assert_eq!(unlocked(&deps), vec![Coin::new(11, "uxyz")]);
}

/// `MsgUndelegateResponse { completion_time: Timestamp { seconds, nanos } }`.
fn undelegate_response(seconds: u64, nanos: u32) -> Vec<u8> {
    fn varint(mut n: u64, out: &mut Vec<u8>) {
        loop {
            let byte = (n & 0x7f) as u8;
            n >>= 7;
            out.push(
                byte | if n > 0 {
                    0x80
                } else {
                    0
                },
            );
            if n == 0 {
                break;
            }
        }
    }
    let mut timestamp = vec![0x08];
    varint(seconds, &mut timestamp);
    if nanos > 0 {
        timestamp.push(0x10);
        varint(u64::from(nanos), &mut timestamp);
    }
    let mut out = vec![0x0a];
    varint(timestamp.len() as u64, &mut out);
    out.extend(timestamp);
    // amount (field 2), as SDK 0.50 adds: Coin { denom: "uxyz", amount: "5" }
    out.extend([0x12, 0x09, 0x0a, 0x04, b'u', b'x', b'y', b'z', 0x12, 0x01, b'5']);
    out
}

#[test]
fn completion_time_is_read_from_the_undelegate_response() {
    assert_eq!(undelegate_completion(&undelegate_response(1_795_920_194, 0)), Some(1_795_920_194));
    assert_eq!(undelegate_completion(&undelegate_response(1_795_920_194, 1)), Some(1_795_920_195));
    assert_eq!(undelegate_completion(&undelegate_response(u64::MAX, 1)), None);
    assert_eq!(undelegate_completion(&undelegate_response(1_795_920_194, 1_000_000_000)), None);
    assert_eq!(undelegate_completion(&[10, 3, 8, 1, 16]), None);
    assert_eq!(undelegate_completion(&[]), None);
    assert_eq!(undelegate_completion(&[0x0a, 0x05, 0x08]), None);
}

#[test]
fn submitted_batch_takes_the_chain_completion_time_without_reply_events() {
    let chain_end = 269201 + 1209600;
    assert_batch_completion([Some(chain_end); 3], chain_end, true);
}

#[test]
fn partial_or_differing_completion_times_keep_early_payments_reserved() {
    let short = 269201 + 1209600;
    let estimate = 269201 + 1814400;
    let long = estimate + 7;
    assert_batch_completion([Some(short), None, Some(short)], estimate, false);
    assert_batch_completion([None, Some(long), Some(short)], long, false);
    assert_batch_completion([Some(long), Some(short), Some(short)], long, false);
}

fn assert_batch_completion(ends: [Option<u64>; 3], expected: u64, uniform: bool) {
    let replies = ends
        .iter()
        .map(|end| chain_reply(REPLY_UNDELEGATE, end.map(|s| undelegate_response(s, 0))))
        .collect();
    assert_batch_replies(mock_env_at_timestamp(269201), replies, expected, uniform);
}

fn assert_batch_replies(env: Env, replies: Vec<Reply>, expected: u64, uniform: bool) {
    let mut deps = setup_test();
    let state = State::default();
    deps.querier.set_staking_delegations(&[
        Delegation::new("alice", 345782, "uxyz"),
        Delegation::new("bob", 345782, "uxyz"),
        Delegation::new("charlie", 345781, "uxyz"),
    ]);
    state.steak_minted.save(deps.as_mut().storage, &Uint128::new(1_012_043)).unwrap();
    state
        .pending_batch
        .save(deps.as_mut().storage, &PendingBatch {
            id: 1,
            usteak_to_burn: Uint128::new(92876),
            est_unbond_start_time: 269200,
        })
        .unwrap();

    let res = execute(
        deps.as_mut(),
        env.clone(),
        mock_info(MOCK_CONTRACT_ADDR, &[]),
        ExecuteMsg::SubmitBatch {},
    )
    .unwrap();
    let undelegations = res.messages.iter().filter(|m| m.id == REPLY_UNDELEGATE).count();
    assert_eq!(undelegations, 3);
    let batch = previous_batches().load(deps.as_ref().storage, 1).unwrap();
    assert_eq!(batch.est_unbond_end_time, 269201 + 1814400);

    assert_eq!(replies.len(), undelegations);
    for msg in replies {
        reply(deps.as_mut(), env.clone(), msg).unwrap();
    }
    let batch: Batch = previous_batches().load(deps.as_ref().storage, 1).unwrap();
    assert_eq!(batch.est_unbond_end_time, expected);
    assert_eq!(
        crate::state::CHAIN_REPORTED_END
            .may_load(deps.as_ref().storage, 1)
            .unwrap()
            .unwrap_or(false),
        uniform
    );
}

#[test]
fn a_completion_not_after_the_submitting_block_keeps_the_estimate() {
    let estimate = 269201 + 1814400;
    // Same second as the submission, and long before it: neither is a real completion.
    assert_batch_completion([Some(269201); 3], estimate, false);
    assert_batch_completion([Some(1); 3], estimate, false);
}

#[test]
fn completions_are_compared_at_block_precision_before_rounding() {
    let mut env = mock_env_at_timestamp(269201);
    env.block.time = env.block.time.plus_nanos(500_000_000);
    let estimate = 269201 + 1814400;
    for (nanos, event_time, expected, uniform) in [
        (499_999_999, "1970-01-04T02:46:41.499999999Z", estimate, false),
        (500_000_000, "1970-01-04T02:46:41.500000000Z", estimate, false),
        (500_000_001, "1970-01-04T02:46:41.500000001Z", 269202, true),
    ] {
        let data = chain_reply(REPLY_UNDELEGATE, Some(undelegate_response(269201, nanos)));
        assert_batch_replies(env.clone(), vec![data; 3], expected, uniform);
        let mut event = chain_reply(REPLY_UNDELEGATE, None);
        if let SubMsgResult::Ok(r) = &mut event.result {
            r.events.push(Event::new("unbond").add_attribute("completion_time", event_time));
        }
        assert_batch_replies(env.clone(), vec![event; 3], expected, uniform);
    }
}

#[test]
fn stale_reply_data_allows_a_valid_event_completion() {
    let mut msg = chain_reply(REPLY_UNDELEGATE, Some(undelegate_response(1, 0)));
    if let SubMsgResult::Ok(response) = &mut msg.result {
        response.events.push(
            Event::new("unbond").add_attribute("completion_time", "1970-01-04T03:46:43.1+01:00"),
        );
    }
    assert_batch_replies(mock_env_at_timestamp(269201), vec![msg; 3], 269204, true);
}

#[test]
fn a_chain_reported_end_counts_as_possibly_paid_within_its_rounding_second() {
    use crate::execute::{Owed, native_owed_to_batches};
    let mut deps = setup_test();
    crate::state::NATIVE_RESERVED.save(deps.as_mut().storage, &Uint128::zero()).unwrap();
    let batch = Batch {
        id: 9,
        reconciled: false,
        total_shares: Uint128::new(100),
        amount_unclaimed: Uint128::new(1000),
        // Rounded up from a completion during second 50_000.
        est_unbond_end_time: 50_001,
    };
    crate::state::previous_batches().save(deps.as_mut().storage, batch.id, &batch).unwrap();
    crate::state::CHAIN_REPORTED_END.save(deps.as_mut().storage, batch.id, &true).unwrap();
    let owed =
        |now| native_owed_to_batches(deps.as_ref().storage, Owed::PossiblyPaid(now)).unwrap();
    assert_eq!(owed(49_999), Some(Uint128::zero()));
    assert_eq!(owed(50_000), Some(Uint128::new(1000)));
    // A payout already in the balance cannot cover a shortfall in recorded harvest rewards.
    let env = mock_env_at_timestamp(50_000);
    deps.querier.set_bank_balances(&[Coin::new(1100, "uxyz")]);
    State::default()
        .unlocked_coins
        .save(deps.as_mut().storage, &vec![Coin::new(300, "uxyz")])
        .unwrap();
    let (_, available) =
        crate::execute::reinvestable(deps.as_ref(), &env, "uxyz", Uint128::zero()).unwrap();
    assert_eq!(available, Uint128::new(100));
}

#[test]
fn migration_drops_the_old_batch_completion_record() {
    let mut deps = setup_test();
    deps.as_mut().storage.set(b"submitted_batch_001", b"[1,null]");
    crate::contract::migrate(deps.as_mut(), mock_env(), Default::default()).unwrap();
    assert!(deps.as_ref().storage.get(b"submitted_batch_001").is_none());
}
