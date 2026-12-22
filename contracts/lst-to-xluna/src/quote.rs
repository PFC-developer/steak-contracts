use cosmwasm_std::{Deps, Env, QuerierWrapper, Uint128};
use pfc_lst_adapter::{AdapterQueryMsg, RateUpdateResponse, RedemptionValueResponse};
use thiserror::Error;

use crate::{
    astroport::{Asset, AssetInfo, PairQueryMsg, SimulationResponse},
    error::ContractError,
    markets::{assert_open, load_market},
    math::{
        fee_legs_input, fee_legs_proceeds, min_sale_output, quote_bound, redemption_floor,
        suggested_min_xluna, value_bound_ok,
    },
    msg::{PledgePin, PoolView, QuoteResponse, RouteAvailability, RouteKind, RouteMode},
    pledge::{
        CODE_MINT_LIMIT, DepositStatus, PoolSnapshot, PreviewOutcome, query_preview, query_snapshot,
    },
    state::{CONFIG, Config, Market},
};

/// A sale that would qualify now.
#[derive(Clone, Debug, PartialEq)]
pub struct SaleTerms {
    /// LST kept as the fee.
    pub h: Uint128,
    /// LST sold.
    pub r: Uint128,
    /// Redemption value of `r`.
    pub v_r: Uint128,
    /// Simulated sale output.
    pub d_sim: Uint128,
    /// LUNA kept as the fee.
    pub m: Uint128,
    /// LUNA deposited for the holder.
    pub p: Uint128,
    /// Redemption floor on the output.
    pub f: Uint128,
    /// Previewed xLUNA.
    pub x: Uint128,
    pub b_hat: Uint128,
    pub s_hat: Uint128,
    pub suggested_min: Uint128,
}

/// Why a sale does not qualify.
#[derive(Error, Clone, Debug, PartialEq)]
pub enum SaleUnavailable {
    #[error("the amount is too small to carry a fee")]
    ZeroFeeLeg,
    #[error("the Pledge pool data is unavailable or inconsistent")]
    PoolUnavailable,
    #[error("the Pledge pool is closed to deposits")]
    PoolClosed,
    #[error("the Pledge pool is below its minimum backing")]
    PoolBelowSeed,
    #[error("the issuer valuation is unavailable, stale or zero")]
    IssuerInvalid,
    #[error("the pair cannot simulate this sale")]
    NoSimulation,
    #[error("the sale returns less than the redemption floor")]
    BelowFloor,
    #[error("the principal is below the market minimum")]
    BelowMinClaim,
    #[error("Pledge would refuse the deposit with code {code}")]
    PreviewRefused {
        code: u32,
    },
    #[error("the deposit exceeds Pledge's remaining epoch allowance")]
    OverRemaining,
    #[error("the xLUNA minted would be worth too little")]
    ValueBound,
    #[error("an amount is out of range")]
    OutOfRange,
}

/// What an evaluation learned, whether or not the sale qualifies.
struct Observed {
    pool: Result<PoolSnapshot, SaleUnavailable>,
    issuer: Result<(Uint128, RateUpdateResponse), SaleUnavailable>,
}

/// Price a sale of `a` units against the state of this call.
pub fn evaluate_sale(
    deps: Deps,
    env: &Env,
    config: &Config,
    market: &Market,
    a: Uint128,
) -> Result<SaleTerms, SaleUnavailable> {
    let (h, r) = fee_legs_input(a).map_err(out_of_range)?;
    let observed = observe(deps, env, config, market, r);
    evaluate(deps, env, config, market, (h, r), &observed)
}

fn observe(deps: Deps, env: &Env, config: &Config, market: &Market, r: Uint128) -> Observed {
    Observed {
        pool: query_snapshot(&deps.querier, &config.pledge, env)
            .map_err(|_| SaleUnavailable::PoolUnavailable),
        issuer: query_issuer(&deps.querier, env, market, r),
    }
}

fn evaluate(
    deps: Deps,
    env: &Env,
    config: &Config,
    market: &Market,
    (h, r): (Uint128, Uint128),
    observed: &Observed,
) -> Result<SaleTerms, SaleUnavailable> {
    if h.is_zero() {
        return Err(SaleUnavailable::ZeroFeeLeg);
    }

    let pool = observed.pool.as_ref().map_err(Clone::clone)?;
    if pool.status() != DepositStatus::Open {
        return Err(SaleUnavailable::PoolClosed);
    }
    if pool.b_safe.is_zero() || pool.supply.is_zero() || pool.b_safe < config.min_pool_backing {
        return Err(SaleUnavailable::PoolBelowSeed);
    }

    let (v_r, _) = observed.issuer.as_ref().map_err(Clone::clone)?;
    let f = redemption_floor(*v_r).map_err(out_of_range)?;

    let d_sim = simulate(&deps.querier, market, r)?;
    if d_sim < f {
        return Err(SaleUnavailable::BelowFloor);
    }
    let (m, p) = fee_legs_proceeds(d_sim).map_err(out_of_range)?;
    if m.is_zero() {
        return Err(SaleUnavailable::ZeroFeeLeg);
    }
    if p < market.params.min_claim_luna {
        return Err(SaleUnavailable::BelowMinClaim);
    }

    let (x, b_hat, s_hat) = preview_deposit(&deps.querier, &config.pledge, env, p)?;
    Ok(SaleTerms {
        h,
        r,
        v_r: *v_r,
        d_sim,
        m,
        p,
        f,
        x,
        b_hat,
        s_hat,
        suggested_min: suggested_min_xluna(p, b_hat, s_hat).map_err(out_of_range)?,
    })
}

