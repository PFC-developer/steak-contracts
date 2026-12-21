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

#[cw_serde]
pub enum ExecuteMsg {
    /// Owner only. Nominate a new owner, replacing any pending nomination.
    TransferOwnership {
        new_owner: String,
    },
    /// Nominee only, within the acceptance window.
    AcceptOwnership {},
    /// Owner only.
    CancelOwnershipTransfer {},
    Owner(OwnerMsg),
}

/// Actions open to the owner through `ExecuteMsg::Owner` and to governance through
/// `SudoMsg::Owner`.
#[cw_serde]
pub enum OwnerMsg {
    /// Stop intake for one market, or for all of them when `asset` is absent.
    Pause {
        asset: Option<String>,
    },
    /// Undo the matching `Pause`.
    Resume {
        asset: Option<String>,
    },
}

/// Only the chain can send these, through a governance proposal.
#[cw_serde]
pub enum SudoMsg {
    /// Replace the owner immediately and clear any pending nomination.
    ForceOwner {
        owner: String,
    },
    ApproveAdapterCode {
        code_id: u64,
        version: String,
    },
    SetModuleFault {
        asset: String,
        faulty: bool,
    },
    Owner(OwnerMsg),
}
