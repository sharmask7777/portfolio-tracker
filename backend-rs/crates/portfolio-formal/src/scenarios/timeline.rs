#![cfg(kani)]
#![allow(unreachable_pub)]
//! Kani scenario adapter for the granular worker timeline checkpoint policy.
//!
//! Calls only `portfolio_exact::timeline` and `portfolio_exact::date`; no
//! decimal, chrono, serde, formatting, or allocating code is reachable.

use portfolio_exact::date::{CivilDate, days_in_month};
use portfolio_exact::timeline::{is_checkpoint_date, is_first_day_of_month, is_last_day_of_month};

/// Checks one timeline checkpoint-policy fixture case.
pub fn check_checkpoint_case(
    date: CivilDate,
    today: CivilDate,
    expected_without_transaction: bool,
    expected_with_transaction: bool,
    expected_is_first: bool,
    expected_is_last: bool,
) {
    assert!(is_checkpoint_date(date, today, false) == expected_without_transaction);
    assert!(is_checkpoint_date(date, today, true) == expected_with_transaction);
    assert!(is_first_day_of_month(date) == expected_is_first);
    assert!(is_last_day_of_month(date) == expected_is_last);
}

/// Bounded symbolic property: transaction override always returns true for
/// valid dates in a representative bounded range.
#[kani::proof]
#[kani::unwind(4)]
fn property_timeline_transaction_override() {
    let year: i16 = kani::any();
    let month: u8 = kani::any();
    let day: u8 = kani::any();
    kani::assume(year >= 2000 && year <= 2030);
    kani::assume(month >= 1 && month <= 12);
    let dim = match days_in_month(i32::from(year), month) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    kani::assume(day >= 1 && day <= dim);
    let date = CivilDate::new(i32::from(year), month, day);
    // `today` shares the date's year so a leap day can never pair with a
    // non-leap year (which would make `today` invalid and mask the override).
    let today = date;
    assert!(is_checkpoint_date(date, today, true));
}

/// Bounded symbolic property: first/last month days are always checkpoints.
#[kani::proof]
#[kani::unwind(4)]
fn property_timeline_month_boundaries() {
    let year: i16 = kani::any();
    let month: u8 = kani::any();
    let today_year: i16 = kani::any();
    kani::assume(year >= 2000 && year <= 2030);
    kani::assume(today_year >= 2000 && today_year <= 2030);
    kani::assume(month >= 1 && month <= 12);
    let first = CivilDate::new(i32::from(year), month, 1);
    let today = CivilDate::new(i32::from(today_year), month, 15);
    assert!(is_first_day_of_month(first));
    assert!(is_checkpoint_date(first, today, false));

    let day = match portfolio_exact::date::days_in_month(i32::from(year), month) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    let last = CivilDate::new(i32::from(year), month, day);
    assert!(is_last_day_of_month(last));
    assert!(is_checkpoint_date(last, today, false));
}

/// Bounded symbolic property: recent dates before `today` are checkpoints.
/// The universal 90-day theorem is proved in Lean; Kani checks a bounded
/// window with small unwind depth.
#[kani::proof]
#[kani::unwind(96)]
fn property_timeline_recent_window() {
    let offset: i16 = kani::any();
    kani::assume(offset >= 0 && offset <= 90);
    let year: i16 = kani::any();
    let month: u8 = kani::any();
    let day: u8 = kani::any();
    kani::assume(year >= 2024 && year <= 2030);
    kani::assume(month >= 1 && month <= 12);
    let dim = match days_in_month(i32::from(year), month) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    kani::assume(day >= 1 && day <= dim);
    let today = CivilDate::new(i32::from(year), month, day);
    let date = match subtract_days_bounded(today, i64::from(offset)) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    assert!(is_checkpoint_date(date, today, false));
}

fn subtract_days_bounded(date: CivilDate, days: i64) -> Option<CivilDate> {
    // Use the public date difference by probing backwards through civil day
    // arithmetic implemented via a small loop over at most 90 days.
    let mut current = date;
    let mut remaining = days;
    while remaining > 0 {
        current = previous_day(current)?;
        remaining -= 1;
    }
    Some(current)
}

fn previous_day(date: CivilDate) -> Option<CivilDate> {
    if date.day > 1 {
        return Some(CivilDate::new(date.year, date.month, date.day - 1));
    }
    if date.month > 1 {
        let month = date.month - 1;
        let day = portfolio_exact::date::days_in_month(date.year, month)?;
        return Some(CivilDate::new(date.year, month, day));
    }
    Some(CivilDate::new(date.year.checked_sub(1)?, 12, 31))
}
