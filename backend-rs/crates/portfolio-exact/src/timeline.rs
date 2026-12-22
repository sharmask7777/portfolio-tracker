//! Granular timeline checkpoint-policy kernel over civil dates.
//!
//! Mirrors the production worker policy without any clock, timezone, or
//! allocation dependency. A date is a mandatory valuation checkpoint when:
//! 1. a transaction occurred on it;
//! 2. it is the first or last calendar day of its month;
//! 3. it lies in the inclusive `[today - 90 days, today]` recent window; or
//! 4. it is a Friday older than that window.

use crate::arithmetic::KernelError;
use crate::date::{CivilDate, days_in_month};

/// Days in the recent-daily granularity window.
pub const RECENT_WINDOW_DAYS: i64 = 90;

/// Weekday index for Monday (`0`) through Sunday (`6`).
const FRIDAY_INDEX: i128 = 4;

fn days_from_civil(date: CivilDate) -> Result<i64, KernelError> {
    if !date.is_valid() {
        return Err(KernelError::OutOfDomain);
    }
    let month = i128::from(date.month);
    let year = i128::from(date.year) - i128::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + i128::from(date.day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era
        .checked_mul(146_097)
        .and_then(|value| value.checked_add(day_of_era))
        .and_then(|value| value.checked_sub(719_468))
        .ok_or(KernelError::Overflow)?;
    i64::try_from(days).map_err(|_| KernelError::Overflow)
}

fn civil_from_days(days: i64) -> Result<CivilDate, KernelError> {
    let z = i128::from(days) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + i128::from(month <= 2);
    let year = i32::try_from(year).map_err(|_| KernelError::Overflow)?;
    let month = u8::try_from(month).map_err(|_| KernelError::Overflow)?;
    let day = u8::try_from(day).map_err(|_| KernelError::Overflow)?;
    Ok(CivilDate::new(year, month, day))
}

/// Adds `delta` days to `date`, returning `None` when the date is invalid or
/// the result falls outside the representable year range.
fn checked_add_days(date: CivilDate, delta: i64) -> Option<CivilDate> {
    let days = days_from_civil(date).ok()?;
    let shifted = days.checked_add(delta)?;
    civil_from_days(shifted).ok()
}

fn weekday_index(date: CivilDate) -> Option<i128> {
    // 1970-01-01 (day 0) was a Thursday, index 3 when Monday = 0.
    let days = i128::from(days_from_civil(date).ok()?);
    Some((days + 3).rem_euclid(7))
}

/// Returns `true` when `date` is a valid first calendar day of its month.
#[must_use]
pub fn is_first_day_of_month(date: CivilDate) -> bool {
    date.is_valid() && date.day == 1
}

/// Returns `true` when `date` is a valid last calendar day of its month,
/// including leap-year February 29 and non-leap February 28.
#[must_use]
pub fn is_last_day_of_month(date: CivilDate) -> bool {
    if !date.is_valid() {
        return false;
    }
    days_in_month(date.year, date.month) == Some(date.day)
}

/// Determines whether a civil date requires a valuation checkpoint.
///
/// Matches the production timeline policy exactly, including the saturating
/// behaviour when `today - 90 days` falls before the representable date range
/// (in which case `today` becomes the lower window bound). Invalid calendar
/// dates always return `false`.
#[must_use]
pub fn is_checkpoint_date(date: CivilDate, today: CivilDate, has_transaction: bool) -> bool {
    if !date.is_valid() || !today.is_valid() {
        return false;
    }
    if has_transaction {
        return true;
    }
    if is_first_day_of_month(date) || is_last_day_of_month(date) {
        return true;
    }
    let window_start = checked_add_days(today, -RECENT_WINDOW_DAYS).unwrap_or(today);
    if date >= window_start && date <= today {
        return true;
    }
    weekday_index(date) == Some(FRIDAY_INDEX)
}
