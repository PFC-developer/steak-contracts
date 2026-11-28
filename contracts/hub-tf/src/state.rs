use cosmwasm_std::{Addr, Coin, Decimal, StdError, StdResult, Storage, Uint128};
use cw_item_set::Set;
use cw_storage_plus::{Index, IndexList, IndexedMap, Item, Map, MultiIndex};
use pfc_steak::{
    hub::{Batch, FeeType, PendingBatch, UnbondRequest},
    hub_tf::TokenFactoryType,
};

pub(crate) const BATCH_KEY_V101: &str = "previous_batches_101";
pub(crate) const BATCH_KEY_OWNER_V101: &str = "previous_batches_owner_101";
pub(crate) const UNBOND_KEY_V101: &str = "unbond_101";
pub(crate) const UNBOND_KEY_USER_V101: &str = "unbond_owner_101";
/// First block height at which an unreconciled batch was observed past its estimated maturity.
/// Reconciliation is allowed only in a later block, after the staking module had an EndBlock in
/// which to pay the matured unbonding.
pub(crate) const RECONCILE_OBSERVED_HEIGHTS: Map<u64, u64> =
    Map::new("reconcile_observed_heights_001");

/// Native the contract owes to reconciled batches that are not yet fully withdrawn: the sum of
/// their `amount_unclaimed`. Kept as a running total (added on reconcile, subtracted on withdraw)
/// so `Reconcile` does not have to scan every reconciled batch, which grows without bound when
/// unbond requests are never claimed. Initialised by `migrate`.
pub(crate) const NATIVE_RESERVED: Item<Uint128> = Item::new("native_reserved_001");

/// Derivative tokens the hub minted to itself at zero supply or while sweeping idle native. They
/// are held by the hub and never redeemed; burning stray tokens must leave them alone. Those from
/// a sweep are burned over time (`SWEPT_SHARE_RELEASE`); the zero-supply ones stay.
pub(crate) const DEAD_SHARES: Item<Uint128> = Item::new("dead_shares_001");

/// Dead shares a `ReinvestIdle` sweep locked that are still to be released to holders. They are
/// burned in a straight line from `start` to `end` (see `release_swept_shares`), so the swept
/// value reaches holders gradually instead of in one jump that a bond just before the sweep could
/// capture. Included in `DEAD_SHARES` until burned.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct SweptShareRelease {
    /// Shares that have not yet been burned.
    pub locked: Uint128,
    /// Shares already burned from this schedule. Keeping this cumulative baseline makes release
    /// independent of how often transactions touch the schedule.
    #[serde(default)]
    pub released: Uint128,
    pub start: u64,
    pub end: u64,
}
pub(crate) const SWEPT_SHARE_RELEASE: Item<SweptShareRelease> =
    Item::new("swept_share_release_001");
/// Seconds over which a sweep's shares are released (`ExecuteMsg::SetIdleReleasePeriod`). Unset
/// means `DEFAULT_IDLE_RELEASE_PERIOD`; 0 credits a sweep to holders at once.
pub(crate) const IDLE_RELEASE_PERIOD: Item<u64> = Item::new("idle_release_period_001");
pub(crate) const DEFAULT_IDLE_RELEASE_PERIOD: u64 = 30 * 24 * 60 * 60;

/// Batches whose `est_unbond_end_time` came from the chain (the staking module's reported
/// unbonding completion, see `register_undelegation`) rather than `submit time + unbond_period`.
/// Only for those is "not yet past its end" proof that the funds have not arrived.
pub(crate) const CHAIN_REPORTED_END: Map<u64, bool> = Map::new("chain_reported_end_001");

