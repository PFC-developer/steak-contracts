use cosmwasm_schema::cw_serde;
use cosmwasm_std::{Addr, Uint128};
use cw_storage_plus::{Item, Map};
use pfc_lst_adapter::AssetRef;

use crate::msg::{MarketParams, PledgePin};

/// Shortest abandonment period a market may set: 180 days, in seconds.
pub const MIN_ABANDON_AFTER: u64 = 15_552_000;
/// Time required between two mint refusals before a holder may recover LUNA: 7 days, in seconds.
pub const MINT_REFUSAL_RECOVERY_DELAY: u64 = 604_800;

pub const CONFIG: Item<Config> = Item::new("config");
pub const OWNERSHIP: Item<Ownership> = Item::new("ownership");
/// Adapter code ID to version.
pub const APPROVED_ADAPTERS: Map<u64, String> = Map::new("approved_adapters");
/// Keyed by `markets::asset_key`.
pub const MARKETS: Map<&str, Market> = Map::new("markets");
/// The conversion this transaction is running. Never survives a transaction.
pub const ACTIVE_OP: Item<ActiveOp> = Item::new("active_op");
/// ID of the last conversion started.
pub const OP_SEQ: Item<u64> = Item::new("op_seq");
/// Fees kept from each market, by market key.
pub const FEE_INVENTORY: Map<&str, FeeInventory> = Map::new("fee_inventory");
/// Advances whenever the converter proves the Pledge pool open, which voids older observations of
/// a closed pool.
pub const POOL_GENERATION: Item<u64> = Item::new("pool_generation");

#[cw_serde]
pub struct Config {
    pub governance: Addr,
    /// May pause intake, and nothing else.
    pub pauser: Option<Addr>,
    pub astroport_factory: Addr,
    pub pledge: PledgePin,
    pub min_pool_backing: Uint128,
    pub min_abandon_after: u64,
    pub mint_refusal_recovery_delay: u64,
    /// In blocks.
    pub ownership_accept_window: u64,
    pub intake_paused: bool,
}

#[cw_serde]
pub struct Ownership {
    pub owner: Addr,
    /// The nominee and the last block at which it can accept.
    pub pending: Option<(Addr, u64)>,
}

#[cw_serde]
pub struct Market {
    pub asset: AssetRef,
    pub adapter: Addr,
    /// The adapter's code when it was registered.
    pub adapter_code_id: u64,
    /// The issuer's hub.
    pub issuer: Addr,
    /// The Astroport pair of the asset and uluna.
    pub pair: Addr,
    pub lp: AssetRef,
    pub decimals: u8,
    pub qualified: Qualifications,
    pub params: MarketParams,
    /// Advances with every change to the terms a holder signs.
    pub terms_version: u64,
    pub paused: bool,
    /// Set and cleared only by sudo. Overrides everything the owner does.
    pub module_fault: bool,
}

/// What a market is qualified to do.
#[cw_serde]
pub struct Qualifications {
    /// Sales.
    pub pricing: bool,
    pub holder_redemption: bool,
    pub protocol_redemption: bool,
}

#[cw_serde]
pub struct ActiveOp {
    pub id: u64,
    pub holder: Addr,
    pub asset_key: String,
    /// LST kept as the fee.
    pub h: Uint128,
    /// LST sold.
    pub r: Uint128,
    /// Least uluna the sale may return.
    pub min_out: Uint128,
    pub min_xluna: Uint128,
    /// uluna held before the swap.
    pub luna_before: Uint128,
    /// uxluna held before the deposit.
    pub xluna_before: Uint128,
    /// uluna kept as the fee. Zero until the swap returns.
    pub m: Uint128,
    /// uluna deposited. Zero until the swap returns.
    pub p: Uint128,
    /// Pledge's idempotency key for the deposit.
    pub operation_id: String,
}

#[cw_serde]
#[derive(Default)]
pub struct FeeInventory {
    /// Units of the market's LST.
    pub lst: Uint128,
    /// uluna.
    pub luna: Uint128,
}
