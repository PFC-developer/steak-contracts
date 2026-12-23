//! Pure arithmetic for fees, bounds and thresholds.
//!
//! Every product is taken in `Uint256`, which holds any product of two `u128` factors, and every
//! result is narrowed back with a check. Fees, values and maximums round down; minimums and
//! thresholds round up.

use cosmwasm_std::{Decimal, OverflowError, Uint128, Uint256};

use crate::error::ContractError;

pub const BPS: u128 = 10_000;
/// Fee on each leg, input LST and LUNA proceeds: 0.5%.
pub const FEE_BPS: u128 = 50;
/// Share of redemption value a sale must return at least: 99%.
pub const REDEMPTION_FLOOR_BPS: u128 = 9_900;
/// Share of principal the minted xLUNA must be worth at least: 99.99%.
pub const VALUE_BOUND_BPS: u128 = 9_999;

/// `floor(a × b / den)`
fn mul_div_floor(
    a: Uint128,
    b: impl Into<Uint128>,
    den: impl Into<Uint128>,
) -> Result<Uint256, ContractError> {
    let den = den.into();
    if den.is_zero() {
        return Err(ContractError::ZeroDenominator {});
    }
    Ok(a.full_mul(b.into()) / Uint256::from(den))
}

/// `ceil(a × b / den)`
fn mul_div_ceil(
    a: Uint128,
    b: impl Into<Uint128>,
    den: impl Into<Uint128>,
) -> Result<Uint256, ContractError> {
    let den = den.into();
    if den.is_zero() {
        return Err(ContractError::ZeroDenominator {});
    }
    let den = Uint256::from(den);
    let num = a.full_mul(b.into()).checked_add(den - Uint256::one()).map_err(overflow)?;
    Ok(num / den)
}

fn narrow(value: Uint256) -> Result<Uint128, ContractError> {
    Uint128::try_from(value).map_err(|e| ContractError::Std(e.into()))
}

pub fn overflow(e: OverflowError) -> ContractError {
    ContractError::Std(e.into())
}

/// `10,000 − bps`, or an error above 100%.
fn less_bps(bps: u16) -> Result<Uint128, ContractError> {
    Uint128::new(BPS).checked_sub(Uint128::from(bps)).map_err(overflow)
}

/// Split an amount into the fee, rounded down, and the rest.
fn split_fee(amount: Uint128) -> Result<(Uint128, Uint128), ContractError> {
    let fee = narrow(mul_div_floor(amount, FEE_BPS, BPS)?)?;
    Ok((fee, amount.checked_sub(fee).map_err(overflow)?))
}

/// `(H, R)`: the LST fee and the LST to sell or redeem.
pub fn fee_legs_input(a: Uint128) -> Result<(Uint128, Uint128), ContractError> {
    split_fee(a)
}

/// `(M, P)`: the LUNA fee and the principal to deposit.
pub fn fee_legs_proceeds(d: Uint128) -> Result<(Uint128, Uint128), ContractError> {
    split_fee(d)
}

/// `F`: the least LUNA a sale of `R` may return, given its redemption value `V(R)`.
pub fn redemption_floor(v_r: Uint128) -> Result<Uint128, ContractError> {
    narrow(mul_div_ceil(v_r, REDEMPTION_FLOOR_BPS, BPS)?)
}

/// `Q`: the least LUNA a sale may return, given the output the holder signed.
pub fn quote_bound(
    quoted_luna: Uint128,
    swap_tolerance_bps: u16,
) -> Result<Uint128, ContractError> {
    narrow(mul_div_ceil(quoted_luna, less_bps(swap_tolerance_bps)?, BPS)?)
}

/// The stricter of the redemption floor and the quote bound.
pub fn min_sale_output(f: Uint128, q: Uint128) -> Uint128 {
    f.max(q)
}

/// Advisory Astroport offer/return price, rounded up to a Decimal atom. Rounding down can make
/// the pair expect more than the simulation promised and reject a fill at the exact signed floor.
/// The converter independently enforces that floor against the observed bank balance delta.
pub fn swap_belief_price(
    offer: Uint128,
    simulated_return: Uint128,
) -> Result<Decimal, ContractError> {
    Ok(Decimal::new(narrow(mul_div_ceil(offer, Decimal::one().atomics(), simulated_return)?)?))
}

