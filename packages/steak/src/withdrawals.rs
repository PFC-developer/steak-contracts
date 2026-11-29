//! Observe rewards paid by the leading staking submessages, before any callbacks or bank sends.

use std::collections::BTreeSet;

use cosmwasm_std::{
    Addr, Coin, CosmosMsg, DistributionMsg, QuerierWrapper, ReplyOn, Response, StakingMsg,
    StdResult, Storage, Uint128,
};
use cw_storage_plus::Item;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Snapshot {
    balances: Vec<Coin>,
    remaining: usize,
    // A bond spends principal in the first (and only) delegate submessage.
    spend: Option<Coin>,
}

const SNAPSHOT: Item<Snapshot> = Item::new("staking_reward_balances");

/// The hubs dispatch either a single delegate or a series of withdrawals, undelegations or
/// isolated redelegations. These precede all other messages in their response. Limit the
/// observation to that prefix so token callbacks, fees and bank sends cannot affect it.
pub fn snapshot(
    storage: &mut dyn Storage,
    querier: &QuerierWrapper,
    address: &Addr,
    response: &Response,
    native_denom: impl FnOnce(&dyn Storage) -> StdResult<String>,
) -> StdResult<()> {
    let mut validators = BTreeSet::new();
    let mut remaining = 0;
    let mut spend = None;
    for msg in &response.messages {
        if !matches!(msg.reply_on, ReplyOn::Always | ReplyOn::Success) {
            break;
        }
        match &msg.msg {
            CosmosMsg::Staking(StakingMsg::Delegate {
                validator,
                amount,
            }) if remaining == 0 => {
                validators.insert(validator);
                spend = Some(amount.clone());
                remaining = 1;
                break;
            },
            CosmosMsg::Staking(StakingMsg::Undelegate {
                validator,
                ..
            })
            | CosmosMsg::Distribution(DistributionMsg::WithdrawDelegatorReward {
                validator,
            }) => {
                validators.insert(validator);
            },
            CosmosMsg::Staking(StakingMsg::Redelegate {
                src_validator,
                dst_validator,
                ..
            }) => {
                validators.insert(src_validator);
                validators.insert(dst_validator);
            },
            _ => break,
        }
        remaining += 1;
    }
    if remaining == 0 {
        return Ok(());
    }

    // A delegation query discovers additional reward denoms. Its quoted amounts are never
    // booked. A failed lookup on an isolated move still allows native rewards to be measured.
    let mut denoms = BTreeSet::from([native_denom(storage)?]);
    for validator in validators {
        if let Ok(Some(full)) = querier.query_delegation(address, validator) {
            denoms.extend(full.accumulated_rewards.into_iter().map(|c| c.denom));
        }
    }
    let balances = denoms
        .into_iter()
        .map(|denom| querier.query_balance(address, denom))
        .collect::<StdResult<_>>()?;
    SNAPSHOT.save(storage, &Snapshot {
        balances,
        remaining,
        spend,
    })
}

/// Measure this submessage in isolation. A failed submessage rolls back all its bank writes.
/// Every reply advances the baseline, including replies whose events provide the receipt.
pub fn settle(
    storage: &mut dyn Storage,
    querier: &QuerierWrapper,
    address: &Addr,
    succeeded: bool,
) -> StdResult<Vec<Coin>> {
    let Some(mut snapshot) = SNAPSHOT.may_load(storage)? else {
        return Ok(vec![]);
    };
    let mut rewards = vec![];
    if succeeded {
        for prior in &mut snapshot.balances {
            let current = querier.query_balance(address, &prior.denom)?.amount;
            let spent = snapshot
                .spend
                .as_ref()
                .filter(|c| c.denom == prior.denom)
                .map_or(Uint128::zero(), |c| c.amount);
            let received = if spent > prior.amount {
                current.checked_add(spent - prior.amount)?
            } else {
                current.saturating_sub(prior.amount - spent)
            };
            if !received.is_zero() {
                rewards.push(Coin::new(received.u128(), &prior.denom));
            }
            prior.amount = current;
        }
    }
    snapshot.spend = None;
    snapshot.remaining -= 1;
    if snapshot.remaining == 0 {
        SNAPSHOT.remove(storage);
    } else {
        SNAPSHOT.save(storage, &snapshot)?;
    }
    Ok(rewards)
}

/// Decode the completion_time field of the SDK's MsgUndelegateResponse, rounding up to seconds.
pub fn undelegate_completion(data: &[u8]) -> Option<u64> {
    use prost::Message;

    #[derive(Clone, PartialEq, Message)]
    struct UndelegateResponse {
        #[prost(message, optional, tag = "1")]
        completion_time: Option<prost_types::Timestamp>,
    }
    let time = UndelegateResponse::decode(data).ok()?.completion_time?;
    // google.protobuf.Timestamp ends at 9999-12-31. A missing/default time cannot mark a
    // contemporary unbonding as complete.
    if !(1..=253_402_300_799).contains(&time.seconds) || !(0..1_000_000_000).contains(&time.nanos) {
        return None;
    }
    Some(time.seconds as u64 + u64::from(time.nanos > 0))
}

/// Collect completion times for a single SubmitBatch dispatch. Unknown legs keep the
/// configured estimate. With different ends, some principal may arrive before the last leg.
#[derive(Serialize, Deserialize)]
pub struct BatchCompletions {
    pub batch_id: u64,
    remaining: usize,
    estimate: u64,
    latest: Option<u64>,
    same_chain_end: bool,
}

impl BatchCompletions {
    pub fn new(batch_id: u64, remaining: usize, estimate: u64) -> Self {
        Self {
            batch_id,
            remaining,
            estimate,
            latest: None,
            same_chain_end: true,
        }
    }

    /// At the final reply, return the batch end and whether every leg reported that same end.
    pub fn record(&mut self, completion: Option<u64>) -> Option<(u64, bool)> {
        let end = completion.unwrap_or(self.estimate);
        self.same_chain_end &=
            completion.is_some() && (self.latest.is_none() || self.latest == Some(end));
        self.latest = Some(self.latest.unwrap_or(end).max(end));
        self.remaining -= 1;
        if self.remaining == 0 {
            self.latest.map(|latest| (latest, self.same_chain_end))
        } else {
            None
        }
    }
}
