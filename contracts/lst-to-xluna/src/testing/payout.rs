use cosmwasm_std::{BankMsg, CosmosMsg, Env, Response, Uint128, coin, coins, from_json};

use super::helpers::*;
use crate::{
    contract::query,
    error::ContractError,
    math::value_bound_ok,
    msg::{BalancesResponse, ConvertParams, QueryMsg},
    pledge::{PoolSnapshot, PreviewOutcome},
    sale::{REPLY_DEPOSIT, REPLY_SWAP},
    state::{ACTIVE_OP, CONFIG, FEE_INVENTORY, FeeInventory, POOL_GENERATION},
};

const AMOUNT: u128 = 80_000_000;
/// The example's pool after 99,002,500 uluna mints 90,002,272 uxluna.
const AFTER: (u128, u128) = (1_100_099_002_500, 1_000_090_002_272);

fn u(amount: u128) -> Uint128 {
    Uint128::new(amount)
}

/// The holder is paid exactly `amount` uxluna, and nothing else is sent.
fn assert_pays(res: &Response, amount: u128) {
    assert_eq!(res.messages.len(), 1);
    assert_eq!(
        res.messages[0].msg,
        CosmosMsg::Bank(BankMsg::Send {
            to_address: "holder".to_string(),
            amount: coins(amount, "uxluna"),
        })
    );
}

fn example_sale(deps: &mut MockDeps, env: &Env, minted: u128) -> Result<Response, ContractError> {
    let after = (99_500_000, minted, pool_of(AFTER.0, AFTER.1));
    run_sale(deps, env, &cw20_lst(), AMOUNT, default_convert(), after)
}

fn balances(deps: &MockDeps, env: &Env) -> BalancesResponse {
    from_json(query(deps.as_ref(), env.clone(), QueryMsg::Balances {}).unwrap()).unwrap()
}

/// A market whose sale of 100,000 units returns exactly `d`, at redemption value.
fn setup_sale_of(d: u128, pool: PoolSnapshot, preview: PreviewOutcome) -> (MockDeps, Env) {
    let (mut deps, env) = setup_open(cw20_lst());
    set_adapter(&mut deps, "adapter", cw20_lst(), d, 99_500);
    set_sale_output(&mut deps, &cw20_lst(), Some(d));
    set_pool(&mut deps, pool);
    set_preview(&mut deps, preview);
    (deps, env)
}

fn signed(d: u128, min_xluna: u128) -> ConvertParams {
    ConvertParams {
        min_xluna: u(min_xluna),
        quoted_luna: u(d),
        ..default_convert()
    }
}

/// 110,552 uluna leaves P = 110,000. 100,000 uluna of rewards compound before the deposit, so it
/// mints 100,000 at a rate of 1.10.
const COMPOUNDING_D: u128 = 110_552;

fn setup_compounding() -> (MockDeps, Env) {
    let preview = PreviewOutcome::Success {
        x: u(100_000),
        b_hat: u(1_210_000),
        s_hat: u(1_100_000),
        rate_ceil_bps: u(11_000),
    };
    setup_sale_of(COMPOUNDING_D, pool_of(1_000_000, 1_000_000), preview)
}

#[test]
fn compounding_fixture_pays_full_mint() {
    let (mut deps, env) = setup_compounding();
    let after = (COMPOUNDING_D, 100_000, pool_of(1_210_000, 1_100_000));
    let terms = signed(COMPOUNDING_D, 100_000);
    let res = run_sale(&mut deps, &env, &cw20_lst(), 100_000, terms, after).unwrap();
    assert_pays(&res, 100_000);
}

#[test]
fn compounding_fixture_rejects_min_one_above() {
    let (mut deps, env) = setup_compounding();
    let terms = signed(COMPOUNDING_D, 100_001);
    let err = convert(&mut deps, &env, &cw20_lst(), 100_000, terms).unwrap_err();
    assert!(matches!(err, ContractError::BelowMinXluna { .. }), "{err:?}");
}

/// 954,773 uluna leaves P = 950,000, into a pool slashed by 5%.
const FRACTIONAL_D: u128 = 954_773;

fn setup_fractional() -> (MockDeps, Env) {
    let mut pool = pool_of(950_000, 1_000_001);
    pool.epoch.floor = u(2_000_000);
    pool.epoch.allowance = u(2_000_000);
    let preview = PreviewOutcome::Success {
        x: u(999_999),
        b_hat: u(1_900_000),
        s_hat: u(2_000_000),
        rate_ceil_bps: u(9_500),
    };
    let (mut deps, env) = setup_sale_of(FRACTIONAL_D, pool, preview);
    CONFIG
        .update(&mut deps.storage, |mut config| -> Result<_, ContractError> {
            config.min_pool_backing = u(900_000);
            Ok(config)
        })
        .unwrap();
    (deps, env)
}

