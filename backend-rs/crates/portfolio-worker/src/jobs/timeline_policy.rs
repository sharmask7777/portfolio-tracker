//! Granular timeline policy for historical portfolio valuation reconstruction.

use chrono::{Datelike, Days, NaiveDate, Weekday};
use portfolio_exact::date::CivilDate;
use portfolio_exact::timeline as exact_timeline;

/// Converts a validated Chrono date into the exact civil-date kernel shape.
fn exact_civil_date(date: NaiveDate) -> Option<CivilDate> {
    let month = u8::try_from(date.month()).ok()?;
    let day = u8::try_from(date.day()).ok()?;
    Some(CivilDate::new(date.year(), month, day))
}

/// Determines whether a given date requires a valuation checkpoint record.
///
/// Statutory and financial invariants enforced:
/// 1. **Transaction Dates**: Any date containing a trade/cashflow is strictly a checkpoint date.
/// 2. **Month Boundaries**: The first day and the last day of every month are mandatorily checkpoints,
///    ensuring accurate monthly, quarterly, and statutory FY reporting.
/// 3. **Recent Granularity (< 90 days from today)**: Every calendar day within the last 3 months
///    is recorded to provide fine-grained day-to-day visualization.
/// 4. **Long-Term Weekly Snapshots (>= 90 days from today)**: Every Friday is recorded to ensure
///    weekly market mark-to-market progression without artificial cliffs.
pub fn is_checkpoint_date(date: NaiveDate, today: NaiveDate, has_transaction: bool) -> bool {
    if let (Some(exact_date), Some(exact_today)) = (exact_civil_date(date), exact_civil_date(today))
    {
        return exact_timeline::is_checkpoint_date(exact_date, exact_today, has_transaction);
    }
    is_checkpoint_date_legacy(date, today, has_transaction)
}

/// Legacy Chrono implementation retained only when civil-date conversion is out of range.
fn is_checkpoint_date_legacy(date: NaiveDate, today: NaiveDate, has_transaction: bool) -> bool {
    // 1. Transaction dates are always checkpoints
    if has_transaction {
        return true;
    }

    // 2. First day and last day of every month are mandatory
    if is_first_day_of_month_legacy(date) || is_last_day_of_month_legacy(date) {
        return true;
    }

    // 3. Last 3 months (90 days) from today: every single day
    let three_months_ago = today.checked_sub_days(Days::new(90)).unwrap_or(today);
    if date >= three_months_ago && date <= today {
        return true;
    }

    // 4. Older than 3 months: every Friday
    if date.weekday() == Weekday::Fri {
        return true;
    }

    false
}

/// Returns true if `date` is the first day of its month (day == 1).
#[inline]
pub fn is_first_day_of_month(date: NaiveDate) -> bool {
    if let Some(exact_date) = exact_civil_date(date) {
        return exact_timeline::is_first_day_of_month(exact_date);
    }
    is_first_day_of_month_legacy(date)
}

fn is_first_day_of_month_legacy(date: NaiveDate) -> bool {
    date.day() == 1
}

/// Returns true if `date` is the last calendar day of its month.
#[inline]
pub fn is_last_day_of_month(date: NaiveDate) -> bool {
    if let Some(exact_date) = exact_civil_date(date) {
        return exact_timeline::is_last_day_of_month(exact_date);
    }
    is_last_day_of_month_legacy(date)
}

