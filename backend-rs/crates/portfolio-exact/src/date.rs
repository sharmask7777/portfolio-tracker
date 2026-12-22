//! Civil-date arithmetic and statutory date tables shared by production
//! adapters and formal verification harnesses.
//!
//! Dates are represented as plain calendar components with no timezone or clock
//! dependency. All arithmetic validates the date and uses checked `i128`/`i64`
//! operations so invalid or out-of-range inputs return a
//! [`crate::arithmetic::KernelError`] instead of panicking.

use crate::arithmetic::KernelError;

/// A proleptic Gregorian calendar date without timezone or clock data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CivilDate {
    /// Gregorian calendar year.
    pub year: i32,
    /// Calendar month in the range `1..=12`.
    pub month: u8,
    /// Day of month in the range `1..=days_in_month(year, month)`.
    pub day: u8,
}

/// Statutory advance tax quarter adjusted for the 23-Jul-2024 Budget split.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvanceTaxQuarter {
    /// First statutory installment: April 1 to June 15.
    Q1,
    /// Second installment pre-Budget 2024: June 16 to July 22.
    Q2A,
    /// Second installment post-Budget 2024: July 23 to September 15.
    Q2B,
    /// Third statutory installment: September 16 to December 15.
    Q3,
    /// Fourth statutory installment: December 16 to March 15.
    Q4,
    /// Fifth statutory installment (year-end true-up): March 16 to March 31.
    Q5,
}

impl CivilDate {
    /// Constructs a civil date from raw calendar components.
    #[must_use]
    pub const fn new(year: i32, month: u8, day: u8) -> Self {
        Self { year, month, day }
    }

    /// Returns `true` when the date is a valid Gregorian calendar date.
    #[must_use]
    pub fn is_valid(self) -> bool {
        let Some(max_day) = days_in_month(self.year, self.month) else {
            return false;
        };
        self.day >= 1 && self.day <= max_day
    }
}

/// Returns `true` for Gregorian leap years.
#[must_use]
pub const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Returns the number of days in `year`/`month`, or `None` for invalid months.
#[must_use]
pub const fn days_in_month(year: i32, month: u8) -> Option<u8> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => Some(if is_leap_year(year) { 29 } else { 28 }),
        _ => None,
    }
}

/// Adds calendar `months` to `date`, clamping the day to the last valid day of
/// the target month exactly like `chrono::Months` (`2016-02-29 + 12 months`
/// becomes `2017-02-28`).
///
/// # Errors
///
/// - [`KernelError::OutOfDomain`] when `date` is not a valid calendar date.
/// - [`KernelError::Overflow`] when the target year does not fit in `i32`.
pub fn add_months(date: CivilDate, months: i32) -> Result<CivilDate, KernelError> {
    if !date.is_valid() {
        return Err(KernelError::OutOfDomain);
    }
    let total_months = i64::from(date.year)
        .checked_mul(12)
        .and_then(|value| value.checked_add(i64::from(date.month) - 1))
        .and_then(|value| value.checked_add(i64::from(months)))
        .ok_or(KernelError::Overflow)?;
    let new_year_i64 = total_months.div_euclid(12);
    let new_year = i32::try_from(new_year_i64).map_err(|_| KernelError::Overflow)?;
    let new_month =
        u8::try_from(total_months.rem_euclid(12) + 1).map_err(|_| KernelError::Overflow)?;
    let max_day = days_in_month(new_year, new_month).ok_or(KernelError::OutOfDomain)?;
    let new_day = date.day.min(max_day);
    Ok(CivilDate::new(new_year, new_month, new_day))
}

/// Returns the statutory three-year ELSS lock-in expiry date.
///
/// Adds 36 calendar months using [`add_months`], so a leap-day purchase
/// (`2016-02-29`) matures on `2019-02-28` in the non-leap target year.
///
/// # Errors
///
/// Returns [`KernelError::OutOfDomain`] when `purchase_date` is invalid or
/// [`KernelError::Overflow`] when the target year overflows `i32`.
pub fn elss_lock_in_expiry(purchase_date: CivilDate) -> Result<CivilDate, KernelError> {
    add_months(purchase_date, 36)
}

/// Converts a civil date to a day number relative to the proleptic Gregorian
/// epoch using Howard Hinnant's civil-from-days algorithm.
fn days_from_civil(date: CivilDate) -> Result<i64, KernelError> {
    if !date.is_valid() {
        return Err(KernelError::OutOfDomain);
    }
    let month = i64::from(date.month);
    let year = i64::from(date.year) - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + i64::from(date.day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era
        .checked_mul(146_097)
        .and_then(|value| value.checked_add(day_of_era))
        .and_then(|value| value.checked_sub(719_468))
        .ok_or(KernelError::Overflow)?;
    Ok(days)
}

/// Returns the number of calendar days from `start` to `finish`.
///
/// The result is negative when `finish < start`.
///
/// # Errors
///
/// - [`KernelError::OutOfDomain`] when either date is invalid.
/// - [`KernelError::Overflow`] when the day difference overflows `i64`.
pub fn days_between(start: CivilDate, finish: CivilDate) -> Result<i64, KernelError> {
    let start_days = days_from_civil(start)?;
    let finish_days = days_from_civil(finish)?;
    finish_days
        .checked_sub(start_days)
        .ok_or(KernelError::Overflow)
}

/// Returns the Indian Financial Year start year (`2024` for FY 2024-25)
/// containing `date`.
#[must_use]
pub const fn financial_year_start_year(date: CivilDate) -> i32 {
    if date.month >= 4 {
        date.year
    } else {
        date.year - 1
    }
}

/// Returns the official CBDT Cost Inflation Index for a financial-year start
/// year, if the year is within the published table.
#[must_use]
pub const fn cost_inflation_index(fy_start_year: i32) -> Option<u32> {
    let index = match fy_start_year {
        2001 => 100,
        2002 => 105,
        2003 => 109,
        2004 => 113,
        2005 => 117,
        2006 => 122,
        2007 => 129,
        2008 => 137,
        2009 => 148,
        2010 => 167,
        2011 => 184,
        2012 => 200,
        2013 => 220,
        2014 => 240,
        2015 => 254,
        2016 => 264,
        2017 => 272,
        2018 => 280,
        2019 => 289,
        2020 => 301,
        2021 => 317,
        2022 => 331,
        2023 => 348,
        2024 => 363,
        2025 => 376,
        _ => return None,
    };
    Some(index)
}

/// Resolves the statutory advance-tax quarter for `date`, splitting Q2 into
/// pre-Budget (`Q2A`) and post-Budget (`Q2B`) sub-periods on 2024-07-23.
#[must_use]
pub const fn advance_tax_quarter(date: CivilDate) -> AdvanceTaxQuarter {
    let month = date.month;
    let day = date.day;
    if month == 4 || month == 5 || (month == 6 && day <= 15) {
        AdvanceTaxQuarter::Q1
    } else if (month == 6 && day >= 16) || (month == 7 && day <= 22) {
        AdvanceTaxQuarter::Q2A
    } else if (month == 7 && day >= 23) || month == 8 || (month == 9 && day <= 15) {
        AdvanceTaxQuarter::Q2B
    } else if (month == 9 && day >= 16) || month == 10 || month == 11 || (month == 12 && day <= 15)
    {
        AdvanceTaxQuarter::Q3
    } else if (month == 12 && day >= 16) || month == 1 || month == 2 || (month == 3 && day <= 15) {
        AdvanceTaxQuarter::Q4
    } else {
        AdvanceTaxQuarter::Q5
    }
}
