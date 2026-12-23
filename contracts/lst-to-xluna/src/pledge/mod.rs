//! Client for the Pledge liquid staking module. Anything unavailable, stale, mismatched or
//! contradictory is an error, so a failed read never looks like an open pool.

use std::str::FromStr;

use cosmwasm_std::{Addr, CosmosMsg, Empty, Env, QuerierWrapper, QueryRequest, Uint128};
use prost::Message;

use crate::{
    error::ContractError,
    math::{epoch_allowance, epoch_remaining},
    msg::PledgePin,
};

pub mod wire;

/// Denom of the principal deposited.
pub const BOND_DENOM: &str = "uluna";

/// Codespace of the module's registered errors.
pub const CODESPACE: &str = "liquidstaking";
/// The pool is paused.
pub const CODE_PAUSED: u32 = 2;
/// The deposit would pass the epoch mint allowance.
pub const CODE_MINT_LIMIT: u32 = 8;
/// Governance has disabled deposits.
pub const CODE_DEPOSITS_DISABLED: u32 = 25;

#[derive(Clone, Debug, PartialEq)]
pub struct PoolSnapshot {
    pub reported_backing: Uint128,
    /// Backing no higher than either the reported or the exact total.
    pub b_safe: Uint128,
    pub supply: Uint128,
    pub paused: bool,
    pub deposits_disabled: bool,
    pub pool_cap: Option<Uint128>,
    pub rewards_held: Uint128,
    pub epoch: Epoch,
    pub height: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Epoch {
    pub number: u64,
    pub supply_at_boundary: Uint128,
    pub bps: u32,
    pub floor: Uint128,
    pub minted: Uint128,
    pub allowance: Uint128,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DepositStatus {
    Open,
    Closed {
        paused: bool,
        disabled: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum PreviewOutcome {
    Success {
        /// Shares the deposit would mint.
        x: Uint128,
        /// Safe backing after the deposit.
        b_hat: Uint128,
        /// Supply after the deposit.
        s_hat: Uint128,
        /// `ceil(10,000 × E / S)`
        rate_ceil_bps: Uint128,
    },
    Refused {
        /// Code in the `liquidstaking` codespace.
        code: u32,
        /// Shares the deposit would have minted, if the module got that far.
        requested: Option<Uint128>,
    },
}

impl PoolSnapshot {
    pub fn status(&self) -> DepositStatus {
        if self.paused || self.deposits_disabled {
            DepositStatus::Closed {
                paused: self.paused,
                disabled: self.deposits_disabled,
            }
        } else {
            DepositStatus::Open
        }
    }

    /// Shares the pool may still mint this epoch.
    pub fn remaining(&self) -> Uint128 {
        epoch_remaining(self.epoch.allowance, self.epoch.minted)
    }
}

/// Read the pool at the current height. Backing and supply may be zero: callers that price
/// against them must check.
pub fn query_snapshot(
    querier: &QuerierWrapper,
    pin: &PledgePin,
    env: &Env,
) -> Result<PoolSnapshot, ContractError> {
    let res =
        stargate_query(querier, wire::WASM_SNAPSHOT_PATH, &wire::QueryWasmSnapshotRequest {})?;
    parse_snapshot(res, pin, env)
}

/// Ask what depositing `amount` would do now, with the pool state it would act on.
pub fn query_preview(
    querier: &QuerierWrapper,
    pin: &PledgePin,
    env: &Env,
    depositor: &Addr,
    amount: Uint128,
) -> Result<(PoolSnapshot, PreviewOutcome), ContractError> {
    let res: wire::QueryDepositPreviewResponse =
        stargate_query(querier, wire::DEPOSIT_PREVIEW_PATH, &wire::QueryDepositPreviewRequest {
            depositor: depositor.to_string(),
            amount: amount.to_string(),
        })?;
    let snapshot = parse_snapshot(res.snapshot.clone(), pin, env)?;
    let outcome = if res.ok {
        parse_success(&res, &snapshot)?
    } else {
        parse_refusal(&res, &snapshot)?
    };
    Ok((snapshot, outcome))
}

/// Deposit `amount` uluna. The module accepts it only below `deadline_height`, and reads zero as
/// no deadline.
pub fn deposit_msg(
    signer: &Addr,
    recipient: &Addr,
    amount: Uint128,
    min_shares: Uint128,
    deadline_height: u64,
    operation_id: &str,
) -> CosmosMsg {
    let msg = wire::MsgDeposit {
        signer: signer.to_string(),
        recipient: recipient.to_string(),
        amount: Some(wire::Coin {
            denom: BOND_DENOM.to_string(),
            amount: amount.to_string(),
        }),
        min_shares: min_shares.to_string(),
        deadline_height: i64::try_from(deadline_height).unwrap_or(i64::MAX),
        operation_id: operation_id.to_string(),
    };
    CosmosMsg::Stargate {
        type_url: wire::MSG_DEPOSIT_TYPE_URL.to_string(),
        value: msg.encode_to_vec().into(),
    }
}

fn stargate_query<T: serde::de::DeserializeOwned>(
    querier: &QuerierWrapper,
    path: &str,
    request: &impl Message,
) -> Result<T, ContractError> {
    Ok(querier.query(&QueryRequest::<Empty>::Stargate {
        path: path.to_string(),
        data: request.encode_to_vec().into(),
    })?)
}

fn parse_snapshot(
    res: wire::QueryWasmSnapshotResponse,
    pin: &PledgePin,
    env: &Env,
) -> Result<PoolSnapshot, ContractError> {
    if res.bond_denom != pin.bond_denom
        || res.receipt_denom != pin.receipt_denom
        || res.delegator_address != pin.delegator_address
    {
        return Err(ContractError::PoolIdentityMismatch {});
    }

    let height = parse_int("height", &res.height)?;
    if height != env.block.height {
        return Err(ContractError::StalePoolData {
            expected: env.block.height,
            actual: height,
        });
    }

    let snapshot = PoolSnapshot {
        reported_backing: parse_int("reported_backing", &res.reported_backing)?,
        b_safe: parse_int("b_safe", &res.b_safe)?,
        supply: parse_int("supply", &res.supply)?,
        paused: res.paused,
        deposits_disabled: res.deposits_disabled,
        pool_cap: parse_optional_int("pool_cap", &res.pool_cap)?,
        rewards_held: parse_int("rewards_held", &res.rewards_held)?,
        epoch: Epoch {
            number: parse_int("epoch", &res.epoch.epoch)?,
            supply_at_boundary: parse_int("supply_at_boundary", &res.epoch.supply_at_boundary)?,
            bps: res.epoch.max_epoch_mint_bps,
            floor: parse_int("max_epoch_mint_floor", &res.epoch.max_epoch_mint_floor)?,
            minted: parse_int("minted", &res.epoch.minted)?,
            allowance: parse_int("allowance", &res.epoch.allowance)?,
        },
        height,
    };

    if snapshot.b_safe > snapshot.reported_backing {
        return Err(inconsistent_pool("safe backing exceeds reported backing"));
    }
    let epoch = &snapshot.epoch;
    if epoch.allowance != epoch_allowance(epoch.supply_at_boundary, epoch.bps, epoch.floor)? {
        return Err(inconsistent_pool("epoch allowance does not match its inputs"));
    }
    Ok(snapshot)
}

fn parse_success(
    res: &wire::QueryDepositPreviewResponse,
    snapshot: &PoolSnapshot,
) -> Result<PreviewOutcome, ContractError> {
    if res.code != 0 || !res.codespace.is_empty() {
        return Err(inconsistent_preview("success carries an error code"));
    }
    if snapshot.status() != DepositStatus::Open {
        return Err(inconsistent_preview("success while deposits are closed"));
    }
    let x: Uint128 = parse_int("requested", &res.requested)?;
    let b_hat: Uint128 = parse_int("b_hat", &res.b_hat)?;
    let s_hat: Uint128 = parse_int("s_hat", &res.s_hat)?;
    let rate_ceil_bps: Uint128 = parse_int("rate_ceil_bps", &res.rate_ceil_bps)?;
    if x.is_zero() || b_hat.is_zero() || s_hat.is_zero() || rate_ceil_bps.is_zero() {
        return Err(inconsistent_preview("success with a zero quantity"));
    }
    if x > snapshot.remaining() {
        return Err(inconsistent_preview("success above the remaining allowance"));
    }
    Ok(PreviewOutcome::Success {
        x,
        b_hat,
        s_hat,
        rate_ceil_bps,
    })
}

fn parse_refusal(
    res: &wire::QueryDepositPreviewResponse,
    snapshot: &PoolSnapshot,
) -> Result<PreviewOutcome, ContractError> {
    if res.codespace != CODESPACE || res.code == 0 {
        return Err(inconsistent_preview("refusal is not a liquidstaking error"));
    }
    let requested = parse_optional_int("requested", &res.requested)?;
    match res.code {
        CODE_PAUSED if !snapshot.paused => {
            return Err(inconsistent_preview("refused as paused while the pool is not"));
        },
        CODE_DEPOSITS_DISABLED if !snapshot.deposits_disabled => {
            return Err(inconsistent_preview("refused as disabled while deposits are not"));
        },
        CODE_MINT_LIMIT if !requested.is_some_and(|x| x > snapshot.remaining()) => {
            return Err(inconsistent_preview("mint limit refusal within the remaining allowance"));
        },
        _ => {},
    }
    Ok(PreviewOutcome::Refused {
        code: res.code,
        requested,
    })
}

/// Parse a non-negative integer of digits only; `FromStr` alone would also accept a leading `+`.
fn parse_int<T: FromStr>(field: &str, value: &str) -> Result<T, ContractError> {
    value.bytes().all(|b| b.is_ascii_digit()).then(|| value.parse().ok()).flatten().ok_or_else(
        || ContractError::MalformedPledgeInt {
            field: field.to_string(),
            value: value.to_string(),
        },
    )
}

/// As `parse_int`, with an empty string meaning absent.
fn parse_optional_int<T: FromStr>(field: &str, value: &str) -> Result<Option<T>, ContractError> {
    if value.is_empty() {
        return Ok(None);
    }
    parse_int(field, value).map(Some)
}

fn inconsistent_pool(reason: &str) -> ContractError {
    ContractError::InconsistentPoolData {
        reason: reason.to_string(),
    }
}

fn inconsistent_preview(reason: &str) -> ContractError {
    ContractError::InconsistentPreview {
        reason: reason.to_string(),
    }
}
