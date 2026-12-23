#![cfg(kani)]
//! Kani property harnesses for `portfolio-exact::arithmetic`.
//!
//! Each harness mirrors a universal Lean theorem in `PortfolioSpec.Arithmetic`
//! or `PortfolioSpec.Tax.Grandfathering`. CBMC cannot bit-blast fully symbolic
//! 128-bit multipliers within the suite budget, so one operand of every
//! multiplication/division is pinned to concrete representative values while
//! the other stays symbolic; the universal claim over both operands is carried
//! by the Lean theorem named on each harness.

use portfolio_exact::arithmetic::{nav_times_units, round_div_nearest_even};

fn round_or_fail(num: i128, den: i128) -> i128 {
    match round_div_nearest_even(num, den) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            0
        }
    }
}

/// Mirrors Lean `roundDivEven_error_le_half`: the banker's-rounded result is
/// within half a unit of the exact quotient.
#[kani::proof]
fn property_rounding_error_bound() {
    let num: i32 = kani::any();
    for den in [2_i128, 10, 1000] {
        let result = round_or_fail(i128::from(num), den);
        let error = (i128::from(num) - den * result).abs();
        assert!(2 * error <= den);
    }
}

/// Exact ties resolve to the even quotient, for positive and negative numerators.
#[kani::proof]
fn property_rounding_tie_even() {
    let quotient: i16 = kani::any();
    for den in [2_i128, 10, 1000] {
        let num = i128::from(quotient) * den + den / 2;
        let result = round_or_fail(num, den);
        assert!(result % 2 == 0);
        assert!(2 * (num - den * result).abs() == den);
    }
}

/// Mirrors Lean `roundDivEven_mono`: rounding is monotone in the numerator.
#[kani::proof]
fn property_rounding_monotone() {
    let n1: i16 = kani::any();
    let n2: i16 = kani::any();
    kani::assume(n1 <= n2);
    for den in [2_i128, 10, 1000] {
        let r1 = round_or_fail(i128::from(n1), den);
        let r2 = round_or_fail(i128::from(n2), den);
        assert!(r1 <= r2);
    }
}

/// `nav_times_units` is `units * nav / 10^6` rounded half-to-even.
///
/// Fully symbolic `units * nav` is a 128-bit multiplier that CBMC cannot
/// bit-blast in budget, so units is pinned to representative values while nav
/// stays symbolic; Lean `navTimesUnits_mono_nav` and the error-bound proof
/// carry the universal claim.
#[kani::proof]
fn property_nav_times_units_error_bound() {
    let nav: u16 = kani::any();
    kani::assume(nav <= 1_000);
    for units in [0_i128, 1, 1_000, 65_535] {
        let result = match nav_times_units(units, i128::from(nav)) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
        let scaled = units * i128::from(nav);
        assert!(2 * (scaled - 1_000_000 * result).abs() <= 1_000_000);
    }
}