#[test]
fn fractional_backing_passes_signed_min() {
    let (mut deps, env) = setup_fractional();
    let after = (FRACTIONAL_D, 999_999, pool_of(1_900_000, 2_000_000));
    let terms = signed(FRACTIONAL_D, 999_999);
    let res = run_sale(&mut deps, &env, &cw20_lst(), 100_000, terms, after).unwrap();
    assert_pays(&res, 999_999);
}

#[test]
fn fractional_backing_rejects_min_1_000_000() {
    let (mut deps, env) = setup_fractional();
    let terms = signed(FRACTIONAL_D, 1_000_000);
    let err = convert(&mut deps, &env, &cw20_lst(), 100_000, terms).unwrap_err();
    assert!(matches!(err, ContractError::BelowMinXluna { .. }), "{err:?}");
}

/// P = 950,000 needs 949,905 uluna of value: 999,900 shares at 0.95, not 999,899.
#[test]
fn mint_one_unit_below_bound_reverts() {
    for (minted, ok) in [(999_899, false), (999_900, true)] {
        let (mut deps, env) = setup_fractional();
        let after = (FRACTIONAL_D, minted, pool_of(1_900_000, 2_000_000));
        let res = run_sale(&mut deps, &env, &cw20_lst(), 100_000, signed(FRACTIONAL_D, 1), after);
        if ok {
            assert_pays(&res.unwrap(), minted);
        } else {
            assert_eq!(res.unwrap_err(), ContractError::ValueBoundFailed {});
        }
    }
}

#[test]
fn zero_mint_reverts() {
    let (mut deps, env) = setup_open(cw20_lst());
    assert_eq!(example_sale(&mut deps, &env, 0).unwrap_err(), ContractError::ZeroMint {});
}

#[test]
fn mint_below_signed_minimum_reverts() {
    let (mut deps, env) = setup_open(cw20_lst());
    let below = ContractError::BelowMinXluna {
        min: u(89_500_000),
        actual: u(89_499_999),
    };
    assert_eq!(example_sale(&mut deps, &env, 89_499_999).unwrap_err(), below);
}

#[test]
fn post_deposit_query_failure_reverts() {
    let (mut deps, env) = setup_open(cw20_lst());
    let mut stale = pool_of(AFTER.0, AFTER.1);
    stale.height = 999;
    let after = (99_500_000, 90_002_272, stale);
    let res = run_sale(&mut deps, &env, &cw20_lst(), AMOUNT, default_convert(), after);
    assert_eq!(res.unwrap_err(), ContractError::PoolQueryFailed {});
}

/// uxluna already held, or arriving during the swap, never makes up for a short mint.
#[test]
fn unrelated_xluna_does_not_fill_gap() {
    let (mut deps, env) = setup_open(cw20_lst());
    credit(&mut deps, &env, "uxluna", 500_000_000);
    convert(&mut deps, &env, &cw20_lst(), AMOUNT, default_convert()).unwrap();
    credit(&mut deps, &env, "uluna", 99_500_000);
    credit(&mut deps, &env, "uxluna", 500_000_000);
    reply_ok(&mut deps, &env, REPLY_SWAP).unwrap();
    credit(&mut deps, &env, "uxluna", 89_499_999);
    let err = reply_ok(&mut deps, &env, REPLY_DEPOSIT).unwrap_err();
    assert!(matches!(err, ContractError::BelowMinXluna { .. }), "{err:?}");
}

#[test]
fn fee_inventory_booked_once() {
    let (mut deps, env) = setup_open(cw20_lst());
    let res = example_sale(&mut deps, &env, 90_002_272).unwrap();
    assert_pays(&res, 90_002_272);
    let expected = FeeInventory {
        lst: u(400_000),
        luna: u(497_500),
    };
    assert_eq!(FEE_INVENTORY.load(&deps.storage, LST).unwrap(), expected);
    assert_eq!(POOL_GENERATION.load(&deps.storage).unwrap(), 1);
    assert!(!ACTIVE_OP.exists(&deps.storage));
    assert!(reply_ok(&mut deps, &env, REPLY_DEPOSIT).is_err());

    // A second sale adds to both, under its own operation ID.
    let res = example_sale(&mut deps, &env, 90_002_272).unwrap();
    let id = res.events[0].attributes.iter().find(|a| a.key == "operation_id").unwrap();
    assert_eq!(id.value, "lst2x-2");
    let fees = FEE_INVENTORY.load(&deps.storage, LST).unwrap();
    assert_eq!((fees.lst, fees.luna), (u(800_000), u(995_000)));
    assert_eq!(POOL_GENERATION.load(&deps.storage).unwrap(), 2);
}