/// Progress of the one-time, paginated initialisation of `NATIVE_RESERVED` (see
/// `advance_reserve_initialization`). Removed once the reserve exists.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReserveInit {
    /// Batches reconciled, or matured before this time, form the pool that shares any shortfall.
    pub pool_time: u64,
    /// `false` while summing what the pool is owed, `true` while applying the write-down.
    pub applying: bool,
    /// Last batch id processed in the current pass.
    pub cursor: Option<u64>,
    /// What the pool is owed, before any write-down.
    pub owed: Uint128,
    /// What the pool is short of, shared pro rata.
    pub shortfall: Uint128,
    /// How much of `shortfall` has been written down so far.
    pub applied: Uint128,
    /// What the pool batches processed so far in the applying pass are owed (for pro-rata
    /// rounding).
    #[serde(default)]
    pub cumulative: Uint128,
    /// Batches that matured after `pool_time` but before the sum finished; they join the pool.
    #[serde(default)]
    pub joined: Vec<u64>,
    /// Recorded rewards (`unlocked_coins`) kept out of what the pool could draw on; reported so
    /// operators can audit it, since an overstated figure deepens the pool's shortfall.
    #[serde(default)]
    pub unlocked: Uint128,
    /// Recorded rewards that were not backed by the balance after the pool had absorbed all it
    /// could. Written off when the accounting snapshot is taken so the loss cannot carry forward.
    #[serde(default)]
    pub unlocked_written_off: Uint128,
}

pub(crate) const RESERVE_INIT: Item<ReserveInit> = Item::new("reserve_init_001");

/// Validators who currently have delegations. This can be different due to being
/// paused/re-delegations
pub(crate) const VALIDATORS: Set<&str> = Set::new("validators_001", "validator_counter_001");
/// Validators where we send delegations to.
pub(crate) const VALIDATORS_ACTIVE: Set<&str> =
    Set::new("validators_active_001", "validator_active_counter_001");

// pub(crate) const BATCH_KEY_RECONCILED_V101: &str = "previous_batches__reconciled_101";

/// The batch `SubmitBatch` is undelegating, and the latest unbonding completion time the staking
/// module reported for it so far (see `register_undelegation`).
pub(crate) const SUBMITTED_BATCH: Item<(u64, Option<u64>)> = Item::new("submitted_batch_001");

pub(crate) struct State<'a> {
    /// Account who can call certain privileged functions
    pub owner: Item<'a, Addr>,
    /// Pending ownership transfer, awaiting acceptance by the new owner
    pub new_owner: Item<'a, Addr>,
    pub fee_account_type: Item<'a, FeeType>,
    /// Account to send fees to
    pub fee_account: Item<'a, Addr>,
    /// Current fee rate
    pub fee_rate: Item<'a, Decimal>,
    /// Maximum fee rate
    pub max_fee_rate: Item<'a, Decimal>,
    /// denom to accept
    pub denom: Item<'a, String>,
    /// denom to mint.
    pub steak_denom: Item<'a, String>,
    /// coins minted
    pub steak_minted: Item<'a, Uint128>,
    /// How often the unbonding queue is to be executed
    pub epoch_period: Item<'a, u64>,
    /// The staking module's unbonding time, in seconds
    pub unbond_period: Item<'a, u64>,
    // Validators who will receive the delegations
    //  pub validators: Item<'a, Vec<String>>,
    /// Coins that can be reinvested
    pub unlocked_coins: Item<'a, Vec<Coin>>,
    /// The current batch of un-bonding requests queued to be executed
    pub pending_batch: Item<'a, PendingBatch>,

    /// Previous batches that have started unbonding but not yet finished
    // pub previous_batches: IndexedMap<'a, u64, Batch, PreviousBatchesIndexes<'a>>,
    /// Users' shares in un-bonding batches
    //pub unbond_requests: IndexedMap<'a, (u64, &'a Addr), UnbondRequest,
    // UnbondRequestsIndexes<'a>>,  pub validators_active: Item<'a, Vec<String>>,
    /// coins in 'denom' held before reinvest was called.
    pub prev_denom: Item<'a, Uint128>,

    /// Kuji version of Token-factory
    /// @deprecated
    pub kuji_token_factory: Item<'a, bool>,
    /// Dust Collector contract
    pub dust_collector: Item<'a, Option<Addr>>,
    /// INJ version of Token-factory
    pub token_factory_type: Item<'a, TokenFactoryType>,
}