/// Preview depositing `p`: the shares minted and the totals after. Fails unless the mint would
/// succeed and be worth enough.
pub fn preview_deposit(
    querier: &QuerierWrapper,
    pin: &PledgePin,
    env: &Env,
    p: Uint128,
) -> Result<(Uint128, Uint128, Uint128), SaleUnavailable> {
    let (_, outcome) = query_preview(querier, pin, env, &env.contract.address, p)
        .map_err(|_| SaleUnavailable::PoolUnavailable)?;
    match outcome {
        PreviewOutcome::Success {
            x,
            b_hat,
            s_hat,
            ..
        } => {
            if !value_bound_ok(x, b_hat, s_hat, p).map_err(out_of_range)? {
                return Err(SaleUnavailable::ValueBound);
            }
            Ok((x, b_hat, s_hat))
        },
        PreviewOutcome::Refused {
            code: CODE_MINT_LIMIT,
            ..
        } => Err(SaleUnavailable::OverRemaining),
        PreviewOutcome::Refused {
            code,
            ..
        } => Err(SaleUnavailable::PreviewRefused {
            code,
        }),
    }
}

/// The issuer's redemption value of `r`, from the registered adapter code and a fresh rate.
fn query_issuer(
    querier: &QuerierWrapper,
    env: &Env,
    market: &Market,
    r: Uint128,
) -> Result<(Uint128, RateUpdateResponse), SaleUnavailable> {
    let invalid = |_| SaleUnavailable::IssuerInvalid;

    // An adapter migrated since registration may run code nobody approved.
    let code_id = querier.query_wasm_contract_info(&market.adapter).map_err(invalid)?.code_id;
    let rate: RateUpdateResponse = querier
        .query_wasm_smart(&market.adapter, &AdapterQueryMsg::RateUpdate {})
        .map_err(invalid)?;
    if code_id != market.adapter_code_id || !is_fresh(&rate, env, market.params.max_rate_age) {
        return Err(SaleUnavailable::IssuerInvalid);
    }

    let value: RedemptionValueResponse = querier
        .query_wasm_smart(&market.adapter, &AdapterQueryMsg::RedemptionValue {
            amount: r,
        })
        .map_err(invalid)?;
    if value.luna.is_zero() {
        return Err(SaleUnavailable::IssuerInvalid);
    }
    Ok((value.luna, rate))
}

/// A live rate has no age. Any other needs a time, a limit, and an age no greater than it.
fn is_fresh(rate: &RateUpdateResponse, env: &Env, max_rate_age: Option<u64>) -> bool {
    if rate.live {
        return true;
    }
    match (rate.time, max_rate_age) {
        (Some(time), Some(max)) => {
            env.block.time.seconds().checked_sub(time).is_some_and(|age| age <= max)
        },
        _ => false,
    }
}

fn simulate(
    querier: &QuerierWrapper,
    market: &Market,
    r: Uint128,
) -> Result<Uint128, SaleUnavailable> {
    let msg = PairQueryMsg::Simulation {
        offer_asset: Asset {
            info: AssetInfo::from(&market.asset),
            amount: r,
        },
    };
    match querier.query_wasm_smart::<SimulationResponse>(&market.pair, &msg) {
        Ok(res) if !res.return_amount.is_zero() => Ok(res.return_amount),
        _ => Err(SaleUnavailable::NoSimulation),
    }
}

fn out_of_range(_: ContractError) -> SaleUnavailable {
    SaleUnavailable::OutOfRange
}

/// Quote a conversion of `amount`. Values that could not be read are absent, never zero, and an
/// unavailable sale has no terms to sign.
pub fn quote(
    deps: Deps,
    env: Env,
    asset: String,
    amount: Uint128,
    route: RouteMode,
) -> Result<QuoteResponse, ContractError> {
    let config = CONFIG.load(deps.storage)?;
    let market = load_market(deps.storage, &asset)?;
    let (h, r) = fee_legs_input(amount)?;
    let observed = observe(deps, &env, &config, &market, r);

    let sale = match assert_open(&config, &market) {
        Ok(()) => evaluate(deps, &env, &config, &market, (h, r), &observed)
            .map_err(|reason| reason.to_string()),
        Err(closed) => Err(closed.to_string()),
    };
    let availability = RouteAvailability {
        available: sale.is_ok(),
        reason: sale.as_ref().err().cloned(),
    };
    let terms = sale.ok().filter(|_| route != RouteMode::RedeemOnly);
    let min_sale_output = match &terms {
        Some(t) => {
            Some(min_sale_output(t.f, quote_bound(t.d_sim, market.params.swap_tolerance_bps)?))
        },
        None => None,
    };
    let (issuer_value, rate_age) = observed.issuer.ok().unzip();

    Ok(QuoteResponse {
        terms_version: market.terms_version,
        abandon_after: market.params.abandon_after,
        swap_tolerance_bps: market.params.swap_tolerance_bps,
        min_claim_luna: market.params.min_claim_luna,
        keeper_tip: market.params.keeper_tip,
        height: env.block.height,
        issuer_value,
        rate_age,
        h,
        r,
        expected_route: terms.as_ref().map(|_| RouteKind::Swap),
        quoted_luna: terms.as_ref().map(|t| t.d_sim),
        m: terms.as_ref().map(|t| t.m),
        p: terms.as_ref().map(|t| t.p),
        min_sale_output,
        previewed_x: terms.as_ref().map(|t| t.x),
        suggested_min_xluna: terms.as_ref().map(|t| t.suggested_min),
        pool: observed.pool.ok().map(|pool| PoolView {
            pool_cap: pool.pool_cap,
            rewards_held: pool.rewards_held,
            epoch: pool.epoch.number,
            allowance: pool.epoch.allowance,
            remaining: pool.remaining(),
        }),
        sale: availability,
        redemption: RouteAvailability {
            available: false,
            reason: Some("holder redemption not qualified".to_string()),
        },
    })
}
