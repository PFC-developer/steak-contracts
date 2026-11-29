//! Rewards withdrawn by staking and distribution messages, as on chain: wasmd passes replies to
//! those messages no events, so the hub must not depend on `coin_received` events to record them.

use cosmwasm_std::{
    Addr, Coin, CosmosMsg, DistributionMsg, Reply, Response, StakingMsg, SubMsg, SubMsgResponse,
    SubMsgResult, Uint128,
    testing::{MOCK_CONTRACT_ADDR, mock_env, mock_info},
};
use pfc_steak::{
    hub::{Batch, PendingBatch},
    hub_tf::ExecuteMsg,
};

use super::{helpers::mock_env_at_timestamp, tests::setup_test};
use crate::{
    contract::{
        REPLY_REDELEGATE_INACTIVE_BASE, REPLY_REGISTER_RECEIVED_COINS, REPLY_UNDELEGATE, execute,
        reply,
    },
    helpers::undelegate_completion,
    state::{State, previous_batches},
    types::Delegation,
    withdrawals,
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

    let res = execute(deps.as_mut(), mock_env(), mock_info("worker", &[]), ExecuteMsg::Harvest {})
        .unwrap();
    assert_eq!(res.messages.iter().filter(|m| m.id == REPLY_REGISTER_RECEIVED_COINS).count(), 3);
    for _ in 0..3 {
        reply(deps.as_mut(), mock_env(), chain_reply(REPLY_REGISTER_RECEIVED_COINS, None)).unwrap();
    }
    assert_eq!(unlocked(&deps), vec![Coin::new(150, "uxyz"), Coin::new(7, "uother")]);
    // Every planned withdrawal was consumed.
    assert!(
        withdrawals::take(deps.as_mut().storage, REPLY_REGISTER_RECEIVED_COINS).unwrap().is_empty()
    );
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
    reply(deps.as_mut(), mock_env(), chain_reply(REPLY_REGISTER_RECEIVED_COINS, None)).unwrap();
    assert_eq!(unlocked(&deps), vec![Coin::new(9, "uxyz")]);
}

#[test]
fn a_validator_counts_once_per_response() {
    let mut deps = setup_test();
    deps.querier.set_staking_delegations(&[
        Delegation::new("alice", 1000, "uxyz"),
        Delegation::new("bob", 1000, "uxyz"),
    ]);
    deps.querier.set_accumulated_rewards("alice", &[Coin::new(11, "uxyz")]);
    deps.querier.set_accumulated_rewards("bob", &[Coin::new(22, "uxyz")]);
    let redelegate = |dst: &str| {
        CosmosMsg::Staking(StakingMsg::Redelegate {
            src_validator: "alice".into(),
            dst_validator: dst.into(),
            amount: Coin::new(10, "uxyz"),
        })
    };
    let response = Response::new()
        // A plain message: it withdraws Alice's rewards but has no reply to record them.
        .add_message(CosmosMsg::Distribution(DistributionMsg::WithdrawDelegatorReward {
            validator: "alice".into(),
        }))
        .add_submessage(SubMsg::reply_always(redelegate("bob"), REPLY_REDELEGATE_INACTIVE_BASE))
        .add_submessage(SubMsg::reply_always(
            redelegate("bob"),
            REPLY_REDELEGATE_INACTIVE_BASE + 1,
        ));
    let querier = cosmwasm_std::QuerierWrapper::<cosmwasm_std::Empty>::new(&deps.querier);
    let delegator = Addr::unchecked(MOCK_CONTRACT_ADDR);
    withdrawals::plan(&mut deps.storage, &querier, &delegator, &response).unwrap();

    let storage = &mut deps.storage;
    assert_eq!(withdrawals::take(storage, REPLY_REDELEGATE_INACTIVE_BASE).unwrap(), vec![
        Coin::new(22, "uxyz")
    ]);
    assert!(withdrawals::take(storage, REPLY_REDELEGATE_INACTIVE_BASE + 1).unwrap().is_empty());
}

#[test]
fn a_refused_isolated_redelegation_records_nothing() {
    let mut deps = setup_test();
    State::default().unlocked_coins.save(deps.as_mut().storage, &vec![]).unwrap();
    deps.querier.set_staking_delegations(&[Delegation::new("alice", 1000, "uxyz")]);
    deps.querier.set_accumulated_rewards("alice", &[Coin::new(11, "uxyz")]);
    let response = Response::new().add_submessage(SubMsg::reply_always(
        CosmosMsg::Staking(StakingMsg::Redelegate {
            src_validator: "alice".into(),
            dst_validator: "bob".into(),
            amount: Coin::new(10, "uxyz"),
        }),
        REPLY_REDELEGATE_INACTIVE_BASE,
    ));
    let querier = cosmwasm_std::QuerierWrapper::<cosmwasm_std::Empty>::new(&deps.querier);
    withdrawals::plan(&mut deps.storage, &querier, &Addr::unchecked(MOCK_CONTRACT_ADDR), &response)
        .unwrap();

    reply(deps.as_mut(), mock_env(), Reply {
        id: REPLY_REDELEGATE_INACTIVE_BASE,
        result: SubMsgResult::Err("redelegation to this validator already in progress".into()),
    })
    .unwrap();
    assert!(unlocked(&deps).is_empty());
    assert!(
        withdrawals::take(deps.as_mut().storage, REPLY_REDELEGATE_INACTIVE_BASE)
            .unwrap()
            .is_empty()
    );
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
    assert_eq!(undelegate_completion(&[]), None);
    assert_eq!(undelegate_completion(&[0x0a, 0x05, 0x08]), None);
}

#[test]
fn submitted_batch_takes_the_chain_completion_time_without_reply_events() {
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
        mock_env_at_timestamp(269201),
        mock_info(MOCK_CONTRACT_ADDR, &[]),
        ExecuteMsg::SubmitBatch {},
    )
    .unwrap();
    let undelegations = res.messages.iter().filter(|m| m.id == REPLY_UNDELEGATE).count();
    assert_eq!(undelegations, 3);
    let batch = previous_batches().load(deps.as_ref().storage, 1).unwrap();
    assert_eq!(batch.est_unbond_end_time, 269201 + 1814400);

    // The chain's unbonding is shorter than the configured period: its completion wins.
    let chain_end = 269201 + 1209600;
    for _ in 0..undelegations {
        reply(
            deps.as_mut(),
            mock_env_at_timestamp(269201),
            chain_reply(REPLY_UNDELEGATE, Some(undelegate_response(chain_end, 0))),
        )
        .unwrap();
    }
    let batch: Batch = previous_batches().load(deps.as_ref().storage, 1).unwrap();
    assert_eq!(batch.est_unbond_end_time, chain_end);
}
