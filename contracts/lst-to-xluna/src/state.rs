use cosmwasm_schema::cw_serde;
use cosmwasm_std::{Addr, Uint128};
use cw_storage_plus::{Item, Map};

use crate::msg::PledgePin;

/// Shortest abandonment period a market may set: 180 days, in seconds.
pub const MIN_ABANDON_AFTER: u64 = 15_552_000;
/// Time required between two mint refusals before a holder may recover LUNA: 7 days, in seconds.
pub const MINT_REFUSAL_RECOVERY_DELAY: u64 = 604_800;

pub const CONFIG: Item<Config> = Item::new("config");
pub const OWNERSHIP: Item<Ownership> = Item::new("ownership");
/// Adapter code ID to version.
pub const APPROVED_ADAPTERS: Map<u64, String> = Map::new("approved_adapters");

#[cw_serde]
pub struct Config {
    pub treasury: Addr,
    pub governance: Addr,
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