#[test]
fn converted_event_itemizes_the_sale() {
    let (mut deps, env) = setup_open(cw20_lst());
    let res = example_sale(&mut deps, &env, 90_002_272).unwrap();
    assert_eq!(res.events[0].ty, "lst2x/converted");
    let attributes: Vec<_> =
        res.events[0].attributes.iter().map(|a| (a.key.as_str(), a.value.as_str())).collect();
    assert_eq!(attributes, vec![
        ("op_id", "1"),
        ("asset", LST),
        ("holder", "holder"),
        ("route", "swap"),
        ("input", "80000000"),
        ("h", "400000"),
        ("r", "79600000"),
        ("d", "99500000"),
        ("m", "497500"),
        ("p", "99002500"),
        ("x", "90002272"),
        ("operation_id", "lst2x-1"),
    ]);
}

#[test]
fn balances_report_unassigned_transfers_and_deficits() {
    let (mut deps, env) = setup_open(native_lst());
    let after = (99_500_000, 90_002_272, pool_of(AFTER.0, AFTER.1));
    run_sale(&mut deps, &env, &native_lst(), AMOUNT, default_convert(), after).unwrap();
    // Not modelled by the mock: the payout leaves and the LST fee stays.
    let own = |denom: &str| (env.contract.address.to_string(), denom.to_string());
    deps.querier.bank.insert(own("uxluna"), u(0));
    credit(&mut deps, &env, "factory/hub/lst", 400_000);

    credit(&mut deps, &env, "uluna", 7);
    let res = balances(&deps, &env);
    let fees = FeeInventory {
        lst: u(400_000),
        luna: u(497_500),
    };
    assert_eq!(res.per_market, vec![("native:factory/hub/lst".to_string(), fees)]);
    let lst = "factory/hub/lst";
    assert_eq!(res.holdings, vec![coin(497_507, "uluna"), coin(0, "uxluna"), coin(400_000, lst)]);
    assert_eq!(res.unassigned, vec![coin(7, "uluna"), coin(0, "uxluna"), coin(0, lst)]);
    assert!(!res.deficit);

    deps.querier.bank.insert(own(lst), u(399_999));
    let res = balances(&deps, &env);
    assert!(res.deficit);
    assert_eq!(res.unassigned[2], coin(0, lst));
}

#[test]
fn conservation_over_random_amounts() {
    let mut seed = 42u128;
    let mut next = |min: u128, max: u128| {
        seed = seed * 6_364_136_223_846_793_005 % (1 << 61);
        min + (seed >> 8) % (max - min)
    };
    for _ in 0..200 {
        let (mut deps, env) = setup_open(cw20_lst());
        let amount = next(1_000_000, 1_000_000_000_000);
        let issuer_rate = next(5_000, 50_000);
        let supply = 1_000_000_000_000_000;
        let backing = supply / 10_000 * next(8_000, 30_000);
        set_adapter(&mut deps, "adapter", cw20_lst(), issuer_rate, 10_000);
        set_pool(&mut deps, pool_of(backing, supply));

        let h = amount * 50 / 10_000;
        let value = (amount - h) * issuer_rate / 10_000;
        let d = value - next(0, value / 100);
        set_sale_output(&mut deps, &cw20_lst(), Some(d));
        let p = d - d * 50 / 10_000;
        let x = p * supply / backing;
        let after = pool_of(backing + p, supply + x);
        let res =
            run_sale(&mut deps, &env, &cw20_lst(), amount, signed(d, x), (d, x, after)).unwrap();

        assert_pays(&res, x);
        assert!(value_bound_ok(u(x), u(backing + p), u(supply + x), u(p)).unwrap());
        let fees = FEE_INVENTORY.load(&deps.storage, LST).unwrap();
        assert_eq!((fees.lst, fees.luna), (u(h), u(d - p)));
        // Every uluna is either deposited or booked as a fee.
        assert_eq!(balances(&deps, &env).unassigned[0], coin(0, "uluna"));
    }
}