fn is_last_day_of_month_legacy(date: NaiveDate) -> bool {
    let next_day = date.succ_opt();
    match next_day {
        Some(d) => d.day() == 1,
        None => false,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const TIMELINE_SCENARIO_JSON: &str = include_str!("../../../../formal/scenarios/timeline.json");

    fn timeline_scenario() -> serde_json::Value {
        serde_json::from_str(TIMELINE_SCENARIO_JSON).expect("valid timeline scenario fixture JSON")
    }

    fn scenario_item() -> serde_json::Value {
        timeline_scenario()
            .get("timeline_cases")
            .and_then(serde_json::Value::as_array)
            .and_then(|items| {
                items.iter().find(|item| {
                    item.get("id").and_then(serde_json::Value::as_str)
                        == Some("checkpoint_policy_rules")
                })
            })
            .cloned()
            .expect("checkpoint_policy_rules timeline fixture")
    }

    fn fixture_str<'a>(item: &'a serde_json::Value, key: &str) -> &'a str {
        item.get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_else(|| panic!("missing timeline fixture field {key}"))
    }

    fn fixture_date(item: &serde_json::Value, key: &str) -> NaiveDate {
        NaiveDate::parse_from_str(fixture_str(item, key), "%Y-%m-%d")
            .expect("valid timeline fixture date")
    }

    fn fixture_check<'a>(item: &'a serde_json::Value, id: &str) -> &'a serde_json::Value {
        item.get("checks")
            .and_then(serde_json::Value::as_array)
            .and_then(|checks| {
                checks
                    .iter()
                    .find(|check| check.get("id").and_then(serde_json::Value::as_str) == Some(id))
            })
            .unwrap_or_else(|| panic!("missing timeline check {id}"))
    }

    fn fixture_bool(item: &serde_json::Value, key: &str) -> bool {
        item.get(key)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or_else(|| panic!("missing timeline fixture bool {key}"))
    }

    fn fixture_weekday(item: &serde_json::Value) -> Weekday {
        match fixture_str(item, "expected_weekday") {
            "Mon" => Weekday::Mon,
            "Tue" => Weekday::Tue,
            "Wed" => Weekday::Wed,
            "Thu" => Weekday::Thu,
            "Fri" => Weekday::Fri,
            "Sat" => Weekday::Sat,
            "Sun" => Weekday::Sun,
            other => panic!("unknown fixture weekday {other}"),
        }
    }

    #[test]
    fn test_checkpoint_policy_rules() {
        let scenario = scenario_item();
        let today = fixture_date(&scenario, "today");

        // 1. Transaction date must always be true
        let old_wednesday_check = fixture_check(&scenario, "old_wednesday");
        let old_wednesday = fixture_date(old_wednesday_check, "date");
        assert_eq!(
            old_wednesday.weekday(),
            fixture_weekday(old_wednesday_check)
        );
        assert_eq!(
            is_checkpoint_date(old_wednesday, today, false),
            fixture_bool(
                old_wednesday_check,
                "expected_checkpoint_without_transaction"
            )
        );
        assert_eq!(
            is_checkpoint_date(old_wednesday, today, true),
            fixture_bool(old_wednesday_check, "expected_checkpoint_with_transaction")
        );

        // 2. Month boundaries (first and last day)
        let may_first_check = fixture_check(&scenario, "may_first");
        let may_first = fixture_date(may_first_check, "date");
        assert_eq!(
            is_checkpoint_date(may_first, today, false),
            fixture_bool(may_first_check, "expected_checkpoint_without_transaction")
        );

        let may_last_check = fixture_check(&scenario, "may_last");
        let may_last = fixture_date(may_last_check, "date");
        assert_eq!(
            is_checkpoint_date(may_last, today, false),
            fixture_bool(may_last_check, "expected_checkpoint_without_transaction")
        );

        let feb_leap_check = fixture_check(&scenario, "feb_leap");
        let feb_leap = fixture_date(feb_leap_check, "date");
        assert_eq!(
            is_checkpoint_date(feb_leap, today, false),
            fixture_bool(feb_leap_check, "expected_checkpoint_without_transaction")
        );

        // 3. Friday older than 3 months
        let old_friday_check = fixture_check(&scenario, "old_friday");
        let old_friday = fixture_date(old_friday_check, "date");
        assert_eq!(old_friday.weekday(), fixture_weekday(old_friday_check));
        assert_eq!(
            is_checkpoint_date(old_friday, today, false),
            fixture_bool(old_friday_check, "expected_checkpoint_without_transaction")
        );

        // 4. Any day in last 90 days
        let recent_tuesday_check = fixture_check(&scenario, "recent_tuesday");
        let recent_tuesday = fixture_date(recent_tuesday_check, "date");
        assert_eq!(
            recent_tuesday.weekday(),
            fixture_weekday(recent_tuesday_check)
        );
        assert_eq!(
            is_checkpoint_date(recent_tuesday, today, false),
            fixture_bool(
                recent_tuesday_check,
                "expected_checkpoint_without_transaction"
            )
        );
    }
}

#[cfg(test)]
mod conformance_proptests {
    use super::*;
    use proptest::prelude::*;

    fn date_from_days(days: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2020, 1, 1).unwrap() + chrono::Duration::days(days)
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

        /// The exact timeline predicates agree with the legacy chrono-based ones
        /// on every date in a four-year window.
        #[test]
        fn proptest_conformance_timeline_predicates(
            date_days in 0_i64..4_000,
            today_days in 0_i64..4_000,
            has_transaction in any::<bool>(),
        ) {
            let date = date_from_days(date_days);
            let today = date_from_days(today_days);
            prop_assert_eq!(
                is_checkpoint_date(date, today, has_transaction),
                is_checkpoint_date_legacy(date, today, has_transaction)
            );
            prop_assert_eq!(is_first_day_of_month(date), is_first_day_of_month_legacy(date));
            prop_assert_eq!(is_last_day_of_month(date), is_last_day_of_month_legacy(date));
        }
    }
}
