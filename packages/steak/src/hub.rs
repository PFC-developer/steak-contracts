use std::{fmt::Display, str::FromStr};

use cosmwasm_std::{
    Addr, Binary, Coin, CosmosMsg, Decimal, StdResult, Uint128, WasmMsg, to_json_binary,
};
use cw20::Cw20ReceiveMsg;
use cw20_base::msg::InstantiateMarketingInfo as Cw20InstantiateMarketingInfo;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
pub enum Cw20HookMsg {
    Distribute {},
    Transfer {},
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
pub enum EnterpriseCw20HookMsg {
    Distribute {},
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
pub struct InstantiateMsg {
    /// Code ID of the CW20 token contract
    pub cw20_code_id: u64,
    /// Account who can call certain privileged functions
    pub owner: String,
    /// Name of the liquid staking token
    pub name: String,
    /// Symbol of the liquid staking token
    pub symbol: String,
    /// Number of decimals of the liquid staking token
    pub decimals: u8,
    /// How often the unbonding queue is to be executed, in seconds
    pub epoch_period: u64,
    /// The staking module's unbonding time, in seconds
    pub unbond_period: u64,
    /// Initial set of validators who will receive the delegations
    pub validators: Vec<String>,
    /// denomination of coins to steak (uXXXX)
    pub denom: String,
    /// type of fee account
    pub fee_account_type: String,
    /// Fee Account to send fees too
    pub fee_account: String,
    /// Fee "1.00 = 100%"
    pub fee_amount: Decimal,
    /// Max Fee "1.00 = 100%"
    pub max_fee_amount: Decimal,
    /// label for the CW20 token we create
    pub label: Option<String>,
    /// Marketing info for the CW20 we create
    pub marketing: Option<Cw20InstantiateMarketingInfo>,
    pub dust_collector: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExecuteMsg {
    /// Implements the Cw20 receiver interface
    Receive(Cw20ReceiveMsg),
    /// Bond specified amount of Luna
    Bond {
        receiver: Option<String>,
        exec_msg: Option<Binary>,
    },
    /// Bond specified amount of Luna, just minting it directly (cw-20 version only)
    BondEx {
        receiver: Option<String>,
    },
    /// Withdraw Luna that have finished unbonding in previous batches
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
    // Set The Duster.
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
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReceiveMsg {
    /// Submit an unbonding request to the current unbonding queue; automatically invokes `unbond`
    /// if `epoch_time` has elapsed since when the last unbonding queue was executed.
    QueueUnbond {
        receiver: Option<String>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CallbackMsg {
    /// Following the swaps, stake the Luna acquired to the whitelisted validators
    Reinvest {},
    /// Following inactive-validator redelegations, withdraw the remaining validator rewards
    /// without replacing the balance baseline captured before those redelegations. `exclude` is
    /// the caller's `RedelegateInactive` exclude list, passed on to the reinvest.
    HarvestAfterRedelegation {
        #[serde(default)]
        exclude: Vec<String>,
    },
    /// Reinvest rewards if the preceding operations produced any; otherwise succeed as a no-op.
    /// Validators in `exclude` are not chosen for the reinvest delegation.
    ReinvestIfNeeded {
        #[serde(default)]
        exclude: Vec<String>,
    },
}

impl CallbackMsg {
    pub fn into_cosmos_msg(&self, contract_addr: &Addr) -> StdResult<CosmosMsg> {
        Ok(CosmosMsg::Wasm(WasmMsg::Execute {
            contract_addr: contract_addr.to_string(),
            msg: to_json_binary(&ExecuteMsg::Callback(self.clone()))?,
            funds: vec![],
        }))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QueryMsg {
    /// The contract's configurations. Response: `ConfigResponse`
    Config {},
    /// Native held by the contract that nothing accounts for (not delegated, not recorded as
    /// rewards to reinvest, not owed to an unbonding batch). Response: `IdleFundsResponse`
    IdleFunds {},
    /// The contract's current state. Response: `StateResponse`
    State {},
    /// The current batch on unbonding requests pending submission. Response: `PendingBatch`
    PendingBatch {},
    /// list of batches with reconciled == false
    Unreconciled {},
    /// Query an individual batch that has previously been submitted for unbonding but have not yet
    /// fully withdrawn. Response: `Batch`
    PreviousBatch(u64),
    /// Enumerate all previous batches that have previously been submitted for unbonding but have
    /// not yet fully withdrawn. Response: `Vec<Batch>`
    PreviousBatches {
        start_after: Option<u64>,
        limit: Option<u32>,
    },
    /// Enumerate all outstanding unbonding requests in a given batch. Response:
    /// `Vec<UnbondRequestsResponseByBatchItem>`
    UnbondRequestsByBatch {
        id: u64,
        start_after: Option<String>,
        limit: Option<u32>,
    },
    /// Enumerate all outstanding unbonding requests from given a user. Response:
    /// `Vec<UnbondRequestsByUserResponseItem>`
    UnbondRequestsByUser {
        user: String,
        start_after: Option<u64>,
        limit: Option<u32>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq, JsonSchema)]
pub struct ConfigResponse {
    /// Account who can call certain privileged functions
    pub owner: String,
    /// Pending ownership transfer, awaiting acceptance by the new owner
    pub new_owner: Option<String>,
    /// Address of the Steak token
    pub steak_token: String,
    /// How often the unbonding queue is to be executed, in seconds
    pub epoch_period: u64,
    /// The staking module's unbonding time, in seconds
    pub unbond_period: u64,
    /// denomination of coins to steak (uXXXX)
    pub denom: String,
    /// type of account to send the fees too
    pub fee_type: String,
    /// Fee Account to send fees too
    pub fee_account: String,
    /// Fee "1.00 = 100%"
    pub fee_rate: Decimal,
    /// Max Fee "1.00 = 100%"
    pub max_fee_rate: Decimal,
    /// Set of validators who will receive the delegations
    pub validators: Vec<String>,
    pub paused_validators: Vec<String>,
    pub dust_collector: Option<String>,
    pub token_factory: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq, JsonSchema)]
pub struct IdleFundsResponse {
    pub denom: String,
    /// The contract's native balance
    pub balance: Uint128,
    /// Rewards recorded and waiting for the next reinvest
    pub unlocked: Uint128,
    /// Owed to batches whose funds could already be in the balance: reconciled ones, and every
    /// unreconciled one except a batch whose chain-reported unbonding end is still ahead. While
    /// reserve initialization is pending this equals `balance`, making `idle` zero.
    pub owed_to_batches: Uint128,
    /// `balance - unlocked - owed_to_batches`, floored at zero
    pub idle: Uint128,
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq, JsonSchema)]
pub struct StateResponse {
    /// Total supply to the Steak token
    pub total_usteak: Uint128,
    /// Total amount of native staked
    pub total_native: Uint128,
    /// The exchange rate between usteak and native, in terms of native per usteak
    pub exchange_rate: Decimal,
    /// Staking rewards currently held by the contract that are ready to be reinvested
    pub unlocked_coins: Vec<Coin>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq, JsonSchema)]
pub struct PendingBatch {
    /// ID of this batch
    pub id: u64,
    /// Total amount of `usteak` to be burned in this batch
    pub usteak_to_burn: Uint128,
    /// Estimated time when this batch will be submitted for unbonding
    pub est_unbond_start_time: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq, JsonSchema)]
pub struct Batch {
    /// ID of this batch
    pub id: u64,
    /// Whether this batch has already been reconciled
    pub reconciled: bool,
    /// Total amount of shares remaining this batch. Each `usteak` burned = 1 share
    pub total_shares: Uint128,
    /// Amount of `denom` in this batch that have not been claimed
    pub amount_unclaimed: Uint128,
    /// Estimated time when this batch will finish unbonding
    pub est_unbond_end_time: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq, JsonSchema)]
pub struct UnbondRequest {
    /// ID of the batch
    pub id: u64,
    /// The user's address
    pub user: Addr,
    /// The user's share in the batch
    pub shares: Uint128,
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq, JsonSchema)]
pub struct UnbondRequestsByBatchResponseItem {
    /// The user's address
    pub user: String,
    /// The user's share in the batch
    pub shares: Uint128,
}

impl From<UnbondRequest> for UnbondRequestsByBatchResponseItem {
    fn from(s: UnbondRequest) -> Self {
        Self {
            user: s.user.into(),
            shares: s.shares,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq, JsonSchema)]
pub struct UnbondRequestsByUserResponseItem {
    /// ID of the batch
    pub id: u64,
    /// The user's share in the batch
    pub shares: Uint128,
}

impl From<UnbondRequest> for UnbondRequestsByUserResponseItem {
    fn from(s: UnbondRequest) -> Self {
        Self {
            id: s.id,
            shares: s.shares,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq, JsonSchema)]
pub struct MigrateMsg {
    /// Optional replacement for the contract's internal owner. A Wasm admin can already replace
    /// the entire contract implementation during migration; exposing the owner rotation here lets
    /// governance recover a hub whose original owner key is unavailable without rewriting state.
    #[serde(default)]
    pub new_owner: Option<String>,
    /// Optional exact replacement for both the validator whitelist and active validator set.
    /// Existing delegations are not moved by migration; call `RedelegateInactive` afterwards to
    /// drain stake from validators that are no longer active.
    #[serde(default)]
    pub validators: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Copy, JsonSchema)]
pub enum FeeType {
    Wallet,
    FeeSplit,
}

impl FromStr for FeeType {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "Wallet" => Ok(FeeType::Wallet),
            "FeeSplit" => Ok(FeeType::FeeSplit),
            _ => Err(()),
        }
    }
}

impl Display for FeeType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let str = match &self {
            FeeType::Wallet => String::from("Wallet"),
            FeeType::FeeSplit => String::from("FeeSplit"),
        };
        write!(f, "{}", str)
    }
}
