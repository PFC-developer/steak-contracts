use std::{fmt::Display, str::FromStr};

use cosmwasm_schema::cw_serde;
//
use cosmwasm_std::{Decimal, Uint128};

use crate::hub::CallbackMsg;

#[cw_serde]
pub enum TokenFactoryType {
    CosmWasm = 1,
    Kujira = 2,
    Injective = 3,
    Osmosis = 4,
}
impl Display for TokenFactoryType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let str = match &self {
            TokenFactoryType::CosmWasm => String::from("CosmWasm"),
            TokenFactoryType::Kujira => String::from("Kujira"),
            TokenFactoryType::Injective => String::from("Injective"),
            TokenFactoryType::Osmosis => String::from("Osmosis"),
        };
        write!(f, "{}", str)
    }
}
impl FromStr for TokenFactoryType {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "CosmWasm" => Ok(TokenFactoryType::CosmWasm),
            "Kujira" => Ok(TokenFactoryType::Kujira),
            "Injective" => Ok(TokenFactoryType::Injective),
            "Osmosis" => Ok(TokenFactoryType::Osmosis),
            _ => Err(()),
        }
    }
}

#[cw_serde]
pub struct InstantiateMsg {
    /// Account who can call certain privileged functions
    pub owner: String,
    /// How often the un-bonding queue is to be executed, in seconds
    pub epoch_period: u64,
    /// The staking module's un-bonding time, in seconds
    pub unbond_period: u64,
    /// Initial set of validators who will receive the delegations
    pub validators: Vec<String>,
    /// denomination of coins to steak (uXXXX)
    pub denom: String,
    /// denomination of the steak token (eg steakLuna)
    pub steak_denom: String,
    /// type of fee account
    pub fee_account_type: String,
    /// Fee Account to send fees too
    pub fee_account: String,
    /// Fee "1.00 = 100%"
    pub fee_amount: Decimal,
    /// Max Fee "1.00 = 100%"
    pub max_fee_amount: Decimal,
    // different chains have different token factory implementations
    pub token_factory: String,
    /// The Dust collector contract
    pub dust_collector: Option<String>,
}

#[cw_serde]
pub enum ExecuteMsg {
    /// Bond specified amount of Luna
    Bond {
        receiver: Option<String>,
        exec_msg: Option<String>,
    },
    /// Bond specified amount of Luna
    Unbond {
        receiver: Option<String>,
    },

    /// Withdraw Luna that have finished un-bonding in previous batches
    WithdrawUnbonded {
        receiver: Option<String>,
    },
    /// Withdraw Luna that has finished unbonding in previous batches, for given address
    WithdrawUnbondedAdmin {
        address: String,
    },
    /// Add a validator to the whitelist; callable by the owner
    AddValidator {
        validator: String,
    },
    /// Remove a validator from the whitelist; callable by the owner
    RemoveValidator {
        validator: String,
    },
    /// Remove a validator from the whitelist; callable by the owner. Does not undelegate. use for
    /// typos
    RemoveValidatorEx {
        validator: String,
    },

    /// Pause a validator from accepting new delegations
    PauseValidator {
        validator: String,
    },
    /// Unpause a validator from accepting new delegations
    UnPauseValidator {
        validator: String,
    },

