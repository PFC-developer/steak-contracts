use cosmwasm_schema::cw_serde;
use cosmwasm_std::Uint128;

#[cw_serde]
pub struct InstantiateMsg {
    /// Required; the instantiator is never used as a default.
    pub owner: String,
    /// Blocks a nominated owner has to accept.
    pub ownership_accept_window: u64,
    pub treasury: String,
    pub governance: String,
    pub astroport_factory: String,
    pub pledge: PledgePin,
    /// Pool backing below which the converter does not price conversions.
    pub min_pool_backing: Uint128,
    /// Adapter code the owner may select from. Only sudo can extend the list later.
    pub approved_adapters: Vec<ApprovedAdapter>,
}

/// The Pledge pool this converter deposits into.
#[cw_serde]
pub struct PledgePin {
    pub bond_denom: String,
    pub receipt_denom: String,
    pub delegator_address: String,
}

#[cw_serde]
pub struct ApprovedAdapter {
    pub code_id: u64,
    pub version: String,
}
