//! Observe rewards paid by the leading staking submessages, before any callbacks or bank sends.

use std::collections::BTreeSet;

use cosmwasm_std::{
    Addr, Binary, Coin, CosmosMsg, DistributionMsg, Event, QuerierWrapper, ReplyOn, Response,
    StakingMsg, StdResult, Storage, Timestamp, Uint128,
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
    let (seconds, nanos) = decode_completion(data)?;
    Some(seconds + u64::from(nanos > 0))
}

fn decode_completion(data: &[u8]) -> Option<(u64, u64)> {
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
    Some((time.seconds as u64, time.nanos as u64))
}

/// Read the SDK response first, falling back to unbond events when it has no valid future end.
/// Compare at block precision; only the stored batch deadline is rounded to whole seconds.
pub fn unbond_completion(
    data: Option<&Binary>,
    events: &[Event],
    submitted: Timestamp,
) -> Option<u64> {
    let future_end = |(seconds, nanos)| {
        ((seconds, nanos) > (submitted.seconds(), submitted.subsec_nanos()))
            .then_some(seconds + u64::from(nanos > 0))
    };
    data.and_then(|data| decode_completion(data.as_slice())).and_then(future_end).or_else(|| {
        events
            .iter()
            .filter(|event| event.ty == "unbond")
            .flat_map(|event| &event.attributes)
            .filter(|attr| attr.key == "completion_time")
            .filter_map(|attr| parse_event_time(&attr.value).and_then(future_end))
            .max()
    })
}

/// Parse an RFC 3339 timestamp (`2006-01-02T15:04:05Z`, optionally with fractional seconds or a
/// `±hh:mm` offset), as the staking module writes an unbonding's `completion_time`, into Unix
/// seconds and nanoseconds. Sub-nanosecond fractions round up to the next nanosecond.
fn parse_event_time(value: &str) -> Option<(u64, u64)> {
    let bytes = value.as_bytes();
    let digits = |from: usize, len: usize| -> Option<i64> {
        let part = value.get(from..from + len)?;
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    if bytes.len() < 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    if bytes[10] != b'T' && bytes[10] != b't' {
        return None;
    }
    let (year, month, day) = (digits(0, 4)?, digits(5, 2)?, digits(8, 2)?);
    let (hour, minute, second) = (digits(11, 2)?, digits(14, 2)?, digits(17, 2)?);
    let days_in_month = match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return None,
    };
    if !(1..=days_in_month).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }

    let mut rest = &value[19..];
    let mut nanos = 0;
    if let Some(fraction) = rest.strip_prefix('.') {
        let len = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if len == 0 {
            return None;
        }
        let precision = len.min(9);
        nanos = fraction[..precision].parse::<u64>().ok()? * 10u64.pow(9 - precision as u32);
        nanos += u64::from(fraction[precision..len].bytes().any(|b| b != b'0'));
        rest = &fraction[len..];
    }
    let offset = match rest {
        "Z" | "z" => 0,
        _ if rest.len() == 6 && rest.as_bytes()[3] == b':' => {
            let sign = match rest.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let start = value.len() - rest.len();
            let hours = digits(start + 1, 2)?;
            let minutes = digits(start + 4, 2)?;
            if hours > 23 || minutes > 59 {
                return None;
            }
            sign * (hours * 3600 + minutes * 60)
        },
        _ => return None,
    };

    // Days since 1970-01-01 for a proleptic Gregorian date (H. Hinnant's days_from_civil).
    let y = if month <= 2 {
        year - 1
    } else {
        year
    };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;

    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second - offset;
    if seconds < 0 {
        None
    } else {
        Some((seconds as u64, nanos))
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_fallback_ignores_malformed_dates_and_keeps_the_latest_valid_end() {
        let events = [
            "2025-02-29T00:00:00Z",
            "2026-12-01T00:00:00+01:60",
            "1970-01-01T01:00:01.0000000001+01:00",
            "1970-01-01T00:00:01Z",
        ]
        .map(|s| Event::new("unbond").add_attribute("completion_time", s));
        assert_eq!(unbond_completion(None, &events, Timestamp::from_seconds(1)), Some(2));
    }
}
