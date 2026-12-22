//! Exact scaled-integer arithmetic kernels shared by production adapters and
//! formal verification harnesses.
//!
//! Scales:
//! - `Paise`: currency amount in paise (2 decimal places).
//! - `Units4`: units scaled by `10^4`.
//! - `Nav4`: net asset value per unit scaled by `10^4`.

/// Currency amount in paise (2 decimal places).
pub type Paise = i128;

/// Fund units scaled by `10^4`.
pub type Units4 = i128;

/// Net asset value per unit scaled by `10^4`.
pub type Nav4 = i128;

/// Exact rational rate applied to a `Paise` amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rate {
    /// Numerator of the rational rate.
    pub numerator: i128,
    /// Positive denominator of the rational rate.
    pub denominator: i128,
}

/// Failure modes for checked exact-arithmetic kernels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelError {
    /// The denominator was zero.
    DivisionByZero,
    /// The denominator was negative; kernel inputs must use a positive
    /// denominator.
    OutOfDomain,
    /// An intermediate checked `i128` operation overflowed.
    Overflow,
}

/// Divide `numerator` by a positive `denominator`, rounding to the nearest
/// integer with exact halves resolved to the even quotient (banker's
/// rounding).
///
/// Negative numerators round symmetrically: `-5 / 2` becomes `-2` and
/// `-7 / 2` becomes `-4`.
///
/// # Errors
///
/// - [`KernelError::DivisionByZero`] when `denominator == 0`.
/// - [`KernelError::OutOfDomain`] when `denominator < 0`.
/// - [`KernelError::Overflow`] if checked arithmetic overflows.
pub fn round_div_nearest_even(numerator: i128, denominator: i128) -> Result<i128, KernelError> {
    if denominator == 0 {
        return Err(KernelError::DivisionByZero);
    }
    if denominator < 0 {
        return Err(KernelError::OutOfDomain);
    }

    let quotient = numerator
        .checked_div(denominator)
        .ok_or(KernelError::Overflow)?;
    let remainder = numerator
        .checked_rem(denominator)
        .ok_or(KernelError::Overflow)?;
    let magnitude = remainder.checked_abs().ok_or(KernelError::Overflow)?;

    // Compare the remainder magnitude with half the denominator without
    // computing `2 * magnitude`, which could overflow near `i128::MAX`.
    let half = denominator / 2;
    let is_even_denominator = denominator % 2 == 0;
    let round_away_from_zero = if is_even_denominator && magnitude == half {
        // Exact tie: move away from zero only when the truncated quotient is
        // odd so the result is even.
        quotient % 2 != 0
    } else {
        magnitude > half
    };

    if !round_away_from_zero {
        return Ok(quotient);
    }

    if numerator >= 0 {
        quotient.checked_add(1).ok_or(KernelError::Overflow)
    } else {
        quotient.checked_sub(1).ok_or(KernelError::Overflow)
    }
}

/// Multiply scaled units and NAV to produce a paise amount rounded half-to-even.
///
/// Computes `round_div_nearest_even(units * nav, 1_000_000)`.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] if the multiplication or rounding
/// overflows `i128`.
pub fn nav_times_units(units: Units4, nav: Nav4) -> Result<Paise, KernelError> {
    let product = units.checked_mul(nav).ok_or(KernelError::Overflow)?;
    round_div_nearest_even(product, 1_000_000)
}

/// Apply an exact rational [`Rate`] to a paise amount with banker's rounding.
///
/// Computes `round_div_nearest_even(amount * rate.numerator, rate.denominator)`.
///
/// # Errors
///
/// - [`KernelError::DivisionByZero`] when `rate.denominator == 0`.
/// - [`KernelError::OutOfDomain`] when `rate.denominator < 0`.
/// - [`KernelError::Overflow`] if the multiplication or rounding overflows
///   `i128`.
pub fn apply_rate(amount: Paise, rate: Rate) -> Result<Paise, KernelError> {
    let product = amount
        .checked_mul(rate.numerator)
        .ok_or(KernelError::Overflow)?;
    round_div_nearest_even(product, rate.denominator)
}

/// Adds two paise amounts with checked `i128` arithmetic.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] when the sum overflows `i128`.
pub fn checked_add_paise(left: Paise, right: Paise) -> Result<Paise, KernelError> {
    left.checked_add(right).ok_or(KernelError::Overflow)
}

/// Subtracts two paise amounts with checked `i128` arithmetic.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] when the difference overflows `i128`.
pub fn checked_sub_paise(left: Paise, right: Paise) -> Result<Paise, KernelError> {
    left.checked_sub(right).ok_or(KernelError::Overflow)
}

/// Adds two `Units4` balances with checked `i128` arithmetic.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] when the sum overflows `i128`.
pub fn checked_add_units4(left: Units4, right: Units4) -> Result<Units4, KernelError> {
    left.checked_add(right).ok_or(KernelError::Overflow)
}

/// Subtracts two `Units4` balances with checked `i128` arithmetic.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] when the difference overflows `i128`.
pub fn checked_sub_units4(left: Units4, right: Units4) -> Result<Units4, KernelError> {
    left.checked_sub(right).ok_or(KernelError::Overflow)
}

/// Subtracts two `Nav4` values with checked `i128` arithmetic.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] when the difference overflows `i128`.
pub fn checked_sub_nav4(left: Nav4, right: Nav4) -> Result<Nav4, KernelError> {
    left.checked_sub(right).ok_or(KernelError::Overflow)
}