    /// Transfer ownership to another account; will not take effect unless the new owner accepts
    TransferOwnership {
        new_owner: String,
    },
    /// Accept an ownership transfer
    AcceptOwnership {},
    /// Claim staking rewards, swap all for Luna, and restake
    Harvest {},
    /// Owner only. Use redelegations to even out stake across the active validators the chain has
    /// bonded, draining paused, removed and unbonded validators. Each move is an isolated
    /// submessage (refusals are reported as `steakhub/redelegation_skipped`); at most 50 per call.
    Rebalance {
        minimum: Uint128,
    },
    /// redelegate stake from one validator to another
    Redelegate {
        validator_from: String,
        validator_to: String,
    },
    /// Owner only; does not accept funds. Burn derivative tokens the hub holds beyond those queued
    /// for unbonding and its dead shares: tokens sent to the hub directly instead of through
    /// unbond can never be redeemed, so burning them returns their backing to the remaining
    /// holders.
    BurnStraySteak {},
    /// Owner only. Delegate native that sits in the contract unaccounted for (see
    /// `QueryMsg::IdleFunds`). Proportional shares are locked in the hub at the same time, so the
    /// sweep does not move the exchange rate at once; they are then burned in a straight line over
    /// the idle release period (see `SetIdleReleasePeriod`, default 30 days), which hands the swept
    /// value to holders gradually. Shares still locked from an earlier sweep are released together
    /// with the new ones over a fresh period. `amount` defaults to all of the idle funds and may
    /// not exceed it. No fee is taken. Attached funds are refused.
    ReinvestIdle {
        amount: Option<Uint128>,
    },
    /// Owner only. Redelegate all stake held on validators that are not in the active set (paused,
    /// or removed without redelegation) onto the active validators the chain currently has bonded,
    /// evening them out.
    ///
    /// Each redelegation is dispatched as its own submessage, so one the staking module refuses
    /// (for example a transitive redelegation, or the per-validator-pair entry limit) is skipped
    /// and reported in a `steakhub/redelegation_skipped` event while the rest go through. wasmd
    /// redacts submessage errors, so the event's `reason` is the error code
    /// (`codespace: staking, code: N`), and its `index` matches a `steakhub/redelegation_planned`
    /// event that names the validators.
    ///
    /// The plan is recomputed from on-chain delegations on every call, so re-run it once blocking
    /// redelegations mature. A source that is blocked is planned again on every run; pass it in
    /// `exclude` (which skips a validator as both source and destination) so it does not use up
    /// `limit`. `limit` caps the number of redelegations sent in one call (default 25, max 50).
    RedelegateInactive {
        limit: Option<u32>,
        exclude: Option<Vec<String>>,
    },
    /// Update Luna amounts in unbonding batches to reflect any slashing or rounding errors.
    ///
    /// A batch is reconciled only by a call in a later block than the one in which it was first
    /// observed past its estimated unbonding end (the staking module pays out at the end of a
    /// block). So `Reconcile` followed by `WithdrawUnbonded` in the same transaction cannot
    /// withdraw a batch that has only just matured: send the withdrawal in a later block. After a
    /// migration that finds an already-matured batch, a later-block `Reconcile` also finalises the
    /// one-time reserve initialisation before withdrawals resume.
    Reconcile {},
    /// Submit the current pending batch of unbonding requests to be unbonded. Does not accept
    /// funds. Refused before the batch's `est_unbond_start_time`. After it, an empty batch is not
    /// submitted: its start time moves one `epoch_period` past now (same batch id, event
    /// `steakhub/empty_batch_skipped`), so a keeper calling this every epoch never fails and the
    /// next request still waits for others. If seven earlier batches may still occupy the staking
    /// module's unbonding entries, submission is deferred without messages and emits
    /// `steakhub/submit_batch_deferred`; a matured entry remains occupied until it was observed in
    /// an earlier block.
    SubmitBatch {},
    /// Set unbond period
    SetUnbondPeriod {
        unbond_period: u64,
    },
    /// Owner only. Seconds over which the shares a `ReinvestIdle` sweep locks are released to
    /// holders (default 30 days). Takes effect from the next sweep; 0 credits a sweep to holders
    /// at once.
    SetIdleReleasePeriod {
        period: u64,
    },

    /// Transfer Fee collection account to another account
    TransferFeeAccount {
        fee_account_type: String,
        new_fee_account: String,
    },
    /// Update fee collection amount
    UpdateFee {
        new_fee: Decimal,
    },
    /// Callbacks; can only be invoked by the contract itself
    Callback(CallbackMsg),
    /// Set Dust Collector Contract
    SetDustCollector {
        dust_collector: Option<String>,
    },
    /// Collect the Dust
    CollectDust {
        max_tokens: u32,
    },
    /// Return the Dust in shiny 'base denom'
    ReturnDenom {},
    /// admin: setBaseDenom - in case you muck up the init and need to change it
    SetBaseDenom {
        new_denom: String,
    },
    /// change tokenfactory type (ADMIN only)
    ChangeTokenFactory {
        token_factory_type: String,
    },
}
