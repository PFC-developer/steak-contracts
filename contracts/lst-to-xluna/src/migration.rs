//! Config compatibility for the prerelease layouts that all used version 0.1.0.

use cosmwasm_std::{Addr, StdResult, Storage, Uint128};
use cw_storage_plus::Item;
use serde::{Deserialize, Serialize};

use crate::{
    msg::PledgePin,
    state::{CONFIG, Config},
};

/// PR #25's stored config. Accept only that layout, rather than ignoring unknown fields in
/// every config read. Treasury was never used to transfer funds and is intentionally retired.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyConfig {
    #[serde(rename = "treasury")]
    _treasury: Addr,
    governance: Addr,
    astroport_factory: Addr,
    pledge: PledgePin,
    min_pool_backing: Uint128,
    min_abandon_after: u64,
    mint_refusal_recovery_delay: u64,
    ownership_accept_window: u64,
    intake_paused: bool,
}

/// Read without mutating storage so an invalid config cannot advance the contract version.
/// An absent optional pauser also accepts the interim layout after treasury was removed.
pub fn load_config(storage: &dyn Storage) -> StdResult<Config> {
    if let Ok(config) = CONFIG.load(storage) {
        return Ok(config);
    }
    let old = Item::<LegacyConfig>::new("config").load(storage)?;
    Ok(Config {
        governance: old.governance,
        pauser: None,
        astroport_factory: old.astroport_factory,
        pledge: old.pledge,
        min_pool_backing: old.min_pool_backing,
        min_abandon_after: old.min_abandon_after,
        mint_refusal_recovery_delay: old.mint_refusal_recovery_delay,
        ownership_accept_window: old.ownership_accept_window,
        intake_paused: old.intake_paused,
    })
}
