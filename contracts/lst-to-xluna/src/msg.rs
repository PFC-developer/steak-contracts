use cosmwasm_schema::cw_serde;
use cosmwasm_std::{Coin, Decimal, Uint128};
use cw20::Cw20ReceiveMsg;
use pfc_lst_adapter::{AssetRef, RateUpdateResponse};

use crate::state::{Config, FeeInventory, Market, Ownership};

#[cw_serde]
pub struct InstantiateMsg {
    /// Required; the instantiator is never used as a default.
    pub owner: String,
    /// Blocks a nominated owner has to accept.
    pub ownership_accept_window: u64,
    pub governance: String,
    /// May pause intake, and nothing else. The owner can change it with `SetPauser`.
    pub pauser: Option<String>,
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
    /// Convert a CW20 LST. The token calls this for a `Send` carrying `Cw20HookMsg`.
    Receive(Cw20ReceiveMsg),
    /// Convert a bank LST, attached as the only coin.
    Convert(ConvertParams),
}

#[cw_serde]
pub enum Cw20HookMsg {
    Convert(ConvertParams),
}

/// The terms a holder signs, taken from a quote.
#[cw_serde]
pub struct ConvertParams {
    pub route: RouteMode,
    /// Least uxluna to receive.
    pub min_xluna: Uint128,
    /// Least uluna principal on the redemption route. Unused until a market can redeem.
    pub min_luna: Option<Uint128>,
    /// The quote's `quoted_luna`. The sale may return less only by the market's tolerance.
    pub quoted_luna: Uint128,
    /// The conversion must run below this height.
    pub deadline_height: u64,
    /// The quote's `terms_version`.
    pub expected_terms_version: u64,
}

/// Actions open to the owner through `ExecuteMsg::Owner` and to governance through
/// `SudoMsg::Owner`.
#[cw_serde]
pub enum OwnerMsg {
    /// Stop intake for one market, or for all of them when `asset` is absent. Also open to the
    /// pauser.
    Pause {
        asset: Option<String>,
    },
    /// Undo the matching `Pause`. A market cannot resume while its module fault is set.
    Resume {
        asset: Option<String>,
    },
    /// Add a market, which starts paused.
    RegisterMarket {
        asset: AssetRef,
        adapter: String,
        /// The Astroport pair of the asset and uluna.
        pair: String,
        decimals: u8,
        /// Whether pricing is qualified, which enables sales.
        pricing: bool,
        params: MarketParams,
    },
    /// Replace a market's parameters and advance its terms version.
    SetLimits {
        asset: String,
        params: MarketParams,
    },
    /// Set whether pricing is qualified, which enables sales, and advance the terms version.
    /// Leaves the market's pause as it is.
    SetPricing {
        asset: String,
        enabled: bool,
    },
    /// Replace the pauser, or remove it when absent.
    SetPauser {
        pauser: Option<String>,
    },
}

#[cw_serde]
pub struct MarketParams {
    /// How far below the signed quote a sale may fill.
    pub swap_tolerance_bps: u16,
    pub min_luna_margin_bps: u16,
    /// Oldest acceptable issuer rate, in seconds. Unused for issuers priced from live state.
    pub max_rate_age: Option<u64>,
    /// uluna.
    pub keeper_tip: Uint128,
    /// Seconds.
    pub abandon_after: u64,
    /// Least principal, in uluna, a conversion may deposit.
    pub min_claim_luna: Uint128,
    /// Highest expected uluna per uxluna, which sizes `min_claim_luna`.
    pub r_max: Decimal,
    /// Most validator positions that can add rounding loss, which sizes `min_claim_luna`.
    pub n_val: u32,
    pub force_cap: Uint128,
    /// Blocks.
    pub force_window: u64,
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

#[cw_serde]
pub enum QueryMsg {
    /// Response: `ConfigResponse`
    Config {},
    /// `asset` is a market key: `cw20:<address>` or `native:<denom>`. Response: `MarketResponse`
    Market {
        asset: String,
    },
    /// Price converting `amount` now. Reserves nothing. Response: `QuoteResponse`
    Quote {
        asset: String,
        amount: Uint128,
        route: RouteMode,
    },
    /// Fees held, and bank balances nothing accounts for. Response: `BalancesResponse`
    Balances {},
}

#[cw_serde]
pub struct MigrateMsg {}

/// The routes a holder allows.
#[cw_serde]
pub enum RouteMode {
    /// Sell, or redeem if the sale does not qualify and redemption is enabled.
    Auto,
    SwapOnly,
    RedeemOnly,
}

#[cw_serde]
pub enum RouteKind {
    Swap,
    Redeem,
}

#[cw_serde]
pub struct RouteAvailability {
    pub available: bool,
    pub reason: Option<String>,
}

/// Amounts are absent when they are unknown or when the sale is unavailable.
#[cw_serde]
pub struct QuoteResponse {
    /// The version to sign.
    pub terms_version: u64,
    pub abandon_after: u64,
    pub swap_tolerance_bps: u16,
    pub min_claim_luna: Uint128,
    pub keeper_tip: Uint128,
    pub height: u64,
    /// The issuer's redemption value of `r`.
    pub issuer_value: Option<Uint128>,
    pub rate_age: Option<RateUpdateResponse>,
    /// LST kept as the fee.
    pub h: Uint128,
    /// LST routed.
    pub r: Uint128,
    pub expected_route: Option<RouteKind>,
    /// Simulated sale output before the LUNA fee: the value to sign.
    pub quoted_luna: Option<Uint128>,
    /// LUNA kept as the fee.
    pub m: Option<Uint128>,
    /// LUNA deposited for the holder.
    pub p: Option<Uint128>,
    /// Least output the sale may return if the holder signs `quoted_luna`.
    pub min_sale_output: Option<Uint128>,
    /// xLUNA the holder would receive.
    pub previewed_x: Option<Uint128>,
    /// Lowest `min_xluna` worth signing.
    pub suggested_min_xluna: Option<Uint128>,
    pub pool: Option<PoolView>,
    pub sale: RouteAvailability,
    pub redemption: RouteAvailability,
}

#[cw_serde]
pub struct PoolView {
    /// uluna. Absent when uncapped.
    pub pool_cap: Option<Uint128>,
    /// uluna.
    pub rewards_held: Uint128,
    pub epoch: u64,
    /// uxluna this epoch.
    pub allowance: Uint128,
    /// uxluna still mintable this epoch.
    pub remaining: Uint128,
}

#[cw_serde]
pub struct ConfigResponse {
    pub config: Config,
    pub ownership: Ownership,
    pub approved_adapters: Vec<ApprovedAdapter>,
}

#[cw_serde]
pub struct MarketResponse {
    pub market: Market,
    /// The version a holder signs.
    pub terms_version: u64,
}

/// Bank balances only: CW20 LSTs appear in `per_market` but not in `holdings`.
#[cw_serde]
pub struct BalancesResponse {
    pub per_market: Vec<(String, FeeInventory)>,
    /// uluna, uxluna and each bank LST.
    pub holdings: Vec<Coin>,
    /// Holdings beyond the recorded fees, such as direct transfers.
    pub unassigned: Vec<Coin>,
    /// Whether any holding is below the recorded fees.
    pub deficit: bool,
}