impl Default for State<'static> {
    fn default() -> Self {
        Self {
            owner: Item::new("owner"),
            new_owner: Item::new("new_owner"),
            fee_account: Item::new("fee_account"),
            fee_rate: Item::new("fee_rate"),
            max_fee_rate: Item::new("max_fee_rate"),
            denom: Item::new("denom"),
            steak_denom: Item::new("steak_denom"),
            steak_minted: Item::new("steak_minted"),
            //steak_token: Item::new("steak_token"),
            epoch_period: Item::new("epoch_period"),
            unbond_period: Item::new("unbond_period"),
            //  validators: Item::new("validators"),
            unlocked_coins: Item::new("unlocked_coins"),
            pending_batch: Item::new("pending_batch"),
            //    previous_batches: IndexedMap::new(BATCH_KEY_V101, pb_indexes),
            //    unbond_requests: IndexedMap::new("unbond_requests", ubr_indexes),
            //   validators_active: Item::new("validators_active"),
            prev_denom: Item::new("prev_denom"),
            fee_account_type: Item::new("fee_account_type"),
            kuji_token_factory: Item::new("kuji_token_factory"),
            dust_collector: Item::new("dust_collector"),
            token_factory_type: Item::new("token_factory_type"),
        }
    }
}

impl State<'_> {
    pub fn assert_owner(&self, storage: &dyn Storage, sender: &Addr) -> StdResult<()> {
        let owner = self.owner.load(storage)?;
        if *sender == owner {
            Ok(())
        } else {
            Err(StdError::generic_err("unauthorized: sender is not owner"))
        }
    }
}

pub fn previous_batches_reconciled_idx(_pk: &[u8], d: &Batch) -> String {
    if d.reconciled {
        String::from("true")
    } else {
        String::from("false")
    }
}

pub fn previous_batches<'a>() -> IndexedMap<'a, u64, Batch, PreviousBatchesIndexes<'a>> {
    IndexedMap::new(BATCH_KEY_V101, PreviousBatchesIndexes {
        reconciled: MultiIndex::new(
            previous_batches_reconciled_idx,
            BATCH_KEY_V101,
            BATCH_KEY_OWNER_V101,
        ),
    })
}

pub fn unbond_requests_user_idx(_pk: &[u8], d: &UnbondRequest) -> String {
    d.user.to_string()
}

pub fn unbond_requests<'a>()
-> IndexedMap<'a, (u64, &'a str), UnbondRequest, UnbondRequestsIndexes<'a>> {
    IndexedMap::new(UNBOND_KEY_V101, UnbondRequestsIndexes {
        user: MultiIndex::new(unbond_requests_user_idx, UNBOND_KEY_V101, UNBOND_KEY_USER_V101),
    })
}

pub struct PreviousBatchesIndexes<'a> {
    // pk goes to second tuple element
    pub reconciled: MultiIndex<'a, String, Batch, u64>,
}

impl IndexList<Batch> for PreviousBatchesIndexes<'_> {
    fn get_indexes(&'_ self) -> Box<dyn Iterator<Item = &'_ dyn Index<Batch>> + '_> {
        let v: Vec<&dyn Index<Batch>> = vec![&self.reconciled];
        Box::new(v.into_iter())
    }
}

pub struct UnbondRequestsIndexes<'a> {
    // pk goes to second tuple element
    pub user: MultiIndex<'a, String, UnbondRequest, (u64, Addr)>,
}

impl IndexList<UnbondRequest> for UnbondRequestsIndexes<'_> {
    fn get_indexes(&'_ self) -> Box<dyn Iterator<Item = &'_ dyn Index<UnbondRequest>> + '_> {
        let v: Vec<&dyn Index<UnbondRequest>> = vec![&self.user];
        Box::new(v.into_iter())
    }
}
