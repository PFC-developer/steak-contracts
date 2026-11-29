//! Rewards that staking and distribution messages withdraw as they run.
//!
//! Delegating to, undelegating from or redelegating a delegation pays its pending rewards to the
//! delegator, as `WithdrawDelegatorReward` does. The hub records those payments in
//! `unlocked_coins` so they are reinvested at the next harvest. It used to read them from the
//! `coin_received` events in the message's reply, but wasmd passes a reply no events when the
//! submessage is not a wasm call (`x/wasm/keeper/msg_dispatcher.go`), so on chain none were ever
//! recorded.
//!
//! The amount is known before the message runs: the delegation's `accumulated_rewards`, which the
//! distribution module computes as the withdrawal will. `plan` stores it for each submessage when
//! the response is built, keyed by reply id in dispatch order; the reply takes it with `take`.
//! Each validator counts once per response, since only the first message that touches its
//! delegation withdraws anything. A message that gets no reply on success still counts toward
//! that, so a later one on the same validator is not credited with rewards already paid out.
//! When one of several isolated moves on a validator is refused, the later move pays the rewards
//! but is credited with nothing; they are left as idle balance, never recorded twice.

use std::collections::{BTreeMap, BTreeSet};

use cosmwasm_std::{
    Addr, Coin, CosmosMsg, DistributionMsg, QuerierWrapper, ReplyOn, Response, StakingMsg,
    StdResult, Storage,
};
use cw_storage_plus::Map;

use crate::types::Coins;

/// Rewards each pending reply registers, by reply id, in dispatch order.
const PLANNED_WITHDRAWALS: Map<u64, Vec<Vec<Coin>>> = Map::new("planned_withdrawals_001");

/// Validators whose delegation the message withdraws rewards from.
fn touched_validators(msg: &CosmosMsg) -> Vec<&str> {
    match msg {
        CosmosMsg::Staking(StakingMsg::Delegate {
            validator,
            ..
        })
        | CosmosMsg::Staking(StakingMsg::Undelegate {
            validator,
            ..
        })
        | CosmosMsg::Distribution(DistributionMsg::WithdrawDelegatorReward {
            validator,
        }) => vec![validator.as_str()],
        CosmosMsg::Staking(StakingMsg::Redelegate {
            src_validator,
            dst_validator,
            ..
        }) => vec![src_validator.as_str(), dst_validator.as_str()],
        _ => vec![],
    }
}

/// Record what each staking or distribution submessage of `response` will withdraw.
pub(crate) fn plan(
    storage: &mut dyn Storage,
    querier: &QuerierWrapper,
    delegator: &Addr,
    response: &Response,
) -> StdResult<()> {
    let mut seen = BTreeSet::new();
    let mut queues: BTreeMap<u64, Vec<Vec<Coin>>> = BTreeMap::new();
    for submsg in &response.messages {
        let validators = touched_validators(&submsg.msg);
        if validators.is_empty() {
            continue;
        }
        let mut withdrawn = Coins(vec![]);
        for validator in validators {
            if !seen.insert(validator.to_string()) {
                continue;
            }
            if let Some(full) = querier.query_delegation(delegator, validator)? {
                for coin in full.accumulated_rewards.iter().filter(|c| !c.amount.is_zero()) {
                    withdrawn.add(coin)?;
                }
            }
        }
        if matches!(submsg.reply_on, ReplyOn::Always | ReplyOn::Success) {
            queues.entry(submsg.id).or_default().push(withdrawn.0);
        }
    }
    for (id, queue) in queues {
        PLANNED_WITHDRAWALS.save(storage, id, &queue)?;
    }
    Ok(())
}

/// The rewards planned for the next reply with this id (none if nothing was planned).
pub(crate) fn take(storage: &mut dyn Storage, id: u64) -> StdResult<Vec<Coin>> {
    let mut queue = PLANNED_WITHDRAWALS.may_load(storage, id)?.unwrap_or_default();
    if queue.is_empty() {
        return Ok(vec![]);
    }
    let next = queue.remove(0);
    if queue.is_empty() {
        PLANNED_WITHDRAWALS.remove(storage, id);
    } else {
        PLANNED_WITHDRAWALS.save(storage, id, &queue)?;
    }
    Ok(next)
}
