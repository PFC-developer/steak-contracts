use std::str::FromStr;

use cosmwasm_std::{Decimal, Uint128};

use crate::{error::ContractError, math::*};

const MAX: Uint128 = Uint128::MAX;

fn u(amount: u128) -> Uint128 {
    Uint128::new(amount)
}

#[test]
fn eighty_lst_example() {
    assert_eq!(fee_legs_input(u(80_000_000)).unwrap(), (u(400_000), u(79_600_000)));
    assert_eq!(fee_legs_proceeds(u(99_500_000)).unwrap(), (u(497_500), u(99_002_500)));
    assert_eq!(fee_legs_proceeds(u(98_505_000)).unwrap(), (u(492_525), u(98_012_475)));
    assert_eq!(redemption_floor(u(99_500_000)).unwrap(), u(98_505_000));
    assert_eq!(quote_bound(u(99_500_000), 50).unwrap(), u(99_002_500));
    assert_eq!(min_sale_output(u(98_505_000), u(99_002_500)), u(99_002_500));
    assert_eq!(min_sale_output(u(99_002_500), u(98_505_000)), u(99_002_500));
}

#[test]
fn fees_round_down_and_bounds_round_up() {
    // 199 × 50 / 10,000 = 0.995
    assert_eq!(fee_legs_input(u(199)).unwrap(), (u(0), u(199)));
    assert_eq!(fee_legs_input(u(200)).unwrap(), (u(1), u(199)));
    assert_eq!(fee_legs_proceeds(u(399)).unwrap(), (u(1), u(398)));
    // 101 × 0.99 = 99.99 and 101 × 0.995 = 100.495
    assert_eq!(redemption_floor(u(101)).unwrap(), u(100));
    assert_eq!(quote_bound(u(101), 50).unwrap(), u(101));
}

#[test]
fn tolerance_above_one_hundred_percent_errors() {
    assert_eq!(quote_bound(u(100), 10_000).unwrap(), u(0));
    assert!(quote_bound(u(100), 10_001).is_err());
    assert_eq!(max_min_luna(u(100), 10_000).unwrap(), u(0));
    assert!(max_min_luna(u(100), 10_001).is_err());
}

#[test]
fn swap_price_rounds_up_without_losing_range_checks() {
    // Exact prices stay exact; sub-atom positive prices must not become zero.
    assert_eq!(swap_belief_price(u(4), u(5)).unwrap(), Decimal::percent(80));
    assert_eq!(swap_belief_price(u(1), u(1_000_000_000_000_000_001)).unwrap(), Decimal::new(u(1)));
    assert_eq!(swap_belief_price(MAX, MAX).unwrap(), Decimal::one());
    assert!(swap_belief_price(MAX, u(1)).is_err());
    assert_eq!(swap_belief_price(u(1), u(0)).unwrap_err(), ContractError::ZeroDenominator {});
}

#[test]
fn min_luna_cap() {
    let n = net_redemption_principal(u(99_500_000)).unwrap();
    assert_eq!(n, u(99_002_500));
    assert_eq!(max_min_luna(n, 10).unwrap(), u(98_903_497));
}

#[test]
fn suggested_minimum_fractional_backing() {
    assert_eq!(suggested_min_xluna(u(950_000), u(1_900_000), u(2_000_000)).unwrap(), u(999_900));
}

#[test]
fn suggested_minimum_is_the_smallest_count_that_passes() {
    for (p, b, s) in [
        (950_000, 1_900_000, 2_000_000),
        (1_000_000, 1_000_000, 1_000_000),
        (110_019, 20_110_019, 1_005_500),
        (12_345_678, 7_000_003, 5_999_999),
    ] {
        let min = suggested_min_xluna(u(p), u(b), u(s)).unwrap();
        assert!(value_bound_ok(min, u(b), u(s), u(p)).unwrap());
        assert!(!value_bound_ok(min - u(1), u(b), u(s), u(p)).unwrap());
    }
}

#[test]
fn value_bound_fractional_backing() {
    // 949,999 >= 949,905
    assert!(value_bound_ok(u(999_999), u(1_900_000), u(2_000_000), u(950_000)).unwrap());
}

#[test]
fn value_bound_one_unit_below_fails() {
    assert!(!value_bound_ok(u(999_899), u(1_000_000), u(1_000_000), u(1_000_000)).unwrap());
    assert!(value_bound_ok(u(999_900), u(1_000_000), u(1_000_000), u(1_000_000)).unwrap());
}

