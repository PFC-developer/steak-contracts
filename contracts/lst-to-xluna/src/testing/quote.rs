use cosmwasm_std::{Env, Uint128, from_json};
use pfc_lst_adapter::RateUpdateResponse;

use super::helpers::*;
use crate::{
    contract::{query, sudo},
    msg::{MarketParams, OwnerMsg, QueryMsg, QuoteResponse, RouteKind, RouteMode, SudoMsg},
    pledge::PreviewOutcome,
    quote::SaleUnavailable,
};

const AMOUNT: u128 = 80_000_000;

fn u(amount: u128) -> Uint128 {
    Uint128::new(amount)
}

fn quote_route(deps: &MockDeps, env: &Env, amount: u128, route: RouteMode) -> QuoteResponse {
    let msg = QueryMsg::Quote {
        asset: LST.to_string(),
        amount: u(amount),
        route,
    };
    from_json(query(deps.as_ref(), env.clone(), msg).unwrap()).unwrap()
}

fn quote(deps: &MockDeps, env: &Env, amount: u128) -> QuoteResponse {
    quote_route(deps, env, amount, RouteMode::Auto)
}

fn assert_no_terms(quote: &QuoteResponse) {
    assert_eq!(quote.expected_route, None);
    for amount in [
        quote.quoted_luna,
        quote.m,
        quote.p,
        quote.min_sale_output,
        quote.previewed_x,
        quote.suggested_min_xluna,
    ] {
        assert_eq!(amount, None);
    }
}

/// The quote has no signable terms, for exactly this reason.
fn assert_unavailable(quote: &QuoteResponse, reason: SaleUnavailable) {
    assert!(!quote.sale.available);
    assert_eq!(quote.sale.reason, Some(reason.to_string()));
    assert_no_terms(quote);
}

#[test]
fn quote_eighty_lst_example() {
    let (deps, env) = setup_open(cw20_lst());
    let q = quote(&deps, &env, AMOUNT);
    assert_eq!((q.h, q.r), (u(400_000), u(79_600_000)));
    assert_eq!(q.issuer_value, Some(u(99_500_000)));
    assert_eq!(q.quoted_luna, Some(u(99_500_000)));
    assert_eq!((q.m, q.p), (Some(u(497_500)), Some(u(99_002_500))));
    assert_eq!(q.min_sale_output, Some(u(99_002_500)));
    assert_eq!(q.expected_route, Some(RouteKind::Swap));
    assert_eq!(q.previewed_x, Some(u(90_002_272)));
    assert!(q.suggested_min_xluna.unwrap() <= q.previewed_x.unwrap());
    assert!(q.sale.available && q.sale.reason.is_none());
    assert_eq!((q.terms_version, q.height), (1, 1_000));
    let pool = q.pool.unwrap();
    assert_eq!(pool.allowance, pool.remaining);
}

#[test]
fn redemption_is_never_available() {
    let (deps, env) = setup_open(cw20_lst());
    let q = quote(&deps, &env, AMOUNT);
    assert!(!q.redemption.available);
    assert_eq!(q.redemption.reason.unwrap(), "holder redemption not qualified");
}

#[test]
fn quote_without_simulation_has_no_signable_sale() {
    let (mut deps, env) = setup_open(cw20_lst());
    for output in [None, Some(0)] {
        set_sale_output(&mut deps, &cw20_lst(), output);
        let q = quote(&deps, &env, AMOUNT);
        assert_unavailable(&q, SaleUnavailable::NoSimulation);
        assert_eq!(q.issuer_value, Some(u(99_500_000)));
    }
}

#[test]
fn quote_redeem_only_reports_no_route() {
    let (deps, env) = setup_open(cw20_lst());
    let q = quote_route(&deps, &env, AMOUNT, RouteMode::RedeemOnly);
    assert_no_terms(&q);
    assert!(q.sale.available);
}

#[test]
fn quote_reports_closed_and_unavailable_pools() {
    let (mut deps, env) = setup_open(cw20_lst());
    let mut pool = pool_of(1_100_000_000_000, 1_000_000_000_000);
    pool.paused = true;
    set_pool(&mut deps, pool);
    let q = quote(&deps, &env, AMOUNT);
    assert_unavailable(&q, SaleUnavailable::PoolClosed);
    assert!(q.pool.is_some());

    deps.querier.pledge = None;
    let q = quote(&deps, &env, AMOUNT);
    assert_unavailable(&q, SaleUnavailable::PoolUnavailable);
    assert!(q.pool.is_none());
}