/// `N`: redemption value net of the LUNA fee.
pub fn net_redemption_principal(v_r: Uint128) -> Result<Uint128, ContractError> {
    Ok(split_fee(v_r)?.1)
}

/// The highest `min_luna` a holder may sign.
pub fn max_min_luna(n: Uint128, min_luna_margin_bps: u16) -> Result<Uint128, ContractError> {
    narrow(mul_div_floor(n, less_bps(min_luna_margin_bps)?, BPS)?)
}

/// `ceil(P × 9,999 / 10,000)`
fn required_value(p: Uint128) -> Result<Uint128, ContractError> {
    narrow(mul_div_ceil(p, VALUE_BOUND_BPS, BPS)?)
}

/// Whether minted shares are worth at least 99.99% of the principal at the pool's totals.
/// It does not reject a zero mint of zero principal; callers require both to be positive.
pub fn value_bound_ok(
    x_actual: Uint128,
    b_after: Uint128,
    s_after: Uint128,
    p: Uint128,
) -> Result<bool, ContractError> {
    let value = mul_div_floor(x_actual, b_after, s_after)?;
    Ok(value >= Uint256::from(required_value(p)?))
}

/// The smallest whole share count that meets the value bound at the previewed totals.
pub fn suggested_min_xluna(
    p: Uint128,
    b_hat: Uint128,
    s_hat: Uint128,
) -> Result<Uint128, ContractError> {
    narrow(mul_div_ceil(required_value(p)?, s_hat, b_hat)?)
}

/// `V_hat`: the LUNA value of `x` shares at the previewed totals.
pub fn projected_value(
    x: Uint128,
    b_hat: Uint128,
    s_hat: Uint128,
) -> Result<Uint128, ContractError> {
    narrow(mul_div_floor(x, b_hat, s_hat)?)
}

/// `T(P)`: the principal below which rounding can cost more than one basis point.
/// `rate_ceil_bps` is the preview's `ceil(10,000 × E / S)`.
pub fn threshold_t(
    p: Uint128,
    rate_ceil_bps: Uint128,
    v_hat: Uint128,
) -> Result<Uint128, ContractError> {
    let loss = p.saturating_sub(v_hat);
    let loss_term = loss.checked_mul(Uint128::new(BPS)).map_err(overflow)?;
    Ok(rate_ceil_bps.max(loss_term))
}

/// Whether the pool snapshot alone proves `P < T(P)`: `P × S < 10,000 × B_safe`.
///
/// `true` authorizes a LUNA payout, so an empty pool is an error, never a match.
pub fn small_by_snapshot(p: Uint128, s: Uint128, b_safe: Uint128) -> Result<bool, ContractError> {
    if s.is_zero() || b_safe.is_zero() {
        return Err(ContractError::ZeroDenominator {});
    }
    Ok(p.full_mul(s) < b_safe.full_mul(BPS))
}

/// Shares the pool may mint in an epoch, as the Pledge keeper computes it.
pub fn epoch_allowance(
    supply_at_boundary: Uint128,
    bps: u32,
    floor: Uint128,
) -> Result<Uint128, ContractError> {
    Ok(narrow(mul_div_floor(supply_at_boundary, bps, BPS)?)?.max(floor))
}

/// Zero when the allowance was lowered below what is already minted.
pub fn epoch_remaining(allowance: Uint128, minted: Uint128) -> Uint128 {
    allowance.saturating_sub(minted)
}

/// The lowest qualifying `(L_max, T_max, min_claim_luna)` for the highest expected rate and the
/// most validator positions that can add rounding loss.
pub fn min_claim_bounds(
    r_max: Decimal,
    n_val: u32,
) -> Result<(Uint128, Uint128, Uint128), ContractError> {
    let one = Decimal::one().atomics();
    let bps = Uint128::new(BPS);

    let l_max = narrow(mul_div_ceil(r_max.atomics(), 1u128, one)?)?
        .checked_add(Uint128::new(2 * u128::from(n_val) + 1))
        .map_err(overflow)?;
    let rate_term = narrow(mul_div_ceil(r_max.atomics(), bps, one)?)?;
    let t_max = rate_term.max(l_max.checked_mul(bps).map_err(overflow)?);
    let min_claim = t_max.checked_mul(Uint128::new(2)).map_err(overflow)?;

    Ok((l_max, t_max, min_claim))
}