#[test]
fn value_bound_compounding_fixture() {
    assert!(value_bound_ok(u(100_000), u(1_210_000), u(1_100_000), u(110_000)).unwrap());
}

#[test]
fn threshold_pending_rewards() {
    let v = projected_value(u(5_500), u(20_110_019), u(1_005_500)).unwrap();
    assert_eq!(v, u(110_000));
    // Terms 200,000 and 190,000.
    assert_eq!(threshold_t(u(110_019), u(200_000), v).unwrap(), u(200_000));
    // Terms 12,001 and 20,000.
    assert_eq!(threshold_t(u(15_000), u(12_001), u(14_998)).unwrap(), u(20_000));
    // A projected gain is no loss.
    assert_eq!(threshold_t(u(100), u(12_001), u(101)).unwrap(), u(12_001));
}

#[test]
fn snapshot_small_proceeds() {
    assert!(small_by_snapshot(u(19_999), u(1_000_000), u(2_000_000)).unwrap());
    assert!(!small_by_snapshot(u(20_000), u(1_000_000), u(2_000_000)).unwrap());
}

#[test]
fn epoch_capacity_examples() {
    let a = epoch_allowance(u(1_000_003), 2_500, u(0)).unwrap();
    assert_eq!(a, u(250_000));
    let lowered = epoch_allowance(u(1_000_003), 500, u(0)).unwrap();
    assert_eq!(lowered, u(50_000));
    assert_eq!(epoch_remaining(lowered, u(250_000)), u(0));
    assert_eq!(epoch_remaining(a, u(100_000)), u(150_000));
    assert_eq!(epoch_allowance(u(1_250_003), 500, u(0)).unwrap(), u(62_500));
    // The floor dominates.
    assert_eq!(epoch_allowance(u(10), 500, u(7_000)).unwrap(), u(7_000));
    assert_eq!(epoch_allowance(u(1_000_000), 0, u(0)).unwrap(), u(0));
}

#[test]
fn minimum_sizing_example() {
    assert_eq!(
        min_claim_bounds(Decimal::from_str("1.2").unwrap(), 32).unwrap(),
        (u(67), u(670_000), u(1_340_000))
    );
}

#[test]
fn minimum_sizing_rounds_the_rate_up() {
    let whole = min_claim_bounds(Decimal::one(), 1).unwrap();
    assert_eq!(whole, (u(4), u(40_000), u(80_000)));
    let just_above = min_claim_bounds(Decimal::from_str("1.000000000000000001").unwrap(), 1);
    assert_eq!(just_above.unwrap(), (u(5), u(50_000), u(100_000)));
}

#[test]
fn u128_max_products_do_not_overflow() {
    assert!(value_bound_ok(MAX, MAX, MAX, MAX).unwrap());
    assert!(!small_by_snapshot(MAX, MAX, MAX).unwrap());
    assert_eq!(projected_value(MAX, MAX, MAX).unwrap(), MAX);
    suggested_min_xluna(MAX, MAX, MAX).unwrap();
    assert_eq!(epoch_allowance(MAX, 10_000, u(0)).unwrap(), MAX);
    assert_eq!(quote_bound(MAX, 0).unwrap(), MAX);
    let (h, r) = fee_legs_input(MAX).unwrap();
    assert_eq!(h + r, MAX);
    redemption_floor(MAX).unwrap();
}

#[test]
fn results_too_large_for_u128_error() {
    assert!(projected_value(MAX, MAX, u(1)).is_err());
    assert!(suggested_min_xluna(MAX, u(1), MAX).is_err());
    assert!(threshold_t(MAX, u(1), u(0)).is_err());
    assert!(epoch_allowance(MAX, 10_001, u(0)).is_err());
    assert!(min_claim_bounds(Decimal::MAX, u32::MAX).is_ok());
}

#[test]
fn zero_denominators_error() {
    let zero = ContractError::ZeroDenominator {};
    assert_eq!(value_bound_ok(u(1), u(1), u(0), u(1)).unwrap_err(), zero);
    assert_eq!(suggested_min_xluna(u(1), u(0), u(1)).unwrap_err(), zero);
    assert_eq!(projected_value(u(1), u(1), u(0)).unwrap_err(), zero);
    assert_eq!(small_by_snapshot(u(1), u(1), u(0)).unwrap_err(), zero);
    // An empty pool must not read as "small proceeds", which authorizes a LUNA payout.
    assert_eq!(small_by_snapshot(u(1), u(0), u(1)).unwrap_err(), zero);
}