#[test]
fn quote_reports_preview_refusal_code() {
    let (mut deps, env) = setup_open(cw20_lst());
    let refused = |code, requested| PreviewOutcome::Refused {
        code,
        requested,
    };
    set_preview(&mut deps, refused(9, None));
    let q = quote(&deps, &env, AMOUNT);
    assert_unavailable(&q, SaleUnavailable::PreviewRefused {
        code: 9,
    });
    assert!(q.sale.reason.unwrap().contains("code 9"));

    set_preview(&mut deps, refused(8, Some(u(250_000_000_001))));
    assert_unavailable(&quote(&deps, &env, AMOUNT), SaleUnavailable::OverRemaining);
}

#[test]
fn quote_rejects_a_mint_worth_too_little() {
    let (mut deps, env) = setup_open(cw20_lst());
    set_preview(&mut deps, PreviewOutcome::Success {
        x: u(89_000_000),
        b_hat: u(1_100_099_002_500),
        s_hat: u(1_000_089_000_000),
        rate_ceil_bps: u(11_000),
    });
    assert_unavailable(&quote(&deps, &env, AMOUNT), SaleUnavailable::ValueBound);
}

#[test]
fn quote_rejects_zero_fee_leg() {
    let (deps, env) = setup_open(cw20_lst());
    for amount in [0, 199] {
        assert_unavailable(&quote(&deps, &env, amount), SaleUnavailable::ZeroFeeLeg);
    }
}

#[test]
fn quote_below_seed_backing_unavailable() {
    let (mut deps, env) = setup_open(cw20_lst());
    for (backing, supply) in [(999_999, 1_000_000), (0, 0), (1_000_000, 0)] {
        set_pool(&mut deps, pool_of(backing, supply));
        assert_unavailable(&quote(&deps, &env, AMOUNT), SaleUnavailable::PoolBelowSeed);
    }
}

#[test]
fn quote_enforces_the_redemption_floor() {
    let (mut deps, env) = setup_open(cw20_lst());
    set_sale_output(&mut deps, &cw20_lst(), Some(98_505_000));
    assert!(quote(&deps, &env, AMOUNT).sale.available);
    set_sale_output(&mut deps, &cw20_lst(), Some(98_504_999));
    assert_unavailable(&quote(&deps, &env, AMOUNT), SaleUnavailable::BelowFloor);
}

#[test]
fn quote_rejects_an_invalid_issuer() {
    let (mut deps, env) = setup_open(cw20_lst());
    set_adapter(&mut deps, "adapter", cw20_lst(), 0, 100);
    let q = quote(&deps, &env, AMOUNT);
    assert_unavailable(&q, SaleUnavailable::IssuerInvalid);
    assert_eq!((q.issuer_value, q.rate_age), (None, None));

    // Same answers, different code.
    set_adapter(&mut deps, "adapter", cw20_lst(), 125, 100);
    deps.querier.contract_code_ids.insert("adapter".to_string(), 8);
    assert_unavailable(&quote(&deps, &env, AMOUNT), SaleUnavailable::IssuerInvalid);
}

#[test]
fn quote_applies_max_rate_age() {
    let (mut deps, env) = setup_open(cw20_lst());
    let now = env.block.time.seconds();
    let mut available = |time: Option<u64>, max_rate_age| {
        let rate = RateUpdateResponse {
            live: false,
            height: None,
            time,
        };
        set_adapter_with_rate(&mut deps, "adapter", cw20_lst(), 125, 100, rate);
        let limits = SudoMsg::Owner(OwnerMsg::SetLimits {
            asset: LST.to_string(),
            params: MarketParams {
                max_rate_age,
                ..default_params()
            },
        });
        sudo(deps.as_mut(), env.clone(), limits).unwrap();
        quote(&deps, &env, AMOUNT).sale.available
    };
    assert!(available(Some(now - 60), Some(60)));
    assert!(!available(Some(now - 61), Some(60)));
    assert!(!available(Some(now + 1), Some(60)));
    assert!(!available(Some(now), None));
    assert!(!available(None, Some(60)));
}

#[test]
fn quote_reports_paused_intake() {
    let (mut deps, env) = setup_open(cw20_lst());
    let pause = SudoMsg::Owner(OwnerMsg::Pause {
        asset: Some(LST.to_string()),
    });
    sudo(deps.as_mut(), env.clone(), pause).unwrap();
    let q = quote(&deps, &env, AMOUNT);
    assert_eq!(q.sale.reason.as_deref(), Some("intake is paused"));
    assert_no_terms(&q);
}
