//! How many unbonding requests one beneficiary can be made to hold.
//!
//! `QueueUnbond { receiver }` lets anyone queue for any address, and `WithdrawUnbonded` loads every
//! request the beneficiary holds. These tests pin the bound on that load: requests merge per
//! (batch, beneficiary), so a beneficiary holds at most one request per batch however many senders
//! name it, and a withdrawal removes every matured, reconciled request that pays out.

use cosmwasm_std::{
    Addr, Order, OwnedDeps, Uint128,
    testing::{MockApi, MockStorage, mock_info},
    to_json_binary,
};
use pfc_steak::hub::{Batch, ExecuteMsg, PendingBatch, ReceiveMsg, UnbondRequest};

use super::{custom_querier::CustomQuerier, helpers::mock_env_at_timestamp, tests::setup_test};
use crate::{
    contract::execute,
    state::{NATIVE_RESERVED, State},
};

const TARGET: &str = "converter";
/// Before the first batch's `est_unbond_start_time` (269,200), so queueing never submits.
const QUEUE_TIME: u64 = 12_345;

fn queue_for(
    deps: &mut OwnedDeps<MockStorage, MockApi, CustomQuerier>,
    sender: &str,
    amount: u128,
) {
    execute(
        deps.as_mut(),
        mock_env_at_timestamp(QUEUE_TIME),
        mock_info("steak_token", &[]),
        ExecuteMsg::Receive(cw20::Cw20ReceiveMsg {
            sender: sender.to_string(),
            amount: Uint128::new(amount),
            msg: to_json_binary(&ReceiveMsg::QueueUnbond {
                receiver: Some(TARGET.to_string()),
            })
            .unwrap(),
        }),
    )
    .unwrap();
}

/// Close the pending batch without submitting it, as if `SubmitBatch` had run.
fn roll_batch(deps: &mut OwnedDeps<MockStorage, MockApi, CustomQuerier>) {
    let state = State::default();
    let pending = state.pending_batch.load(deps.as_ref().storage).unwrap();
    state
        .pending_batch
        .save(deps.as_mut().storage, &PendingBatch {
            id: pending.id + 1,
            usteak_to_burn: Uint128::zero(),
            est_unbond_start_time: pending.est_unbond_start_time,
        })
        .unwrap();
}

fn requests_of(
    deps: &OwnedDeps<MockStorage, MockApi, CustomQuerier>,
    user: &str,
) -> Vec<UnbondRequest> {
    State::default()
        .unbond_requests
        .idx
        .user
        .prefix(user.to_string())
        .range(deps.as_ref().storage, None, None, Order::Ascending)
        .map(|item| item.unwrap().1)
        .collect()
}

#[test]
fn many_senders_merge_into_one_request_per_batch() {
    let mut deps = setup_test();

    for i in 0..200 {
        queue_for(&mut deps, &format!("stranger_{i}"), 1);
    }
    queue_for(&mut deps, TARGET, 1_000_000);

    assert_eq!(requests_of(&deps, TARGET), vec![UnbondRequest {
        id: 1,
        user: Addr::unchecked(TARGET),
        shares: Uint128::new(1_000_200),
    }]);
}

#[test]
fn requests_grow_with_batches_not_with_senders() {
    let mut deps = setup_test();

    for batch in 0..30 {
        for i in 0..20 {
            queue_for(&mut deps, &format!("stranger_{batch}_{i}"), 1);
        }
        roll_batch(&mut deps);
    }

    // 600 requests from 600 senders, one entry per batch.
    let requests = requests_of(&deps, TARGET);
    assert_eq!(requests.len(), 30);
    assert!(requests.iter().all(|r| r.shares == Uint128::new(20)));
}

#[test]
fn withdrawal_leaves_only_unmatured_batches() {
    let mut deps = setup_test();
    let state = State::default();

    for batch in 0..30u64 {
        for i in 0..5 {
            queue_for(&mut deps, &format!("stranger_{batch}_{i}"), 1_000);
        }
        roll_batch(&mut deps);
    }

    // Batches 1-27 have matured and been reconciled at 1.1 uluna per share; 28-30 are still
    // unbonding.
    let now = 1_000_000;
    let mut reserved = Uint128::zero();
    for id in 1..=30u64 {
        let matured = id <= 27;
        let batch = Batch {
            id,
            reconciled: matured,
            total_shares: Uint128::new(5_000),
            amount_unclaimed: Uint128::new(5_500),
            est_unbond_end_time: if matured {
                now - 1
            } else {
                now + 1
            },
        };
        if matured {
            reserved += batch.amount_unclaimed;
        }
        state.previous_batches.save(deps.as_mut().storage, id, &batch).unwrap();
    }
    NATIVE_RESERVED.save(deps.as_mut().storage, &reserved).unwrap();

    execute(
        deps.as_mut(),
        mock_env_at_timestamp(now),
        mock_info(TARGET, &[]),
        ExecuteMsg::WithdrawUnbonded {
            receiver: None,
        },
    )
    .unwrap();

    let left: Vec<u64> = requests_of(&deps, TARGET).iter().map(|r| r.id).collect();
    assert_eq!(left, vec![28, 29, 30]);
}

#[test]
fn request_worth_zero_stays_but_only_one_per_batch() {
    // A request whose share of a reconciled batch rounds to zero uluna is kept rather than
    // deleted (`dust_ids` in `withdraw_unbonded`). That needs the batch to be worth less than one
    // uluna per share, as after a write-down. Such leftovers still accrue at most one per batch.
    let mut deps = setup_test();
    let state = State::default();

    queue_for(&mut deps, "stranger", 1); // batch 1: 1 share
    roll_batch(&mut deps);
    queue_for(&mut deps, "stranger", 1_000); // batch 2: pays out normally
    roll_batch(&mut deps);

    let now = 1_000_000;
    let batches = [
        // Written down: 1 share of 1,000,000 is worth 999,999 / 1,000,000 uluna, which rounds to
        // 0.
        Batch {
            id: 1,
            reconciled: true,
            total_shares: Uint128::new(1_000_000),
            amount_unclaimed: Uint128::new(999_999),
            est_unbond_end_time: now - 1,
        },
        Batch {
            id: 2,
            reconciled: true,
            total_shares: Uint128::new(1_000),
            amount_unclaimed: Uint128::new(1_100),
            est_unbond_end_time: now - 1,
        },
    ];
    for batch in &batches {
        state.previous_batches.save(deps.as_mut().storage, batch.id, batch).unwrap();
    }
    NATIVE_RESERVED.save(deps.as_mut().storage, &Uint128::new(999_999 + 1_100)).unwrap();

    execute(
        deps.as_mut(),
        mock_env_at_timestamp(now),
        mock_info(TARGET, &[]),
        ExecuteMsg::WithdrawUnbonded {
            receiver: None,
        },
    )
    .unwrap();

    let left: Vec<u64> = requests_of(&deps, TARGET).iter().map(|r| r.id).collect();
    assert_eq!(left, vec![1]);
}
