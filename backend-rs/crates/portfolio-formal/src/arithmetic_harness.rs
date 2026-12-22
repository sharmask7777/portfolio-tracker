#![cfg(kani)]
//! Kani smoke harnesses for `portfolio-exact::arithmetic`.

use portfolio_exact::arithmetic::{Rate, apply_rate, nav_times_units, round_div_nearest_even};

#[kani::proof]
fn kani_arithmetic_rounding() {
    let num: i16 = kani::any();
    let den: i16 = kani::any();
    kani::assume(den > 0 && den <= 100);
    assert!(round_div_nearest_even(i128::from(num), i128::from(den)).is_ok());
    // Concrete tie cases are checked here; universal error bound lives in Lean.
    assert_eq!(round_div_nearest_even(5, 2), Ok(2));
    assert_eq!(round_div_nearest_even(7, 2), Ok(4));
}

#[kani::proof]
fn kani_arithmetic_money() {
    let units: i16 = kani::any();
    let nav: i16 = kani::any();
    kani::assume(units >= 0 && units <= 1_000);
    kani::assume(nav >= 0 && nav <= 1_000);
    assert!(nav_times_units(i128::from(units), i128::from(nav)).is_ok());
    let rate = Rate {
        numerator: 125,
        denominator: 1_000,
    };
    assert!(apply_rate(1_000_000, rate).is_ok());
}
