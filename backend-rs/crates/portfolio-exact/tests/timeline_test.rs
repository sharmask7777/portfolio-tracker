//! Direct tests for the exact timeline checkpoint-policy kernel.

use portfolio_exact::date::CivilDate;
use portfolio_exact::timeline::{is_checkpoint_date, is_first_day_of_month, is_last_day_of_month};

fn date(year: i32, month: u8, day: u8) -> CivilDate {
    CivilDate::new(year, month, day)
}

#[test]
fn month_boundaries_include_leap_day_and_reject_invalid_dates() {
    assert!(is_first_day_of_month(date(2024, 5, 1)));
    assert!(!is_first_day_of_month(date(2024, 5, 2)));
    assert!(is_last_day_of_month(date(2024, 5, 31)));
    assert!(is_last_day_of_month(date(2024, 2, 29)));
    assert!(is_last_day_of_month(date(2023, 2, 28)));
    assert!(is_last_day_of_month(date(2024, 12, 31)));
    assert!(!is_last_day_of_month(date(2024, 2, 28)));
    assert!(!is_first_day_of_month(date(2024, 13, 1)));
    assert!(!is_last_day_of_month(date(2024, 0, 31)));
}

#[test]
fn checkpoint_policy_matches_transaction_month_window_and_friday_rules() {
    let today = date(2026, 11, 18);

    let old_wednesday = date(2024, 5, 15);
    assert!(!is_checkpoint_date(old_wednesday, today, false));
    assert!(is_checkpoint_date(old_wednesday, today, true));

    assert!(is_checkpoint_date(date(2024, 5, 1), today, false));
    assert!(is_checkpoint_date(date(2024, 5, 31), today, false));
    assert!(is_checkpoint_date(date(2024, 2, 29), today, false));

    let old_friday = date(2024, 5, 17);
    assert!(is_checkpoint_date(old_friday, today, false));

    // Exact 90-day window is inclusive; 91 days ago is outside.
    assert!(is_checkpoint_date(date(2026, 8, 20), today, false));
    assert!(!is_checkpoint_date(date(2026, 8, 19), today, false));
    assert!(is_checkpoint_date(date(2026, 10, 20), today, false));
    assert!(is_checkpoint_date(today, today, false));

    // Future dates are not part of the recent window unless Friday/boundary.
    assert!(!is_checkpoint_date(date(2026, 12, 2), today, false));
    assert!(is_checkpoint_date(date(2027, 1, 1), today, false));
}

#[test]
fn underflowing_ninety_day_window_falls_back_to_today() {
    let today = CivilDate::new(i32::MIN + 10, 1, 15);
    assert!(today.is_valid());
    assert!(!is_first_day_of_month(today));
    assert!(!is_last_day_of_month(today));
    assert!(is_checkpoint_date(today, today, false));
}
