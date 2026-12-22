//! Direct unit tests for exact arithmetic kernels.
#![allow(clippy::unwrap_used)]
use portfolio_exact::arithmetic::{
    KernelError, Rate, apply_rate, nav_times_units, round_div_nearest_even,
};

#[test]
fn round_div_nearest_even_uses_bankers_rounding() {
    assert_eq!(round_div_nearest_even(5, 2).unwrap(), 2);
    assert_eq!(round_div_nearest_even(7, 2).unwrap(), 4);
    assert_eq!(round_div_nearest_even(-5, 2).unwrap(), -2);
    assert_eq!(round_div_nearest_even(-7, 2).unwrap(), -4);
    assert_eq!(round_div_nearest_even(15, 10).unwrap(), 2);
    assert_eq!(round_div_nearest_even(25, 10).unwrap(), 2);
}

#[test]
fn nav_units_and_rate_match_decimal_scale() {
    assert_eq!(nav_times_units(1_000_000, 1_000_000).unwrap(), 1_000_000);
    let rate = Rate {
        numerator: 125,
        denominator: 1_000,
    };
    assert_eq!(apply_rate(1_000_000, rate).unwrap(), 125_000);
}

#[test]
fn round_div_nearest_even_rejects_zero_and_negative_denominators() {
    assert_eq!(
        round_div_nearest_even(5, 0),
        Err(KernelError::DivisionByZero)
    );
    assert_eq!(round_div_nearest_even(5, -2), Err(KernelError::OutOfDomain));
}

#[test]
fn round_div_nearest_even_reports_overflow_and_domain_errors() {
    assert_eq!(
        round_div_nearest_even(i128::MIN, -1),
        Err(KernelError::OutOfDomain)
    );
    assert_eq!(nav_times_units(i128::MAX, 2), Err(KernelError::Overflow));
    let rate = Rate {
        numerator: 125,
        denominator: 1_000,
    };
    assert_eq!(apply_rate(i128::MAX, rate), Err(KernelError::Overflow));
    assert_eq!(
        apply_rate(
            1_000,
            Rate {
                numerator: 0,
                denominator: 0
            }
        ),
        Err(KernelError::DivisionByZero)
    );
    assert_eq!(
        apply_rate(
            1_000,
            Rate {
                numerator: 1,
                denominator: -1
            }
        ),
        Err(KernelError::OutOfDomain)
    );
    assert_eq!(
        apply_rate(
            1_000,
            Rate {
                numerator: 1,
                denominator: 0
            }
        ),
        Err(KernelError::DivisionByZero)
    );
}

#[test]
fn nav_times_units_rounds_half_to_even() {
    assert_eq!(nav_times_units(1_000_000, 1_000_000), Ok(1_000_000));
    assert_eq!(nav_times_units(5_000_000, 1_000_000), Ok(5_000_000));
    // 0.5 paise tie rounds to even (0).
    assert_eq!(nav_times_units(500_000, 1), Ok(0));
    // 1.5 paise tie rounds to even (2).
    assert_eq!(nav_times_units(1_500_000, 1), Ok(2));
    // 2.5 paise tie rounds to even (2).
    assert_eq!(nav_times_units(2_500_000, 1), Ok(2));
}

#[test]
fn round_div_nearest_even_handles_ties_and_non_ties() {
    // Non-tie rounding checks.
    assert_eq!(round_div_nearest_even(3, 2).unwrap(), 2);
    assert_eq!(round_div_nearest_even(4, 3).unwrap(), 1);
    assert_eq!(round_div_nearest_even(5, 3).unwrap(), 2);
    assert_eq!(round_div_nearest_even(-3, 2).unwrap(), -2);
    assert_eq!(round_div_nearest_even(-4, 3).unwrap(), -1);
    assert_eq!(round_div_nearest_even(-5, 3).unwrap(), -2);
    // Negative tie cases.
    assert_eq!(round_div_nearest_even(-15, 10).unwrap(), -2);
    assert_eq!(round_div_nearest_even(-25, 10).unwrap(), -2);
    assert_eq!(round_div_nearest_even(0, 5).unwrap(), 0);
}
