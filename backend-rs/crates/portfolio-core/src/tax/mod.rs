pub mod classification;
pub mod constants;
pub mod grandfathering;
pub mod harvesting;
pub mod rules;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::error::PortfolioError;
use thiserror::Error;
use ts_rs::TS;

use crate::holdings::{Transaction, process_fifo_lots};
use crate::types::{AssetType, FolioNumber, Isin, Money, Nav, Pan, Units};
use portfolio_exact::arithmetic::Rate as ExactRate;
use portfolio_exact::date::CivilDate as ExactCivilDate;

pub use classification::TaxClassification;
pub use constants::*;
pub use grandfathering::{calculate_gain, calculate_gain_with_expenses, compute_deemed_cost};
pub use harvesting::{
    FolioHarvestingInput, HarvestingOpportunity, HarvestingSummary, UnrealizedLotGain,
    UnrealizedTaxSummary, compute_unrealized_gains, generate_section_112a_harvest_ticket,
    get_harvesting_opportunities,
};
pub use rules::{
    elss_lock_in_expiry, get_exit_load, get_locked_units, is_elss, is_elss_scheme, is_equity,
    is_lot_locked, parse_exit_load_from_metadata, simulate_sell, simulate_sell_transactions,
    simulate_sell_transactions_with_metadata,
};

/// Converts a decimal value to a fixed-scale integer when the value is exact at
/// that scale and fits in `i128`.
pub(crate) fn decimal_to_scaled(value: Decimal, scale: u32) -> Option<i128> {
    let normalized = value.normalize();
    let value_scale = normalized.scale();
    if value_scale > scale {
        return None;
    }
    let factor = 10_i128.checked_pow(scale - value_scale)?;
    normalized.mantissa().checked_mul(factor)
}

/// Converts a [`Money`] amount to paise (2 decimal places).
pub(crate) fn money_to_paise(value: Money) -> Option<i128> {
    decimal_to_scaled(value.to_decimal(), 2)
}

/// Converts a [`Units`] amount to units scaled by `10^4`.
pub(crate) fn units_to_units4(value: Units) -> Option<i128> {
    decimal_to_scaled(value.to_decimal(), 4)
}

/// Converts a [`Nav`] value to NAV scaled by `10^4`.
pub(crate) fn nav_to_nav4(value: Nav) -> Option<i128> {
    decimal_to_scaled(value.to_decimal(), 4)
}

/// Converts paise back to [`Money`] when representable.
pub(crate) fn paise_to_money(value: i128) -> Option<Money> {
    Decimal::try_from_i128_with_scale(value, 2)
        .ok()
        .map(Money::new)
}

/// Converts units scaled by `10^4` back to [`Units`] when representable.
#[allow(dead_code)] // Kept for symmetric adapter round-trips and invariant tests.
pub(crate) fn units4_to_units(value: i128) -> Option<Units> {
    Decimal::try_from_i128_with_scale(value, 4)
        .ok()
        .map(Units::new)
}

/// Converts NAV scaled by `10^4` back to [`Nav`] when representable.
pub(crate) fn nav4_to_nav(value: i128) -> Option<Nav> {
    Decimal::try_from_i128_with_scale(value, 4)
        .ok()
        .map(Nav::new)
}

/// Greatest common divisor of two non-negative `i128` values.
fn gcd_nonnegative(mut left: i128, mut right: i128) -> i128 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left
}

/// Converts a decimal rate to a reduced exact rational with positive
/// denominator.
pub(crate) fn decimal_to_rate(value: Decimal) -> Option<ExactRate> {
    let normalized = value.normalize();
    let mantissa = normalized.mantissa();
    let denominator = 10_i128.checked_pow(normalized.scale())?;
    let magnitude = if mantissa < 0 {
        mantissa.checked_neg()?
    } else {
        mantissa
    };
    let divisor = gcd_nonnegative(magnitude, denominator);
    if divisor == 0 {
        return None;
    }
    Some(ExactRate {
        numerator: mantissa / divisor,
        denominator: denominator / divisor,
    })
}

/// Converts an exact rational rate to a decimal when the reduced denominator
/// has only factors of two and five and fits Decimal's scale/precision.
pub(crate) fn rate_to_decimal(rate: ExactRate) -> Option<Decimal> {
    if rate.denominator <= 0 {
        return None;
    }
    let mut remaining = rate.denominator;
    let mut twos = 0_u32;
    let mut fives = 0_u32;
    while remaining % 2 == 0 {
        remaining /= 2;
        twos += 1;
    }
    while remaining % 5 == 0 {
        remaining /= 5;
        fives += 1;
    }
    if remaining != 1 {
        return None;
    }
    let scale = twos.max(fives);
    if scale > Decimal::MAX_SCALE {
        return None;
    }
    let factor = 2_i128
        .checked_pow(scale - twos)?
        .checked_mul(5_i128.checked_pow(scale - fives)?)?;
    let scaled = rate.numerator.checked_mul(factor)?;
    Decimal::try_from_i128_with_scale(scaled, scale).ok()
}

/// Converts a `chrono::NaiveDate` to the exact civil-date kernel type.
pub(crate) fn civil_date_from_naive(date: NaiveDate) -> Option<ExactCivilDate> {
    use chrono::Datelike;
    Some(ExactCivilDate {
        year: date.year(),
        month: u8::try_from(date.month()).ok()?,
        day: u8::try_from(date.day()).ok()?,
    })
}

/// Converts an exact civil date back to a `chrono::NaiveDate`.
#[allow(dead_code)] // Kept for symmetric adapter round-trips and invariant tests.
pub(crate) fn naive_date_from_civil(date: ExactCivilDate) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(date.year, u32::from(date.month), u32::from(date.day))
}

/// Indian Income Tax capital gains classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export_to = "TaxType.ts")]
pub enum TaxType {
    /// Short-Term Capital Gains (Section 111A or general STCG).
    Stcg,
    /// Long-Term Capital Gains (Section 112A or Section 112).
    Ltcg,
    /// Gains taxed at normal marginal income tax slab rates (e.g. Section 50AA debt mutual funds).
    Slab,
}

/// Relevant IT Act sections for capital gains under Pre/Post-Budget 2024 rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export_to = "TaxSection.ts")]
pub enum TaxSection {
    /// Section 111A equity STCG at 15% (sales executed prior to 23-Jul-2024).
    Sec111A15,
    /// Section 111A equity STCG at 20% (sales executed on or after 23-Jul-2024).
    Sec111A20,
    /// Section 112A equity LTCG at 10% (sales executed prior to 23-Jul-2024).
    Sec112A10,
    /// Section 112A equity LTCG at 12.5% (sales executed on or after 23-Jul-2024).
    Sec112A12_5,
    /// Finance Act 2023 Section 50AA debt mutual funds taxed at slab rates (purchased on/after 01-Apr-2023).
    Sec50AA,
    /// Section 112 debt LTCG at 12.5% unindexed (purchased before 01-Apr-2023, sold on/after 23-Jul-2024).
    Sec112Debt12_5,
    /// Section 112 debt LTCG at 20% with Cost Inflation Index (CII) indexation (sold prior to 23-Jul-2024).
    Sec112Debt20,
    /// General short-term capital gains or other income taxed at slab rates.
    Slab,
}

impl std::fmt::Display for TaxSection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TaxSection::Sec111A15 => write!(f, "111A (15%)"),
            TaxSection::Sec111A20 => write!(f, "111A (20%)"),
            TaxSection::Sec112A10 => write!(f, "112A (10%)"),
            TaxSection::Sec112A12_5 => write!(f, "112A (12.5%)"),
            TaxSection::Sec50AA => write!(f, "50AA (Slab)"),
            TaxSection::Sec112Debt12_5 => write!(f, "112 Debt (12.5%)"),
            TaxSection::Sec112Debt20 => write!(f, "112 Debt (20% Indexed)"),
            TaxSection::Slab => write!(f, "SLAB"),
        }
    }
}

/// Holding period classification (Short-Term vs Long-Term).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export_to = "HoldingType.ts")]
pub enum HoldingType {
    /// Asset held for less than the statutory long-term threshold.
    ShortTerm,
    /// Asset held for at least the statutory long-term threshold.
    LongTerm,
}

/// Statutory advance tax quarters adjusted for Budget 2024 (23 July 2024).
///
/// In FY 2024-25, Quarter 2 was split into two sub-periods (`Q2a` and `Q2b`) because
/// the Finance Act (No. 2) 2024 changed capital gains tax rates effective July 23, 2024:
/// - `Q1`: April 1 to June 15
/// - `Q2a`: June 16 to July 22 (Pre-Budget 2024 rates apply)
/// - `Q2b`: July 23 to September 15 (Post-Budget 2024 rates apply)
/// - `Q3`: September 16 to December 15
/// - `Q4`: December 16 to March 15
/// - `Q5`: March 16 to March 31
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export_to = "AdvanceTaxQuarter.ts")]
pub enum AdvanceTaxQuarter {
    /// First statutory installment: April 1 to June 15.
    #[serde(rename = "Q1 (01/04 - 15/06)")]
    Q1,
    /// Second installment pre-Budget 2024: June 16 to July 22.
    #[serde(rename = "Q2a (16/06 - 22/07)")]
    Q2A,
    /// Second installment post-Budget 2024: July 23 to September 15.
    #[serde(rename = "Q2b (23/07 - 15/09)")]
    Q2B,
    /// Third statutory installment: September 16 to December 15.
    #[serde(rename = "Q3 (16/09 - 15/12)")]
    Q3,
    /// Fourth statutory installment: December 16 to March 15.
    #[serde(rename = "Q4 (16/12 - 15/03)")]
    Q4,
    /// Fifth statutory installment (year-end true-up): March 16 to March 31.
    #[serde(rename = "Q5 (16/03 - 31/03)")]
    Q5,
}

impl AdvanceTaxQuarter {
    /// Returns the human-readable string representation of the advance tax quarter.
    pub fn as_str(&self) -> &'static str {
        match self {
            AdvanceTaxQuarter::Q1 => "Q1 (01/04 - 15/06)",
            AdvanceTaxQuarter::Q2A => "Q2a (16/06 - 22/07)",
            AdvanceTaxQuarter::Q2B => "Q2b (23/07 - 15/09)",
            AdvanceTaxQuarter::Q3 => "Q3 (16/09 - 15/12)",
            AdvanceTaxQuarter::Q4 => "Q4 (16/12 - 15/03)",
            AdvanceTaxQuarter::Q5 => "Q5 (16/03 - 31/03)",
        }
    }

    /// Resolves an advance tax quarter from a transaction date.
    ///
    /// Delegates to the exact civil-date kernel when in domain; falls back to
    /// the legacy calendar implementation for out-of-domain dates.
    pub fn from_date(date: NaiveDate) -> Self {
        if let Some(exact_date) = civil_date_from_naive(date) {
            return match portfolio_exact::date::advance_tax_quarter(exact_date) {
                portfolio_exact::date::AdvanceTaxQuarter::Q1 => AdvanceTaxQuarter::Q1,
                portfolio_exact::date::AdvanceTaxQuarter::Q2A => AdvanceTaxQuarter::Q2A,
                portfolio_exact::date::AdvanceTaxQuarter::Q2B => AdvanceTaxQuarter::Q2B,
                portfolio_exact::date::AdvanceTaxQuarter::Q3 => AdvanceTaxQuarter::Q3,
                portfolio_exact::date::AdvanceTaxQuarter::Q4 => AdvanceTaxQuarter::Q4,
                portfolio_exact::date::AdvanceTaxQuarter::Q5 => AdvanceTaxQuarter::Q5,
            };
        }
        Self::from_date_legacy(date)
    }

    /// Legacy calendar fallback for advance tax quarter resolution.
    fn from_date_legacy(date: NaiveDate) -> Self {
        use chrono::Datelike;
        let month = date.month();
        let day = date.day();

        if (month == 4) || (month == 5) || (month == 6 && day <= 15) {
            AdvanceTaxQuarter::Q1
        } else if (month == 6 && day >= 16) || (month == 7 && day <= 22) {
            AdvanceTaxQuarter::Q2A
        } else if (month == 7 && day >= 23) || (month == 8) || (month == 9 && day <= 15) {
            AdvanceTaxQuarter::Q2B
        } else if (month == 9 && day >= 16)
            || (month == 10)
            || (month == 11)
            || (month == 12 && day <= 15)
        {
            AdvanceTaxQuarter::Q3
        } else if (month == 12 && day >= 16)
            || (month == 1)
            || (month == 2)
            || (month == 3 && day <= 15)
        {
            AdvanceTaxQuarter::Q4
        } else {
            AdvanceTaxQuarter::Q5
        }
    }
}

impl std::fmt::Display for AdvanceTaxQuarter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Serializes and deserializes [`Money`] as a JSON number (`f64`) so API contracts match
/// `#[ts(type = "number")]` and prevent JavaScript string concatenation / `NaN` in Table F views.
mod money_float {
    use crate::Money;
    use serde::{Deserialize, Deserializer, Serializer};

    /// Serializes a [`Money`] value as a JSON floating-point number.
    pub(super) fn serialize<S>(val: &Money, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        rust_decimal::serde::float::serialize(val.as_decimal(), serializer)
    }

    /// Deserializes a [`Money`] value from either a JSON number or numeric string.
    pub(super) fn deserialize<'de, D>(deserializer: D) -> Result<Money, D::Error>
    where
        D: Deserializer<'de>,
    {
        Money::deserialize(deserializer)
    }
}

/// Serializes and deserializes `HashMap<String, Money>` values as JSON numbers (`f64`)
/// using `rust_decimal::serde::float` to propagate conversion errors strictly.
mod money_map_float {
    use crate::Money;
    use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::SerializeMap};
    use std::collections::HashMap;

    struct MoneyFloat<'a>(&'a Money);

    impl Serialize for MoneyFloat<'_> {
        fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            rust_decimal::serde::float::serialize(self.0.as_decimal(), serializer)
        }
    }

    /// Serializes a map of [`Money`] values as JSON floating-point numbers.
    pub(super) fn serialize<S>(
        map: &HashMap<String, Money>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut ser_map = serializer.serialize_map(Some(map.len()))?;
        for (quarter_key, amount) in map {
            ser_map.serialize_entry(quarter_key, &MoneyFloat(amount))?;
        }
        ser_map.end()
    }

    /// Deserializes a map of [`Money`] values from JSON numbers or numeric strings.
    pub(super) fn deserialize<'de, D>(deserializer: D) -> Result<HashMap<String, Money>, D::Error>
    where
        D: Deserializer<'de>,
    {
        HashMap::<String, Money>::deserialize(deserializer)
    }
}

/// Data for a single quarter in Schedule CG Table F.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TableFQuarterData {
    /// Section 111A STCG realized at 15%.
    #[serde(with = "money_float")]
    pub stcg15: Money,
    /// Section 111A STCG realized at 20%.
    #[serde(with = "money_float")]
    pub stcg20: Money,
    /// Section 112A LTCG realized at 10%.
    #[serde(with = "money_float")]
    pub ltcg10: Money,
    /// Section 112A LTCG realized at 12.5%.
    #[serde(rename = "ltcg12_5", with = "money_float")]
    pub ltcg12_5: Money,
    /// Section 112 debt LTCG realized at 12.5% unindexed.
    #[serde(rename = "debtLtcg12_5", with = "money_float")]
    pub debt_ltcg12_5: Money,
    /// Section 112 debt LTCG realized at 20% indexed.
    #[serde(with = "money_float")]
    pub debt_ltcg20: Money,
    /// Short-term debt gains taxed at slab rates (Section 50AA).
    #[serde(with = "money_float")]
    pub slab: Money,
    /// Total net capital gain accrued in this quarter.
    #[serde(with = "money_float")]
    pub total_gain: Money,
    /// Base tax liability before health and education cess.
    #[serde(with = "money_float")]
    pub tax_before_cess: Money,
    /// 4% Health and Education Cess.
    #[serde(with = "money_float")]
    pub cess: Money,
    /// Total estimated advance tax due for this quarter.
    #[serde(with = "money_float")]
    pub estimated_tax: Money,
}

/// Schedule CG Table F: Advance Tax Accrual Matrix across the statutory quarters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AdvanceTaxAccrualMatrix {
    /// Detailed quarterly accruals mapped by quarter key (e.g. "Q1 (01/04 - 15/06)").
    pub quarters: std::collections::HashMap<String, TableFQuarterData>,
    /// Per-quarter estimated advance tax total (gross pre-exemption) mapped by quarter key.
    #[serde(with = "money_map_float")]
    pub quarter_totals: std::collections::HashMap<String, Money>,
    /// Cumulative tax accrued up to and including each quarter.
    #[serde(default)]
    pub cumulative_quarter_totals: std::collections::HashMap<String, Money>,
    /// Statutory Section 211 cumulative advance tax installment dues (15% / 45% / 75% / 100%).
    #[serde(default)]
    pub statutory_installments: std::collections::HashMap<String, Money>,
}

/// Summary metrics for a specific statutory tax section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionTotalData {
    /// Statutory section label (e.g. "112A (12.5%)").
    pub section: String,
    /// Total full value of consideration received on sale of assets.
    #[serde(with = "money_float")]
    pub gross_consideration: Money,
    /// Original cost of acquisition before any deemed cost adjustment.
    #[serde(with = "money_float")]
    pub cost_of_acquisition: Money,
    /// Statutory cost of acquisition (adjusted for Section 55(2)(ac) grandfathering).
    #[serde(with = "money_float")]
    pub deemed_cost_of_acquisition: Money,
    /// Allowable expenditure wholly and exclusively incurred in connection with transfer.
    #[serde(with = "money_float")]
    pub transfer_expenses: Money,
    /// Net capital gain or loss under this section.
    #[serde(with = "money_float")]
    pub total_gain: Money,
    /// Applicable nominal statutory tax rate.
    #[serde(with = "rust_decimal::serde::float")]
    pub tax_rate: Decimal,
    /// Base tax liability before cess.
    #[serde(with = "money_float")]
    pub tax_before_cess: Money,
    /// 4% Health and Education Cess.
    #[serde(with = "money_float")]
    pub cess: Money,
    /// Total tax liability under this section.
    #[serde(with = "money_float")]
    pub total_tax: Money,
}

/// Mapping of statutory section keys (e.g. "112A_LTCG") to their aggregated tax computation totals.
pub type SectionTotalsMap = std::collections::HashMap<String, SectionTotalData>;

/// An active or historical purchase lot tracked for FIFO matching.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuyLot {
    /// Date when units were purchased.
    pub date: NaiveDate,
    /// Current unsold units remaining in the lot.
    pub units: Units,
    /// Acquisition NAV per unit.
    pub nav: Nav,
    /// Total acquisition cost of remaining units.
    pub amount: Money,
    /// Original units originally purchased in this lot.
    pub original_units: Units,
    /// ISIN of the security.
    pub isin: Option<Isin>,
    /// Whether this lot represents bonus shares (zero cost of acquisition).
    pub is_bonus: bool,
    /// Whether this is a synthetic anchor lot (representing opening balance).
    pub is_anchor: bool,
}

impl BuyLot {
    /// Constructs a new [`BuyLot`].
    pub fn new(date: NaiveDate, units: Units, nav: Nav, amount: Money) -> Self {
        Self {
            date,
            units,
            nav,
            amount,
            original_units: units,
            isin: None,
            is_bonus: false,
            is_anchor: false,
        }
    }

    /// Builder method attaching an ISIN to the lot.
    pub fn with_isin(mut self, isin: Isin) -> Self {
        self.isin = Some(isin);
        self
    }

    /// Builder method marking the lot as bonus units (zero cost basis).
    pub fn with_bonus(mut self, is_bonus: bool) -> Self {
        self.is_bonus = is_bonus;
        self
    }

    /// Builder method marking the lot as an anchor lot.
    pub fn with_anchor(mut self, is_anchor: bool) -> Self {
        self.is_anchor = is_anchor;
        self
    }
}

/// Detailed calculation for a single realized gain matching a redemption to a buy lot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "RealizedGain.ts", rename_all = "camelCase")]
pub struct RealizedGain {
    /// Asset or mutual fund scheme name.
    pub asset_name: String,
    /// Account folio number.
    pub folio_number: Option<FolioNumber>,
    /// ISIN of the underlying security.
    pub isin: Option<Isin>,
    /// Permanent Account Number (PAN) of the folio owner.
    pub pan: Option<Pan>,
    /// Asset class (e.g. "Equity", "Debt", "Fixed Deposit").
    pub asset_class: String,
    /// Statutory section under which gain is taxed (e.g. Sec112A12_5, Sec111A20).
    pub section: TaxSection,
    /// Acquisition date of the matched buy lot.
    pub buy_date: NaiveDate,
    /// Date when units were redeemed or sold.
    pub sell_date: NaiveDate,
    /// Number of calendar days held.
    #[ts(type = "number")]
    pub holding_period_days: i64,
    /// Short-Term vs Long-Term classification.
    pub holding_type: HoldingType,
    /// Number of units redeemed.
    pub units: Units,
    /// Original purchase NAV per unit.
    pub buy_nav: Nav,
    /// Redemption NAV per unit.
    pub sell_nav: Nav,
    /// Gross proceeds received on sale (`units * sell_nav`).
    pub gross_consideration: Money,
    /// Historical cost of acquisition (`units * buy_nav`).
    pub cost_of_acquisition: Money,
    /// Fair Market Value per unit as of 31-Jan-2018 (Section 55(2)(ac)).
    pub fmv_as_of_jan31_2018: Nav,
    /// Total FMV as of 31-Jan-2018 (`units * fmv`).
    pub total_fmv_jan31_2018: Money,
    /// Deemed statutory cost of acquisition under Section 55(2)(ac).
    pub deemed_cost_of_acquisition: Money,
    /// Transfer expenses or exit load deducted from proceeds.
    pub transfer_expenses: Money,
    /// Realized capital gain or loss (`gross_consideration - deemed_cost - expenses`).
    pub gain: Money,
    /// Tax treatment category (Ltcg, Stcg, Slab).
    pub tax_type: TaxType,
    /// Nominal statutory tax rate applied to positive gains.
    #[ts(type = "number")]
    pub tax_rate: Decimal,
    /// Tax liability prior to 4% cess.
    pub tax_before_cess: Money,
    /// 4% Health and Education Cess.
    pub cess: Money,
    /// Total estimated statutory tax liability.
    pub estimated_tax: Money,
    /// Whether Section 55(2)(ac) grandfathering was applied.
    pub is_grandfathered: bool,
    /// Descriptive description of grandfathering status.
    pub grandfathered_status: String,
    /// Advance tax quarter in which the redemption occurred.
    pub advance_tax_quarter: Option<AdvanceTaxQuarter>,
}

/// Tax summary for a category (realized or unrealized).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaxCategorySummary {
    /// Total short-term capital gains across lots.
    pub stcg: Money,
    /// Total long-term capital gains across lots.
    pub ltcg: Money,
    /// Total gains subject to slab rates (e.g. Section 50AA debt funds).
    pub slab: Money,
    /// Total gross gain across all categories (`stcg + ltcg + slab`).
    pub total: Money,
    /// Net taxable STCG after Section 70 loss set-offs.
    pub taxable_stcg: Money,
    /// Net taxable LTCG after Section 70 loss set-offs.
    pub taxable_ltcg: Money,
    /// Net taxable slab gain after Section 70 loss set-offs.
    #[serde(default)]
    pub taxable_slab: Money,
    /// Individual lot redemption details.
    pub details: Vec<RealizedGain>,
}

/// Overall portfolio tax summary separating realized from unrealized gains.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaxPortfolioSummary {
    /// Whether any transactions depend on synthetic opening balances.
    pub has_synthetic_anchors: bool,
    /// Summary of realized capital gains from historical sales/redemptions.
    pub realized: TaxCategorySummary,
    /// Summary of unrealized capital gains on active unsold holdings.
    pub unrealized: TaxCategorySummary,
    /// Advance tax accrual matrix matching Schedule CG Table F.
    pub table_f: Option<AdvanceTaxAccrualMatrix>,
    /// Totals broken down by statutory section matching ITR-2/ITR-3.
    pub section_totals: Option<SectionTotalsMap>,
}

/// Invariant validation errors for statutory ITR capital gains reports.
#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum TaxInvariantError {
    /// Quarterly sum in Table F does not match total net realized capital gains.
    #[error(
        "Quarterly accrued gains mismatch: sum of Table F quarters is {quarterly_sum}, but net realized gain is {net_realized}"
    )]
    QuarterlyMismatch {
        /// Sum of gains across all 5 quarters in Table F.
        quarterly_sum: Money,
        /// Actual net realized capital gains across the fiscal year.
        net_realized: Money,
    },

    /// Claimed LTCG exemption under Section 112A exceeds statutory ceiling.
    #[error(
        "Exempt LTCG under Section 112A exceeds statutory limit: claimed {claimed}, limit {limit}"
    )]
    ExemptionExceedsLimit {
        /// Claimed exempt capital gains amount.
        claimed: Money,
        /// Maximum statutory exemption limit (e.g., ₹1,25,000 for FY24-25).
        limit: Money,
    },

    /// Claimed exemption amount is negative.
    #[error("Exempt LTCG under Section 112A cannot be negative: claimed {claimed}")]
    NegativeExemption {
        /// Invalid negative exemption value.
        claimed: Money,
    },

    /// Taxable capital gain is negative after loss set-offs (must be non-negative).
    #[error("Taxable gain cannot be negative after set-off: {taxable_gain}")]
    NegativeTaxableGain {
        /// Invalid negative taxable gain.
        taxable_gain: Money,
    },

    /// Schedule CG report is missing Table F quarterly breakdown matrix.
    #[error("Missing Table F advance tax matrix")]
    MissingTableF,

    /// Financial year string is invalid or unparseable.
    #[error("Invalid financial year format: {financial_year}")]
    InvalidFinancialYear {
        /// The invalid financial year string.
        financial_year: String,
    },

    /// Internal symmetry violation within a Table F quarter.
    #[error("Table F internal symmetry violation in {quarter}: {detail}")]
    TableFInternalMismatch {
        /// Quarter key.
        quarter: String,
        /// Description of the mismatch.
        detail: String,
    },

    /// Statutory rate or Section 55(2)(ac) deemed cost invariant violation.
    #[error("Statutory rate or deemed cost violation: {detail}")]
    SectionRateOrCostViolation {
        /// Description of the violation.
        detail: String,
    },

    /// Section 70 capital loss set-off reconciliation mismatch.
    #[error("Section 70 loss set-off mismatch: {detail}")]
    LossSetOffMismatch {
        /// Description of the mismatch.
        detail: String,
    },

    /// Realized gain sell_date falls outside the report's financial year.
    #[error("Realized gain sell_date {sell_date} is outside financial year {financial_year}")]
    OutOfFinancialYear {
        /// The out-of-range sell date.
        sell_date: NaiveDate,
        /// The report's financial year.
        financial_year: String,
    },
}

/// Complete capital gains tax report for statutory filing (ITR Schedule CG).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaxReport {
    /// Financial Year covered by this report (e.g. "2024-25").
    pub financial_year: String,
    /// Assessment Year corresponding to the financial year (e.g. "2025-26").
    pub assessment_year: Option<String>,
    /// Full legal name of the taxpayer / assessee.
    pub assessee_name: Option<String>,
    /// Permanent Account Number (PAN) of the taxpayer.
    pub pan: Option<Pan>,
    /// Comprehensive summary of realized and unrealized tax liabilities.
    pub summary: TaxPortfolioSummary,
    /// Total Section 112A exempt long-term capital gains claimed (capped by statutory limits).
    pub exempt_ltcg_112a: Money,
}

impl TaxReport {
    /// Constructs a new [`TaxReport`].
    pub fn new(
        financial_year: impl Into<String>,
        summary: TaxPortfolioSummary,
        exempt_ltcg_112a: Money,
    ) -> Self {
        Self {
            financial_year: financial_year.into(),
            assessment_year: None,
            assessee_name: None,
            pan: None,
            summary,
            exempt_ltcg_112a,
        }
    }

    /// Builder method attaching a PAN to the tax report.
    pub fn with_pan(mut self, pan: Pan) -> Self {
        self.pan = Some(pan);
        self
    }

    /// Builder method attaching the assessee name to the tax report.
    pub fn with_assessee_name(mut self, name: impl Into<String>) -> Self {
        self.assessee_name = Some(name.into());
        self
    }

    /// Builder method attaching the assessment year to the tax report.
    pub fn with_assessment_year(mut self, ay: impl Into<String>) -> Self {
        self.assessment_year = Some(ay.into());
        self
    }
}

/// Parses a `"YYYY-YY"` or `"YYYY-YYYY"` financial year string into `(start_year, start_date, end_date)`.
fn parse_financial_year_bounds(
    financial_year: &str,
) -> Result<(i32, NaiveDate, NaiveDate), PortfolioError> {
    let start_year = financial_year
        .split('-')
        .next()
        .and_then(|s| s.trim().parse::<i32>().ok())
        .filter(|&y| (1900..=2200).contains(&y))
        .ok_or_else(|| PortfolioError::InvalidTransaction {
            reason: format!("Invalid financial year: '{financial_year}'"),
        })?;
    let start_date = NaiveDate::from_ymd_opt(start_year, 4, 1).ok_or_else(|| {
        PortfolioError::InvalidTransaction {
            reason: format!("Invalid FY start date for '{financial_year}'"),
        }
    })?;
    let end_date = NaiveDate::from_ymd_opt(start_year + 1, 3, 31).ok_or_else(|| {
        PortfolioError::InvalidTransaction {
            reason: format!("Invalid FY end date for '{financial_year}'"),
        }
    })?;
    Ok((start_year, start_date, end_date))
}

/// Returns the Section 112A statutory LTCG exemption limit for a given Financial Year.
///
/// Returns `Err(PortfolioError::InvalidTransaction)` if `financial_year` cannot be parsed.
pub fn get_112a_statutory_limit(financial_year: &str) -> Result<Money, PortfolioError> {
    let (start_year, _, _) = parse_financial_year_bounds(financial_year)?;
    if start_year >= 2024 {
        Ok(ltcg_exemption_limit_budget_2024())
    } else {
        Ok(ltcg_exemption_limit_pre_budget_2024())
    }
}

/// Verifies statutory ITR capital gains invariants before report generation/export:
/// 1. Sum of quarterly accrued gains across Table F equals net realized gains.
/// 2. Table F internal symmetry (`total_gain`, `tax_before_cess + cess == estimated_tax`, and `quarter_totals`).
/// 3. Exempt LTCG under Sec 112A is non-negative, <= statutory limit, and <= eligible 112A LTCG.
/// 4. Taxable gain cannot be negative after set-off and reconciles with Section 70 loss set-off.
/// 5. Statutory rate & Section 55(2)(ac) deemed cost bounds (`deemed_cost >= actual_cost`).
/// 6. Every detail `sell_date` falls within `report.financial_year`.
pub fn verify_itr_invariants(report: &TaxReport) -> Result<(), TaxInvariantError> {
    if let Some(result) = verify_itr_invariants_exact(report) {
        return result;
    }
    verify_itr_invariants_legacy(report)
}

/// Validates ITR invariants using exact kernels when all report values fit the
/// kernel domain. Returns `None` to signal fallback to the legacy path,
/// `Some(Ok(()))` when every quarter passes, and `Some(Err(_))` on a violation.
fn check_table_f_quarters_numeric(
    table_f: &AdvanceTaxAccrualMatrix,
) -> Option<Result<(), TaxInvariantError>> {
    for (q_key, q_data) in &table_f.quarters {
        let buckets = [
            q_data.stcg15,
            q_data.stcg20,
            q_data.ltcg10,
            q_data.ltcg12_5,
            q_data.debt_ltcg12_5,
            q_data.debt_ltcg20,
            q_data.slab,
        ];
        let mut bucket_sum: i128 = 0;
        for bucket in buckets {
            let paise = money_to_paise(bucket)?;
            bucket_sum = bucket_sum.checked_add(paise)?;
        }
        let quarter_total = match table_f.quarter_totals.get(q_key) {
            Some(value) => Some(money_to_paise(*value)?),
            None => None,
        };
        let numeric = portfolio_exact::tax::TableFQuarterNumeric {
            bucket_sum,
            total_gain: money_to_paise(q_data.total_gain)?,
            tax_before_cess: money_to_paise(q_data.tax_before_cess)?,
            cess: money_to_paise(q_data.cess)?,
            estimated_tax: money_to_paise(q_data.estimated_tax)?,
            quarter_total,
        };
        if let Err(violation) = portfolio_exact::tax::check_table_f_quarter(&numeric) {
            let detail = match violation.kind {
                portfolio_exact::tax::ItrInvariantErrorKind::TableFBucketMismatch => format!(
                    "bucket sum {} != total_gain {}",
                    paise_to_money(violation.value)?,
                    paise_to_money(violation.related)?
                ),
                portfolio_exact::tax::ItrInvariantErrorKind::TableFTaxMismatch => format!(
                    "tax_before_cess ({}) + cess ({}) != estimated_tax ({})",
                    q_data.tax_before_cess, q_data.cess, q_data.estimated_tax
                ),
                portfolio_exact::tax::ItrInvariantErrorKind::TableFQuarterTotalMismatch => format!(
                    "quarter_totals ({}) != estimated_tax ({})",
                    paise_to_money(violation.value)?,
                    paise_to_money(violation.related)?
                ),
                _ => "exact Table F arithmetic overflow".to_string(),
            };
            return Some(Err(TaxInvariantError::TableFInternalMismatch {
                quarter: q_key.clone(),
                detail,
            }));
        }
    }
    Some(Ok(()))
}

fn build_itr_exact_input(
    report: &TaxReport,
    start_year: i32,
) -> Option<portfolio_exact::tax::ItrInvariantInput> {
    let table_f = report.summary.table_f.as_ref()?;
    let mut quarterly_sum_paise: i128 = 0;
    for q in table_f.quarters.values() {
        let paise = money_to_paise(q.total_gain)?;
        quarterly_sum_paise = quarterly_sum_paise.checked_add(paise)?;
    }
    let eligible = if report.summary.realized.details.is_empty() {
        None
    } else {
        let mut eligible_paise: i128 = 0;
        for d in &report.summary.realized.details {
            if matches!(d.section, TaxSection::Sec112A10 | TaxSection::Sec112A12_5)
                && d.gain.is_positive()
            {
                let paise = money_to_paise(d.gain)?;
                eligible_paise = eligible_paise.checked_add(paise)?;
            }
        }
        Some(eligible_paise)
    };
    let realized = &report.summary.realized;
    Some(portfolio_exact::tax::ItrInvariantInput {
        financial_year_start: start_year,
        quarterly_gain_sum: quarterly_sum_paise,
        net_realized: money_to_paise(realized.total)?,
        exempt_ltcg_112a: money_to_paise(report.exempt_ltcg_112a)?,
        eligible_ltcg_112a: eligible,
        taxable_stcg: money_to_paise(realized.taxable_stcg)?,
        taxable_ltcg: money_to_paise(realized.taxable_ltcg)?,
        taxable_slab: money_to_paise(realized.taxable_slab)?,
        realized_stcg: money_to_paise(realized.stcg)?,
        realized_ltcg: money_to_paise(realized.ltcg)?,
        realized_slab: money_to_paise(realized.slab)?,
    })
}

fn map_itr_exact_violation(
    violation: portfolio_exact::tax::ItrViolation,
    input: &portfolio_exact::tax::ItrInvariantInput,
    realized: &TaxCategorySummary,
) -> Option<TaxInvariantError> {
    let kind = violation.kind;
    let error = match kind {
        portfolio_exact::tax::ItrInvariantErrorKind::QuarterlyMismatch => {
            TaxInvariantError::QuarterlyMismatch {
                quarterly_sum: paise_to_money(violation.value)?,
                net_realized: paise_to_money(violation.related)?,
            }
        }
        portfolio_exact::tax::ItrInvariantErrorKind::NegativeExemption => {
            TaxInvariantError::NegativeExemption {
                claimed: paise_to_money(violation.value)?,
            }
        }
        portfolio_exact::tax::ItrInvariantErrorKind::ExemptionExceedsLimit => {
            TaxInvariantError::ExemptionExceedsLimit {
                claimed: paise_to_money(violation.value)?,
                limit: paise_to_money(violation.related)?,
            }
        }
        portfolio_exact::tax::ItrInvariantErrorKind::NegativeTaxableGain => {
            TaxInvariantError::NegativeTaxableGain {
                taxable_gain: paise_to_money(violation.value)?,
            }
        }
        portfolio_exact::tax::ItrInvariantErrorKind::LossSetOffMismatch => {
            let (expected_stcg, expected_ltcg, expected_slab) =
                portfolio_exact::tax::apply_capital_loss_set_off_with_slab(
                    input.realized_stcg,
                    input.realized_ltcg,
                    input.realized_slab,
                )
                .ok()?;
            let expected_stcg = paise_to_money(expected_stcg)?;
            let expected_ltcg = paise_to_money(expected_ltcg)?;
            let expected_slab = paise_to_money(expected_slab)?;
            TaxInvariantError::LossSetOffMismatch {
                detail: format!(
                    "expected ({expected_stcg}, {expected_ltcg}, {expected_slab}), got ({}, {}, {})",
                    realized.taxable_stcg, realized.taxable_ltcg, realized.taxable_slab
                ),
            }
        }
        portfolio_exact::tax::ItrInvariantErrorKind::ArithmeticOverflow => return None,
        other => TaxInvariantError::SectionRateOrCostViolation {
            detail: format!("unexpected numeric ITR invariant violation: {other:?}"),
        },
    };
    Some(error)
}

fn check_itr_detail_invariants(
    report: &TaxReport,
    fy_start: NaiveDate,
    fy_end: NaiveDate,
) -> Result<(), TaxInvariantError> {
    for d in &report.summary.realized.details {
        if d.sell_date < fy_start || d.sell_date > fy_end {
            return Err(TaxInvariantError::OutOfFinancialYear {
                sell_date: d.sell_date,
                financial_year: report.financial_year.clone(),
            });
        }
        if d.is_grandfathered
            && matches!(d.section, TaxSection::Sec112A10 | TaxSection::Sec112A12_5)
            && d.deemed_cost_of_acquisition < d.cost_of_acquisition
        {
            return Err(TaxInvariantError::SectionRateOrCostViolation {
                detail: format!(
                    "Sec 55(2)(ac) deemed_cost ({}) < actual_cost ({})",
                    d.deemed_cost_of_acquisition, d.cost_of_acquisition
                ),
            });
        }
        let expected_rate = match d.section {
            TaxSection::Sec111A15 => Some(RATE_EQUITY_STCG_PRE_BUDGET),
            TaxSection::Sec111A20 => Some(RATE_EQUITY_STCG_POST_BUDGET),
            TaxSection::Sec112A10 => Some(RATE_EQUITY_LTCG_PRE_BUDGET),
            TaxSection::Sec112A12_5 => Some(RATE_EQUITY_LTCG_POST_BUDGET),
            TaxSection::Sec112Debt12_5 => Some(RATE_DEBT_LTCG_POST_BUDGET),
            TaxSection::Sec112Debt20 => Some(RATE_DEBT_LTCG_PRE_BUDGET),
            TaxSection::Sec50AA | TaxSection::Slab => None,
        };
        if let Some(rate) = expected_rate
            && d.tax_rate != rate
        {
            return Err(TaxInvariantError::SectionRateOrCostViolation {
                detail: format!(
                    "section {:?} expected rate {rate}, got {}",
                    d.section, d.tax_rate
                ),
            });
        }
    }
    Ok(())
}

fn verify_itr_invariants_exact(report: &TaxReport) -> Option<Result<(), TaxInvariantError>> {
    let Ok((start_year, fy_start, fy_end)) = parse_financial_year_bounds(&report.financial_year)
    else {
        return Some(Err(TaxInvariantError::InvalidFinancialYear {
            financial_year: report.financial_year.clone(),
        }));
    };
    let Some(table_f) = report.summary.table_f.as_ref() else {
        return Some(Err(TaxInvariantError::MissingTableF));
    };
    let mut quarterly_sum_paise: i128 = 0;
    for q in table_f.quarters.values() {
        let paise = money_to_paise(q.total_gain)?;
        quarterly_sum_paise = quarterly_sum_paise.checked_add(paise)?;
    }
    let net_realized_paise = money_to_paise(report.summary.realized.total)?;
    if let Err(violation) =
        portfolio_exact::tax::itr::check_quarterly_sum(quarterly_sum_paise, net_realized_paise)
    {
        return Some(Err(TaxInvariantError::QuarterlyMismatch {
            quarterly_sum: paise_to_money(violation.value)?,
            net_realized: paise_to_money(violation.related)?,
        }));
    }
    match check_table_f_quarters_numeric(table_f) {
        Some(Ok(())) => {}
        Some(Err(error)) => return Some(Err(error)),
        None => return None,
    }
    let input = build_itr_exact_input(report, start_year)?;
    if let Err(violation) = portfolio_exact::tax::check_itr_invariants(&input) {
        let error = map_itr_exact_violation(violation, &input, &report.summary.realized)?;
        return Some(Err(error));
    }
    Some(check_itr_detail_invariants(report, fy_start, fy_end))
}

/// Legacy decimal ITR invariant gate retained as an out-of-domain fallback.
fn verify_itr_invariants_legacy(report: &TaxReport) -> Result<(), TaxInvariantError> {
    let (_, fy_start, fy_end) =
        parse_financial_year_bounds(&report.financial_year).map_err(|_| {
            TaxInvariantError::InvalidFinancialYear {
                financial_year: report.financial_year.clone(),
            }
        })?;

    let table_f = report
        .summary
        .table_f
        .as_ref()
        .ok_or(TaxInvariantError::MissingTableF)?;

    let quarterly_sum: Money = table_f.quarters.values().map(|q| q.total_gain).sum();
    let net_realized = report.summary.realized.total;

    if quarterly_sum != net_realized {
        return Err(TaxInvariantError::QuarterlyMismatch {
            quarterly_sum,
            net_realized,
        });
    }

    for (q_key, q_data) in &table_f.quarters {
        let sum_buckets = q_data.stcg15
            + q_data.stcg20
            + q_data.ltcg10
            + q_data.ltcg12_5
            + q_data.debt_ltcg12_5
            + q_data.debt_ltcg20
            + q_data.slab;
        if sum_buckets != q_data.total_gain {
            return Err(TaxInvariantError::TableFInternalMismatch {
                quarter: q_key.clone(),
                detail: format!(
                    "bucket sum {sum_buckets} != total_gain {}",
                    q_data.total_gain
                ),
            });
        }
        if q_data.tax_before_cess + q_data.cess != q_data.estimated_tax {
            return Err(TaxInvariantError::TableFInternalMismatch {
                quarter: q_key.clone(),
                detail: format!(
                    "tax_before_cess ({}) + cess ({}) != estimated_tax ({})",
                    q_data.tax_before_cess, q_data.cess, q_data.estimated_tax
                ),
            });
        }
        if let Some(&q_total) = table_f.quarter_totals.get(q_key)
            && q_total != q_data.estimated_tax
        {
            return Err(TaxInvariantError::TableFInternalMismatch {
                quarter: q_key.clone(),
                detail: format!(
                    "quarter_totals ({q_total}) != estimated_tax ({})",
                    q_data.estimated_tax
                ),
            });
        }
    }

    if report.exempt_ltcg_112a.is_negative() {
        return Err(TaxInvariantError::NegativeExemption {
            claimed: report.exempt_ltcg_112a,
        });
    }

    let limit = get_112a_statutory_limit(&report.financial_year).map_err(|_| {
        TaxInvariantError::InvalidFinancialYear {
            financial_year: report.financial_year.clone(),
        }
    })?;
    if report.exempt_ltcg_112a > limit {
        return Err(TaxInvariantError::ExemptionExceedsLimit {
            claimed: report.exempt_ltcg_112a,
            limit,
        });
    }

    if !report.summary.realized.details.is_empty() {
        let eligible_112a_ltcg: Money = report
            .summary
            .realized
            .details
            .iter()
            .filter(|d| matches!(d.section, TaxSection::Sec112A10 | TaxSection::Sec112A12_5))
            .map(|d| d.gain)
            .filter(Money::is_positive)
            .sum();
        if report.exempt_ltcg_112a > eligible_112a_ltcg {
            return Err(TaxInvariantError::ExemptionExceedsLimit {
                claimed: report.exempt_ltcg_112a,
                limit: eligible_112a_ltcg,
            });
        }
    }

    if report.summary.realized.taxable_stcg.is_negative() {
        return Err(TaxInvariantError::NegativeTaxableGain {
            taxable_gain: report.summary.realized.taxable_stcg,
        });
    }
    if report.summary.realized.taxable_ltcg.is_negative() {
        return Err(TaxInvariantError::NegativeTaxableGain {
            taxable_gain: report.summary.realized.taxable_ltcg,
        });
    }
    if report.summary.realized.taxable_slab.is_negative() {
        return Err(TaxInvariantError::NegativeTaxableGain {
            taxable_gain: report.summary.realized.taxable_slab,
        });
    }
    let total_taxable = report.summary.realized.taxable_stcg
        + report.summary.realized.taxable_ltcg
        + report.summary.realized.taxable_slab;
    if total_taxable.is_negative() {
        return Err(TaxInvariantError::NegativeTaxableGain {
            taxable_gain: total_taxable,
        });
    }

    let (expected_stcg, expected_ltcg, expected_slab) = apply_capital_loss_set_off_with_slab(
        report.summary.realized.stcg,
        report.summary.realized.ltcg,
        report.summary.realized.slab,
    );
    if (expected_stcg, expected_ltcg, expected_slab)
        != (
            report.summary.realized.taxable_stcg,
            report.summary.realized.taxable_ltcg,
            report.summary.realized.taxable_slab,
        )
    {
        return Err(TaxInvariantError::LossSetOffMismatch {
            detail: format!(
                "expected ({expected_stcg}, {expected_ltcg}, {expected_slab}), got ({}, {}, {})",
                report.summary.realized.taxable_stcg,
                report.summary.realized.taxable_ltcg,
                report.summary.realized.taxable_slab
            ),
        });
    }

    for d in &report.summary.realized.details {
        if d.sell_date < fy_start || d.sell_date > fy_end {
            return Err(TaxInvariantError::OutOfFinancialYear {
                sell_date: d.sell_date,
                financial_year: report.financial_year.clone(),
            });
        }
        if d.is_grandfathered
            && matches!(d.section, TaxSection::Sec112A10 | TaxSection::Sec112A12_5)
            && d.deemed_cost_of_acquisition < d.cost_of_acquisition
        {
            return Err(TaxInvariantError::SectionRateOrCostViolation {
                detail: format!(
                    "Sec 55(2)(ac) deemed_cost ({}) < actual_cost ({})",
                    d.deemed_cost_of_acquisition, d.cost_of_acquisition
                ),
            });
        }
        let expected_rate = match d.section {
            TaxSection::Sec111A15 => Some(RATE_EQUITY_STCG_PRE_BUDGET),
            TaxSection::Sec111A20 => Some(RATE_EQUITY_STCG_POST_BUDGET),
            TaxSection::Sec112A10 => Some(RATE_EQUITY_LTCG_PRE_BUDGET),
            TaxSection::Sec112A12_5 => Some(RATE_EQUITY_LTCG_POST_BUDGET),
            TaxSection::Sec112Debt12_5 => Some(RATE_DEBT_LTCG_POST_BUDGET),
            TaxSection::Sec112Debt20 => Some(RATE_DEBT_LTCG_PRE_BUDGET),
            TaxSection::Sec50AA | TaxSection::Slab => None,
        };
        if let Some(rate) = expected_rate
            && d.tax_rate != rate
        {
            return Err(TaxInvariantError::SectionRateOrCostViolation {
                detail: format!(
                    "section {:?} expected rate {rate}, got {}",
                    d.section, d.tax_rate
                ),
            });
        }
    }

    Ok(())
}

/// Returns a sorted, deduplicated list of Indian Financial Years (e.g. `"2024-25"`)
/// in which at least one realized sale/redemption occurred.
pub fn available_financial_years(details: &[RealizedGain]) -> Vec<String> {
    let mut years: std::collections::BTreeSet<i32> = std::collections::BTreeSet::new();
    for d in details {
        years.insert(financial_year_start_year(d.sell_date));
    }
    years
        .into_iter()
        .map(|y| format!("{y}-{:02}", (y + 1) % 100))
        .collect()
}

/// Filters realized capital gains to a specific Indian Financial Year (`"YYYY-YY"`)
/// and recomputes realized totals, Section 70 loss set-offs, Table F, and section totals.
pub fn calculate_portfolio_tax_for_fy(
    asset_name: &str,
    asset_type: AssetType,
    transactions: &[Transaction],
    current_nav: Nav,
    tax_slab: Decimal,
    grandfather_nav: Option<Nav>,
    financial_year: &str,
) -> Result<TaxPortfolioSummary, PortfolioError> {
    let (_, fy_start, fy_end) = parse_financial_year_bounds(financial_year)?;
    let mut summary = calculate_portfolio_tax_with_as_of(
        asset_name,
        asset_type,
        transactions,
        current_nav,
        tax_slab,
        grandfather_nav,
        Some(fy_end),
    );
    summary
        .realized
        .details
        .retain(|d| d.sell_date >= fy_start && d.sell_date <= fy_end);

    let mut stcg = Money::ZERO;
    let mut ltcg = Money::ZERO;
    let mut slab = Money::ZERO;
    for d in &summary.realized.details {
        match d.tax_type {
            TaxType::Stcg => stcg += d.gain,
            TaxType::Ltcg => ltcg += d.gain,
            TaxType::Slab => slab += d.gain,
        }
    }

    let (taxable_stcg, taxable_ltcg, taxable_slab) =
        apply_capital_loss_set_off_with_slab(stcg, ltcg, slab);
    let table_f = build_advance_tax_matrix(&summary.realized.details);
    let section_totals = build_section_totals(&summary.realized.details);

    summary.realized.stcg = stcg;
    summary.realized.ltcg = ltcg;
    summary.realized.slab = slab;
    summary.realized.total = stcg + ltcg + slab;
    summary.realized.taxable_stcg = taxable_stcg;
    summary.realized.taxable_ltcg = taxable_ltcg;
    summary.realized.taxable_slab = taxable_slab;
    summary.table_f = Some(table_f);
    summary.section_totals = Some(section_totals);
    Ok(summary)
}

/// Neutralizes CSV formula injection by prefixing cells starting with `=`, `+`, `-`, `@`, `\t`, or `\r` with `'`,
/// and wraps fields containing commas, quotes, or newlines in double quotes.
fn sanitize_csv_cell(raw: &str) -> String {
    let neutralized = if raw.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{raw}")
    } else {
        raw.to_string()
    };
    if neutralized.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", neutralized.replace('"', "\"\""))
    } else {
        neutralized
    }
}

/// Generates a canonical 27-column ITR Schedule CG CSV export from a [`TaxReport`].
///
/// Neutralizes spreadsheet formula-injection characters in all string fields.
pub fn generate_itr_schedule_cg_csv(report: &TaxReport) -> String {
    let headers = [
        "FinancialYear",
        "AssessmentYear",
        "InvestorName",
        "PAN",
        "SchemeName",
        "ISIN",
        "AssetType",
        "FolioNumber",
        "BuyDate",
        "SellDate",
        "Units",
        "HoldingDays",
        "HoldingType",
        "TaxType",
        "Section",
        "BuyNav",
        "SellNav",
        "GrossConsideration",
        "CostOfAcquisition",
        "GrandfatherNav",
        "TotalFmvJan31_2018",
        "DeemedCostOfAcquisition",
        "TransferExpenses",
        "CapitalGain",
        "TaxRate",
        "TaxBeforeCess",
        "EstimatedTaxInclCess",
    ];
    let mut out = String::new();
    out.push_str(&headers.join(","));
    out.push('\n');

    let ay = report.assessment_year.as_deref().unwrap_or("");
    let investor = report.assessee_name.as_deref().unwrap_or("");
    let pan = report.pan.as_deref().unwrap_or("");

    for d in &report.summary.realized.details {
        let row = [
            sanitize_csv_cell(&report.financial_year),
            sanitize_csv_cell(ay),
            sanitize_csv_cell(investor),
            sanitize_csv_cell(pan),
            sanitize_csv_cell(&d.asset_name),
            sanitize_csv_cell(d.isin.as_deref().unwrap_or("")),
            sanitize_csv_cell(&d.asset_class),
            sanitize_csv_cell(d.folio_number.as_deref().unwrap_or("")),
            d.buy_date.to_string(),
            d.sell_date.to_string(),
            d.units.to_decimal().to_string(),
            d.holding_period_days.to_string(),
            format!("{:?}", d.holding_type),
            format!("{:?}", d.tax_type),
            sanitize_csv_cell(&d.section.to_string()),
            d.buy_nav.to_decimal().to_string(),
            d.sell_nav.to_decimal().to_string(),
            d.gross_consideration.to_decimal().to_string(),
            d.cost_of_acquisition.to_decimal().to_string(),
            d.fmv_as_of_jan31_2018.to_decimal().to_string(),
            d.total_fmv_jan31_2018.to_decimal().to_string(),
            d.deemed_cost_of_acquisition.to_decimal().to_string(),
            d.transfer_expenses.to_decimal().to_string(),
            d.gain.to_decimal().to_string(),
            d.tax_rate.to_string(),
            d.tax_before_cess.to_decimal().to_string(),
            d.estimated_tax.to_decimal().to_string(),
        ];
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

/// Result of simulating a unit redemption, including tax impact and lock-in verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SellSimulation {
    /// Scheme or asset name being simulated.
    pub asset_name: String,
    /// Number of units requested for redemption.
    pub units_to_sell: Units,
    /// Gross market value of the units at the redemption NAV.
    pub estimated_value: Money,
    /// Total net capital gain or loss across all matched lots (`estimated_value - cost - exit_load`).
    pub total_gain: Money,
    /// Taxable portion of the capital gain (`max(0, total_gain)`).
    pub taxable_gain: Money,
    /// Estimated statutory tax liability including 4% cess.
    pub estimated_tax: Money,
    /// Total exit load deducted from proceeds.
    pub exit_load: Money,
    /// Detailed lot-by-lot realized gain records.
    pub matched_lots: Vec<RealizedGain>,
}

/// Builds Schedule CG Table F: Advance Tax Accrual Matrix across the statutory quarters.
///
/// Delegates in-domain numeric aggregation to the exact Table F kernel;
/// retains the legacy decimal path as an out-of-domain fallback.
pub fn build_advance_tax_matrix(details: &[RealizedGain]) -> AdvanceTaxAccrualMatrix {
    if let Some(matrix) = build_advance_tax_matrix_exact(details) {
        return matrix;
    }
    build_advance_tax_matrix_legacy(details)
}

/// Maps a production tax section to the exact classification section enum.
pub(crate) fn exact_section_from_production(
    section: TaxSection,
) -> portfolio_exact::tax::TaxSectionKind {
    use portfolio_exact::tax::TaxSectionKind as ExactSection;
    match section {
        TaxSection::Sec111A15 => ExactSection::Sec111A15,
        TaxSection::Sec111A20 => ExactSection::Sec111A20,
        TaxSection::Sec112A10 => ExactSection::Sec112A10,
        TaxSection::Sec112A12_5 => ExactSection::Sec112A12_5,
        TaxSection::Sec50AA => ExactSection::Sec50AA,
        TaxSection::Sec112Debt12_5 => ExactSection::Sec112Debt12_5,
        TaxSection::Sec112Debt20 => ExactSection::Sec112Debt20,
        TaxSection::Slab => ExactSection::Slab,
    }
}

/// Maps an exact tax section enum back to the production enum.
pub(crate) fn section_from_exact(section: portfolio_exact::tax::TaxSectionKind) -> TaxSection {
    use portfolio_exact::tax::TaxSectionKind as ExactSection;
    match section {
        ExactSection::Sec111A15 => TaxSection::Sec111A15,
        ExactSection::Sec111A20 => TaxSection::Sec111A20,
        ExactSection::Sec112A10 => TaxSection::Sec112A10,
        ExactSection::Sec112A12_5 => TaxSection::Sec112A12_5,
        ExactSection::Sec50AA => TaxSection::Sec50AA,
        ExactSection::Sec112Debt12_5 => TaxSection::Sec112Debt12_5,
        ExactSection::Sec112Debt20 => TaxSection::Sec112Debt20,
        ExactSection::Slab => TaxSection::Slab,
    }
}

/// Maps a production quarter to the exact date quarter enum.
pub(crate) fn exact_quarter_from_production(
    quarter: AdvanceTaxQuarter,
) -> portfolio_exact::date::AdvanceTaxQuarter {
    use portfolio_exact::date::AdvanceTaxQuarter as ExactQuarter;
    match quarter {
        AdvanceTaxQuarter::Q1 => ExactQuarter::Q1,
        AdvanceTaxQuarter::Q2A => ExactQuarter::Q2A,
        AdvanceTaxQuarter::Q2B => ExactQuarter::Q2B,
        AdvanceTaxQuarter::Q3 => ExactQuarter::Q3,
        AdvanceTaxQuarter::Q4 => ExactQuarter::Q4,
        AdvanceTaxQuarter::Q5 => ExactQuarter::Q5,
    }
}

/// Builds the Table F matrix using the exact aggregation kernels when all
/// values are representable in the kernel domain.
fn build_advance_tax_matrix_exact(details: &[RealizedGain]) -> Option<AdvanceTaxAccrualMatrix> {
    let mut points = Vec::with_capacity(details.len());
    for g in details {
        let quarter = g
            .advance_tax_quarter
            .unwrap_or_else(|| AdvanceTaxQuarter::from_date(g.sell_date));
        points.push(portfolio_exact::tax::advance::GainPoint {
            quarter: exact_quarter_from_production(quarter),
            section: exact_section_from_production(g.section),
            gain: money_to_paise(g.gain)?,
            tax_before_cess: money_to_paise(g.tax_before_cess)?,
            cess: money_to_paise(g.cess)?,
            estimated_tax: money_to_paise(g.estimated_tax)?,
        });
    }

    let quarter_totals = portfolio_exact::tax::advance::table_f_quarter_totals(&points).ok()?;
    let quarters_list = [
        AdvanceTaxQuarter::Q1,
        AdvanceTaxQuarter::Q2A,
        AdvanceTaxQuarter::Q2B,
        AdvanceTaxQuarter::Q3,
        AdvanceTaxQuarter::Q4,
        AdvanceTaxQuarter::Q5,
    ];
    let mut quarters = std::collections::HashMap::new();
    let mut quarter_totals_map = std::collections::HashMap::new();
    for (index, q) in quarters_list.iter().enumerate() {
        let q_str = q.as_str().to_string();
        let totals = quarter_totals[index];
        quarters.insert(
            q_str.clone(),
            TableFQuarterData {
                stcg15: paise_to_money(totals.buckets[0])?,
                stcg20: paise_to_money(totals.buckets[1])?,
                ltcg10: paise_to_money(totals.buckets[2])?,
                ltcg12_5: paise_to_money(totals.buckets[3])?,
                debt_ltcg12_5: paise_to_money(totals.buckets[4])?,
                debt_ltcg20: paise_to_money(totals.buckets[5])?,
                slab: paise_to_money(totals.buckets[6])?,
                total_gain: paise_to_money(totals.total_gain)?,
                tax_before_cess: paise_to_money(totals.tax_before_cess)?,
                cess: paise_to_money(totals.cess)?,
                estimated_tax: paise_to_money(totals.estimated_tax)?,
            },
        );
        quarter_totals_map.insert(q_str, paise_to_money(totals.estimated_tax)?);
    }

    let mut cumulative_quarter_totals = std::collections::HashMap::new();
    let mut running_tax = Money::ZERO;
    for q in quarters_list {
        let q_str = q.as_str().to_string();
        let q_tax = quarter_totals_map
            .get(&q_str)
            .copied()
            .unwrap_or(Money::ZERO);
        running_tax += q_tax;
        cumulative_quarter_totals.insert(q_str, running_tax);
    }

    let total_tax = running_tax;
    let mut statutory_installments = std::collections::HashMap::new();
    let pct = |num: i64| -> Money {
        Money::new((total_tax.to_decimal() * Decimal::from(num)) / Decimal::from(100))
    };
    statutory_installments.insert(AdvanceTaxQuarter::Q1.as_str().to_string(), pct(15));
    statutory_installments.insert(AdvanceTaxQuarter::Q2A.as_str().to_string(), pct(45));
    statutory_installments.insert(AdvanceTaxQuarter::Q2B.as_str().to_string(), pct(45));
    statutory_installments.insert(AdvanceTaxQuarter::Q3.as_str().to_string(), pct(75));
    statutory_installments.insert(AdvanceTaxQuarter::Q4.as_str().to_string(), pct(100));
    statutory_installments.insert(AdvanceTaxQuarter::Q5.as_str().to_string(), pct(100));

    Some(AdvanceTaxAccrualMatrix {
        quarters,
        quarter_totals: quarter_totals_map,
        cumulative_quarter_totals,
        statutory_installments,
    })
}

/// Legacy decimal Table F builder retained as an out-of-domain fallback.
fn build_advance_tax_matrix_legacy(details: &[RealizedGain]) -> AdvanceTaxAccrualMatrix {
    let quarters_list = [
        AdvanceTaxQuarter::Q1,
        AdvanceTaxQuarter::Q2A,
        AdvanceTaxQuarter::Q2B,
        AdvanceTaxQuarter::Q3,
        AdvanceTaxQuarter::Q4,
        AdvanceTaxQuarter::Q5,
    ];

    let mut quarters = std::collections::HashMap::new();
    let mut quarter_totals = std::collections::HashMap::new();

    for q in quarters_list {
        quarters.insert(q.as_str().to_string(), TableFQuarterData::default());
        quarter_totals.insert(q.as_str().to_string(), Money::ZERO);
    }

    for g in details {
        let q = g
            .advance_tax_quarter
            .unwrap_or_else(|| AdvanceTaxQuarter::from_date(g.sell_date));
        let q_str = q.as_str().to_string();
        if let Some(data) = quarters.get_mut(&q_str) {
            match g.section {
                TaxSection::Sec111A15 => data.stcg15 += g.gain,
                TaxSection::Sec111A20 => data.stcg20 += g.gain,
                TaxSection::Sec112A10 => data.ltcg10 += g.gain,
                TaxSection::Sec112A12_5 => data.ltcg12_5 += g.gain,
                TaxSection::Sec112Debt12_5 => data.debt_ltcg12_5 += g.gain,
                TaxSection::Sec112Debt20 => data.debt_ltcg20 += g.gain,
                TaxSection::Sec50AA | TaxSection::Slab => data.slab += g.gain,
            }
            data.total_gain += g.gain;
            data.tax_before_cess += g.tax_before_cess;
            data.cess += g.cess;
            data.estimated_tax += g.estimated_tax;

            if let Some(total) = quarter_totals.get_mut(&q_str) {
                *total += g.estimated_tax;
            }
        }
    }

    let mut cumulative_quarter_totals = std::collections::HashMap::new();
    let mut running_tax = Money::ZERO;
    for q in quarters_list {
        let q_str = q.as_str().to_string();
        let q_tax = quarter_totals.get(&q_str).copied().unwrap_or(Money::ZERO);
        running_tax += q_tax;
        cumulative_quarter_totals.insert(q_str, running_tax);
    }

    let total_tax = running_tax;
    let mut statutory_installments = std::collections::HashMap::new();
    let pct = |num: i64| -> Money {
        Money::new((total_tax.to_decimal() * Decimal::from(num)) / Decimal::from(100))
    };
    statutory_installments.insert(AdvanceTaxQuarter::Q1.as_str().to_string(), pct(15));
    statutory_installments.insert(AdvanceTaxQuarter::Q2A.as_str().to_string(), pct(45));
    statutory_installments.insert(AdvanceTaxQuarter::Q2B.as_str().to_string(), pct(45));
    statutory_installments.insert(AdvanceTaxQuarter::Q3.as_str().to_string(), pct(75));
    statutory_installments.insert(AdvanceTaxQuarter::Q4.as_str().to_string(), pct(100));
    statutory_installments.insert(AdvanceTaxQuarter::Q5.as_str().to_string(), pct(100));

    AdvanceTaxAccrualMatrix {
        quarters,
        quarter_totals,
        cumulative_quarter_totals,
        statutory_installments,
    }
}

/// Builds statutory totals grouped by TaxSection matching Schedule CG.
///
/// Delegates numeric aggregation to the exact section-total kernel when all
/// values are in domain, falling back to the legacy decimal path otherwise.
pub fn build_section_totals(details: &[RealizedGain]) -> SectionTotalsMap {
    if let Some(totals) = build_section_totals_exact(details) {
        return totals;
    }
    build_section_totals_legacy(details)
}

/// Aggregates section totals using the exact kernel when representable.
fn build_section_totals_exact(details: &[RealizedGain]) -> Option<SectionTotalsMap> {
    let mut points = Vec::with_capacity(details.len());
    let mut first_rate_by_index: [Option<Decimal>; portfolio_exact::tax::advance::SECTION_COUNT] =
        [None; portfolio_exact::tax::advance::SECTION_COUNT];
    for g in details {
        let exact_section = exact_section_from_production(g.section);
        let index = portfolio_exact::tax::advance::section_index(exact_section);
        if let Some(slot) = first_rate_by_index.get_mut(index)
            && slot.is_none()
        {
            *slot = Some(g.tax_rate);
        }
        points.push(portfolio_exact::tax::advance::SectionPoint {
            section: exact_section,
            gross_consideration: money_to_paise(g.gross_consideration)?,
            cost_of_acquisition: money_to_paise(g.cost_of_acquisition)?,
            deemed_cost_of_acquisition: money_to_paise(g.deemed_cost_of_acquisition)?,
            transfer_expenses: money_to_paise(g.transfer_expenses)?,
            gain: money_to_paise(g.gain)?,
            tax_before_cess: money_to_paise(g.tax_before_cess)?,
            cess: money_to_paise(g.cess)?,
            estimated_tax: money_to_paise(g.estimated_tax)?,
        });
    }

    let aggregated = portfolio_exact::tax::advance::aggregate_section_totals(&points).ok()?;
    let mut totals = std::collections::HashMap::new();
    for (index, entry) in aggregated.iter().enumerate() {
        let Some(data) = entry else {
            continue;
        };
        let section_enum = match index {
            0 => portfolio_exact::tax::TaxSectionKind::Sec111A15,
            1 => portfolio_exact::tax::TaxSectionKind::Sec111A20,
            2 => portfolio_exact::tax::TaxSectionKind::Sec112A10,
            3 => portfolio_exact::tax::TaxSectionKind::Sec112A12_5,
            4 => portfolio_exact::tax::TaxSectionKind::Sec112Debt12_5,
            5 => portfolio_exact::tax::TaxSectionKind::Sec112Debt20,
            6 => portfolio_exact::tax::TaxSectionKind::Sec50AA,
            _ => portfolio_exact::tax::TaxSectionKind::Slab,
        };
        let sec_str = section_from_exact(section_enum).to_string();
        let tax_rate = first_rate_by_index[index].unwrap_or(Decimal::ZERO);
        totals.insert(
            sec_str.clone(),
            SectionTotalData {
                section: sec_str,
                gross_consideration: paise_to_money(data.gross_consideration)?,
                cost_of_acquisition: paise_to_money(data.cost_of_acquisition)?,
                deemed_cost_of_acquisition: paise_to_money(data.deemed_cost_of_acquisition)?,
                transfer_expenses: paise_to_money(data.transfer_expenses)?,
                total_gain: paise_to_money(data.total_gain)?,
                tax_rate,
                tax_before_cess: paise_to_money(data.tax_before_cess)?,
                cess: paise_to_money(data.cess)?,
                total_tax: paise_to_money(data.total_tax)?,
            },
        );
    }
    Some(totals)
}

/// Legacy decimal section totals implementation retained as fallback.
fn build_section_totals_legacy(details: &[RealizedGain]) -> SectionTotalsMap {
    let mut totals = std::collections::HashMap::new();

    for g in details {
        let sec_str = g.section.to_string();
        let entry = totals
            .entry(sec_str.clone())
            .or_insert_with(|| SectionTotalData {
                section: sec_str,
                gross_consideration: Money::ZERO,
                cost_of_acquisition: Money::ZERO,
                deemed_cost_of_acquisition: Money::ZERO,
                transfer_expenses: Money::ZERO,
                total_gain: Money::ZERO,
                tax_rate: g.tax_rate,
                tax_before_cess: Money::ZERO,
                cess: Money::ZERO,
                total_tax: Money::ZERO,
            });

        entry.gross_consideration += g.gross_consideration;
        entry.cost_of_acquisition += g.cost_of_acquisition;
        entry.deemed_cost_of_acquisition += g.deemed_cost_of_acquisition;
        entry.transfer_expenses += g.transfer_expenses;
        entry.total_gain += g.gain;
        entry.tax_before_cess += g.tax_before_cess;
        entry.cess += g.cess;
        entry.total_tax += g.estimated_tax;
    }

    totals
}

/// Applies statutory capital loss set-off rules:
/// Applies statutory capital loss set-off rules under Section 70 of the Income Tax Act, 1961:
/// 1. LTCL can ONLY set off LTCG.
/// 2. STCL can set off both STCG and LTCG.
///
/// Returns (taxable_stcg, taxable_ltcg).
pub fn apply_capital_loss_set_off(realized_stcg: Money, realized_ltcg: Money) -> (Money, Money) {
    let (stcg, ltcg, _) =
        apply_capital_loss_set_off_with_slab(realized_stcg, realized_ltcg, Money::ZERO);
    (stcg, ltcg)
}

/// Applies Section 70 loss set-off rules including Section 50AA deemed short-term capital gains/losses.
///
/// Section 50AA gains/losses are statutorily deemed as short-term capital gains/losses.
/// Returns `(taxable_stcg, taxable_ltcg, taxable_slab)`.
///
/// Delegates to the exact `portfolio-exact` loss set-off kernel when in domain,
/// falling back to the legacy decimal implementation only on conversion or
/// kernel errors.
pub fn apply_capital_loss_set_off_with_slab(
    realized_stcg: Money,
    realized_ltcg: Money,
    realized_slab: Money,
) -> (Money, Money, Money) {
    if let Some(result) =
        apply_capital_loss_set_off_with_slab_exact(realized_stcg, realized_ltcg, realized_slab)
    {
        return result;
    }
    apply_capital_loss_set_off_with_slab_legacy(realized_stcg, realized_ltcg, realized_slab)
}

/// Delegates in-domain inputs to the exact loss set-off kernel.
fn apply_capital_loss_set_off_with_slab_exact(
    realized_stcg: Money,
    realized_ltcg: Money,
    realized_slab: Money,
) -> Option<(Money, Money, Money)> {
    let stcg = money_to_paise(realized_stcg)?;
    let ltcg = money_to_paise(realized_ltcg)?;
    let slab = money_to_paise(realized_slab)?;
    let (out_stcg, out_ltcg, out_slab) =
        portfolio_exact::tax::apply_capital_loss_set_off_with_slab(stcg, ltcg, slab).ok()?;
    Some((
        paise_to_money(out_stcg)?,
        paise_to_money(out_ltcg)?,
        paise_to_money(out_slab)?,
    ))
}

/// Legacy decimal Section 70 loss set-off implementation retained as an
/// out-of-domain fallback.
fn apply_capital_loss_set_off_with_slab_legacy(
    realized_stcg: Money,
    realized_ltcg: Money,
    realized_slab: Money,
) -> (Money, Money, Money) {
    let mut total_stcl = Money::ZERO;
    let mut stcg = Money::ZERO;
    let mut slab_gain = Money::ZERO;

    if realized_stcg.is_negative() {
        total_stcl += realized_stcg.abs();
    } else {
        stcg = realized_stcg;
    }

    if realized_slab.is_negative() {
        total_stcl += realized_slab.abs();
    } else {
        slab_gain = realized_slab;
    }

    let ltcl = if realized_ltcg.is_negative() {
        realized_ltcg.abs()
    } else {
        Money::ZERO
    };
    let mut ltcg = if realized_ltcg.is_positive() {
        realized_ltcg
    } else {
        Money::ZERO
    };

    // 1. LTCL can ONLY set off LTCG
    let set_off_lt = ltcg.min(ltcl);
    ltcg -= set_off_lt;

    // 2. STCL can set off Slab STCG first (highest tax efficiency), then Equity STCG, then LTCG
    let mut remaining_stcl = total_stcl;

    let set_off_slab = slab_gain.min(remaining_stcl);
    slab_gain -= set_off_slab;
    remaining_stcl -= set_off_slab;

    let set_off_st = stcg.min(remaining_stcl);
    stcg -= set_off_st;
    remaining_stcl -= set_off_st;

    let set_off_st_lt = ltcg.min(remaining_stcl);
    ltcg -= set_off_st_lt;

    (stcg, ltcg, slab_gain)
}

/// Calculates portfolio-level realized and unrealized tax across all transactions in a scheme/folio,
/// with an explicit valuation date `as_of`.
pub fn calculate_portfolio_tax_with_as_of(
    asset_name: &str,
    asset_type: AssetType,
    transactions: &[Transaction],
    current_nav: Nav,
    tax_slab: Decimal,
    grandfather_nav: Option<Nav>,
    as_of: Option<NaiveDate>,
) -> TaxPortfolioSummary {
    let (active_lots, depletions) = process_fifo_lots(transactions);

    let mut realized_stcg = Money::ZERO;
    let mut realized_ltcg = Money::ZERO;
    let mut realized_slab = Money::ZERO;
    let mut realized_details = Vec::new();

    for d in depletions {
        let buy_lot = BuyLot::new(d.lot_purchase_date, d.units, d.purchase_nav, d.cost_basis);

        let gain_record = calculate_gain(
            asset_name,
            asset_type,
            &buy_lot,
            d.units,
            d.redemption_nav,
            d.redemption_date,
            tax_slab,
            grandfather_nav,
        );

        match gain_record.tax_type {
            TaxType::Ltcg => realized_ltcg += gain_record.gain,
            TaxType::Stcg => realized_stcg += gain_record.gain,
            TaxType::Slab => realized_slab += gain_record.gain,
        }

        realized_details.push(gain_record);
    }

    let (taxable_stcg, taxable_ltcg, taxable_slab) =
        apply_capital_loss_set_off_with_slab(realized_stcg, realized_ltcg, realized_slab);

    let as_of_date = as_of.unwrap_or_else(|| chrono::Utc::now().date_naive());
    let is_eq = is_equity(asset_type, asset_name);

    let mut u_stcg = Money::ZERO;
    let mut u_ltcg = Money::ZERO;
    let mut u_slab = Money::ZERO;
    let mut unrealized_total = Money::ZERO;

    for lot in &active_lots {
        if lot.remaining_units.is_zero() || lot.remaining_units.is_negative() {
            continue;
        }

        let (deemed_cost, _, _, _, _) = compute_deemed_cost(
            lot.purchase_date,
            as_of_date,
            lot.remaining_units,
            lot.purchase_nav,
            current_nav,
            grandfather_nav,
            is_eq,
            false,
        );

        let current_val = current_nav * lot.remaining_units;
        let gain = current_val - deemed_cost;
        unrealized_total += gain;

        let classification =
            TaxClassification::classify(is_eq, lot.purchase_date, as_of_date, tax_slab);
        match classification.tax_type {
            TaxType::Ltcg => u_ltcg += gain,
            TaxType::Stcg => u_stcg += gain,
            TaxType::Slab => u_slab += gain,
        }
    }

    let has_synthetic_anchors = false;

    let table_f = build_advance_tax_matrix(&realized_details);
    let section_totals = build_section_totals(&realized_details);

    TaxPortfolioSummary {
        has_synthetic_anchors,
        realized: TaxCategorySummary {
            stcg: realized_stcg,
            ltcg: realized_ltcg,
            slab: realized_slab,
            total: realized_stcg + realized_ltcg + realized_slab,
            taxable_stcg,
            taxable_ltcg,
            taxable_slab,
            details: realized_details,
        },
        unrealized: TaxCategorySummary {
            stcg: u_stcg,
            ltcg: u_ltcg,
            slab: u_slab,
            total: unrealized_total,
            taxable_stcg: if u_stcg.is_positive() {
                u_stcg
            } else {
                Money::ZERO
            },
            taxable_ltcg: if u_ltcg.is_positive() {
                u_ltcg
            } else {
                Money::ZERO
            },
            taxable_slab: if u_slab.is_positive() {
                u_slab
            } else {
                Money::ZERO
            },
            details: Vec::new(),
        },
        table_f: Some(table_f),
        section_totals: Some(section_totals),
    }
}

/// Calculates portfolio-level realized and unrealized tax across all transactions in a scheme/folio.
pub fn calculate_portfolio_tax(
    asset_name: &str,
    asset_type: AssetType,
    transactions: &[Transaction],
    current_nav: Nav,
    tax_slab: Decimal,
    grandfather_nav: Option<Nav>,
) -> TaxPortfolioSummary {
    calculate_portfolio_tax_with_as_of(
        asset_name,
        asset_type,
        transactions,
        current_nav,
        tax_slab,
        grandfather_nav,
        None,
    )
}

/// Calculates unrealized capital gains tax liability across active holdings.
pub fn calculate_unrealized_tax(
    asset_name: &str,
    asset_type: AssetType,
    transactions: &[Transaction],
    current_nav: Nav,
    tax_slab: Decimal,
    as_of: Option<NaiveDate>,
    grandfather_nav: Option<Nav>,
) -> Money {
    let as_of_date = as_of.unwrap_or_else(|| chrono::Utc::now().date_naive());
    let summary = calculate_portfolio_tax_with_as_of(
        asset_name,
        asset_type,
        transactions,
        current_nav,
        tax_slab,
        grandfather_nav,
        Some(as_of_date),
    );

    let is_eq = is_equity(asset_type, asset_name);
    let is_post_budget = as_of_date >= BUDGET_2024_DATE;

    let stcg_rate = if is_eq {
        if is_post_budget {
            RATE_EQUITY_STCG_POST_BUDGET
        } else {
            RATE_EQUITY_STCG_PRE_BUDGET
        }
    } else {
        tax_slab
    };

    let ltcg_rate = if is_eq {
        if is_post_budget {
            RATE_EQUITY_LTCG_POST_BUDGET
        } else {
            RATE_EQUITY_LTCG_PRE_BUDGET
        }
    } else if is_post_budget {
        RATE_DEBT_LTCG_POST_BUDGET
    } else {
        RATE_DEBT_LTCG_PRE_BUDGET
    };

    let (taxable_stcg, taxable_ltcg, taxable_slab) = apply_capital_loss_set_off_with_slab(
        summary.unrealized.stcg,
        summary.unrealized.ltcg,
        summary.unrealized.slab,
    );

    let mut tax_before_cess = Money::ZERO;

    if taxable_stcg.is_positive() {
        tax_before_cess += Money::new(taxable_stcg.to_decimal() * stcg_rate);
    }
    if taxable_ltcg.is_positive() {
        tax_before_cess += Money::new(taxable_ltcg.to_decimal() * ltcg_rate);
    }
    if taxable_slab.is_positive() {
        tax_before_cess += Money::new(taxable_slab.to_decimal() * tax_slab);
    }

    if tax_before_cess.is_negative() || tax_before_cess.is_zero() {
        Money::ZERO
    } else {
        let cess = Money::new(tax_before_cess.to_decimal() * CESS_RATE);
        tax_before_cess + cess
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
    }

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).expect("valid decimal")
    }

    fn units(s: &str) -> Units {
        Units::from_str(s).expect("valid units")
    }

    fn nav(s: &str) -> Nav {
        Nav::from_str(s).expect("valid nav")
    }

    fn money(s: &str) -> Money {
        Money::from_str(s).expect("valid money")
    }

    // 1. Section 112A deemed cost when sell_nav > fmv > buy_nav
    #[test]
    fn test_section_112a_sell_greater_than_fmv_greater_than_buy() {
        let buy_lot = BuyLot::new(date(2017, 3, 1), units("100"), nav("50"), money("5000"));
        let fmv = nav("100");
        let sell_nav = nav("150");
        let sell_date = date(2024, 8, 1);

        let gain = calculate_gain(
            "Bluechip Growth Fund",
            AssetType::MutualFund,
            &buy_lot,
            units("100"),
            sell_nav,
            sell_date,
            dec("0.3"),
            Some(fmv),
        );

        // Deemed unit cost = max(50, min(100, 150)) = 100
        // Deemed total cost = 100 * 100 = 10,000
        // Gross consideration = 100 * 150 = 15,000
        // Taxable gain = 15,000 - 10,000 = 5,000
        assert!(gain.is_grandfathered);
        assert_eq!(gain.deemed_cost_of_acquisition, money("10000"));
        assert_eq!(gain.gain, money("5000"));
        assert_eq!(gain.tax_type, TaxType::Ltcg);
        assert_eq!(gain.section, TaxSection::Sec112A12_5);
    }

    // 2. Section 112A deemed cost when sell_nav < fmv (loss limitation rule)
    #[test]
    fn test_section_112a_sell_less_than_fmv_loss_limitation() {
        let buy_lot = BuyLot::new(date(2017, 3, 1), units("100"), nav("50"), money("5000"));
        let fmv = nav("100");
        let sell_nav = nav("80");
        let sell_date = date(2024, 8, 1);

        let gain = calculate_gain(
            "Bluechip Growth Fund",
            AssetType::MutualFund,
            &buy_lot,
            units("100"),
            sell_nav,
            sell_date,
            dec("0.3"),
            Some(fmv),
        );

        // Deemed unit cost = max(50, min(100, 80)) = max(50, 80) = 80
        // Deemed total cost = 100 * 80 = 8,000
        // Gross consideration = 100 * 80 = 8,000
        // Taxable gain = 0 (no artificial loss permitted)
        assert!(gain.is_grandfathered);
        assert_eq!(gain.deemed_cost_of_acquisition, money("8000"));
        assert_eq!(gain.gain, money("0"));

        // Case B: Genuine economic loss where sell_nav < buy_nav < fmv
        let sell_nav_loss = nav("40");
        let loss_gain = calculate_gain(
            "Bluechip Growth Fund",
            AssetType::MutualFund,
            &buy_lot,
            units("100"),
            sell_nav_loss,
            sell_date,
            dec("0.3"),
            Some(fmv),
        );
        // Deemed unit cost = max(50, min(100, 40)) = max(50, 40) = 50
        // Deemed total cost = 100 * 50 = 5,000
        // Gross consideration = 100 * 40 = 4,000
        // Gain = 4,000 - 5,000 = -1,000 (actual economic loss allowed)
        assert!(loss_gain.is_grandfathered);
        assert_eq!(loss_gain.deemed_cost_of_acquisition, money("5000"));
        assert_eq!(loss_gain.gain, money("-1000"));
    }

    // 3. Section 112A when bought after Jan 31 2018 (not grandfathered)
    #[test]
    fn test_section_112a_bought_after_jan_31_2018_not_grandfathered() {
        let buy_lot = BuyLot::new(date(2018, 2, 1), units("100"), nav("50"), money("5000"));
        let fmv = nav("100");
        let sell_nav = nav("150");
        let sell_date = date(2024, 8, 1);

        let gain = calculate_gain(
            "Bluechip Growth Fund",
            AssetType::MutualFund,
            &buy_lot,
            units("100"),
            sell_nav,
            sell_date,
            dec("0.3"),
            Some(fmv),
        );

        // Acquired after 31-Jan-2018: Grandfathering does not apply!
        // Deemed cost = 100 * 50 = 5,000
        // Gross consideration = 100 * 150 = 15,000
        // Gain = 10,000
        assert!(!gain.is_grandfathered);
        assert_eq!(gain.deemed_cost_of_acquisition, money("5000"));
        assert_eq!(gain.gain, money("10000"));
    }

    // 4. ELSS lock-in date calculations across leap years
    #[test]
    fn test_elss_lock_in_date_calculations_across_leap_years() {
        // Purchased on leap day: 2020-02-29
        let leap_buy = date(2020, 2, 29);
        let expiry = elss_lock_in_expiry(leap_buy);
        // 2023 is non-leap year: matures on Feb 28, 2023
        assert_eq!(expiry, date(2023, 2, 28));

        assert!(is_lot_locked(leap_buy, date(2023, 2, 27)));
        assert!(!is_lot_locked(leap_buy, date(2023, 2, 28)));
        assert!(!is_lot_locked(leap_buy, date(2023, 3, 1)));

        // Purchased on Feb 28 in non-leap year: 2021-02-28
        let non_leap_buy = date(2021, 2, 28);
        let expiry_2024 = elss_lock_in_expiry(non_leap_buy);
        // 2024 is leap year: matures on Feb 28, 2024
        assert_eq!(expiry_2024, date(2024, 2, 28));
    }

    // 5. Debt post-April 2023 taxation classification
    #[test]
    fn test_debt_post_april_2023_taxation_classification() {
        // Post 01-Apr-2023 purchase: Section 50AA applies (Slab rate regardless of holding period)
        let new_debt_lot =
            BuyLot::new(date(2023, 4, 2), units("1000"), nav("100"), money("100000"));
        let sell_nav = nav("130");
        // Held for 4 years (well over 3 years)
        let sell_date = date(2027, 4, 2);

        let gain_new = calculate_gain(
            "Corporate Bond Debt Fund",
            AssetType::MutualFund,
            &new_debt_lot,
            units("1000"),
            sell_nav,
            sell_date,
            dec("0.30"),
            None,
        );

        assert_eq!(gain_new.tax_type, TaxType::Slab);
        assert_eq!(gain_new.section, TaxSection::Sec50AA);
        assert_eq!(gain_new.holding_type, HoldingType::ShortTerm);
        assert!(!gain_new.is_grandfathered);

        // Pre 01-Apr-2023 purchase: Eligible for LTCG with indexation / lower rate
        let old_debt_lot =
            BuyLot::new(date(2022, 1, 1), units("1000"), nav("100"), money("100000"));
        let gain_old = calculate_gain(
            "Corporate Bond Debt Fund",
            AssetType::MutualFund,
            &old_debt_lot,
            units("1000"),
            sell_nav,
            date(2025, 2, 1), // > 3 years, post Budget 2024
            dec("0.30"),
            None,
        );

        assert_eq!(gain_old.tax_type, TaxType::Ltcg);
        assert_eq!(gain_old.section, TaxSection::Sec112Debt12_5);
        assert_eq!(gain_old.holding_type, HoldingType::LongTerm);
        assert!(gain_old.is_grandfathered);
    }

    #[test]
    fn test_parse_fy_bounds_and_112a_limit_and_itr_invariants() {
        assert!(parse_financial_year_bounds("invalid").is_err());
        assert!(parse_financial_year_bounds("1800-01").is_err());
        assert_eq!(
            get_112a_statutory_limit("2023-24").unwrap(),
            ltcg_exemption_limit_pre_budget_2024()
        );
        assert_eq!(
            get_112a_statutory_limit("2024-25").unwrap(),
            ltcg_exemption_limit_budget_2024()
        );

        let summary = calculate_portfolio_tax(
            "Test Fund",
            AssetType::MutualFund,
            &[],
            nav("100"),
            dec("0.30"),
            None,
        );
        let mut report = TaxReport {
            financial_year: "2024-25".to_string(),
            assessment_year: Some("2025-26".to_string()),
            assessee_name: Some("Test User".to_string()),
            pan: None,
            summary,
            exempt_ltcg_112a: Money::ZERO,
        };
        assert!(verify_itr_invariants(&report).is_ok());

        report.financial_year = "bad".to_string();
        assert!(matches!(
            verify_itr_invariants(&report),
            Err(TaxInvariantError::InvalidFinancialYear { .. })
        ));
        report.financial_year = "2024-25".to_string();
        let csv = generate_itr_schedule_cg_csv(&report);
        assert_ne!(csv.len(), 0);
        // Assert exported HoldingDays column uses RealizedGain.holding_period_days (100),
        // not a recomputed (sell_date - buy_date).num_days() (1674).
        let mut csv_with_lot = report.clone();
        csv_with_lot
            .summary
            .realized
            .details
            .push(sample_realized_gain(
                TaxSection::Sec112A12_5,
                money("50"),
                None,
            ));
        let csv_out = generate_itr_schedule_cg_csv(&csv_with_lot);
        let row_cols: Vec<&str> = csv_out.lines().nth(1).unwrap().split(',').collect();
        assert_eq!(row_cols[11], "100");

        if let Some(ref mut tf) = report.summary.table_f
            && let Some(q) = tf.quarters.values_mut().next()
        {
            q.total_gain = money("100");
        }
        assert!(matches!(
            verify_itr_invariants(&report),
            Err(TaxInvariantError::QuarterlyMismatch { .. })
        ));

        report.exempt_ltcg_112a = money("-10");
        if let Some(ref mut tf) = report.summary.table_f
            && let Some(q) = tf.quarters.values_mut().next()
        {
            q.total_gain = Money::ZERO;
        }
        assert!(verify_itr_invariants(&report).is_err());

        report.summary.table_f = None;
        assert!(matches!(
            verify_itr_invariants(&report),
            Err(TaxInvariantError::MissingTableF)
        ));
    }
    #[test]
    fn test_itr_invariant_table_f_conversion_failure_falls_back_to_legacy() {
        let summary = calculate_portfolio_tax(
            "Test Fund",
            AssetType::MutualFund,
            &[],
            nav("100"),
            dec("0.30"),
            None,
        );
        let mut report = TaxReport {
            financial_year: "2024-25".to_string(),
            assessment_year: None,
            assessee_name: None,
            pan: None,
            summary,
            exempt_ltcg_112a: Money::ZERO,
        };
        let table_f = report.summary.table_f.as_mut().expect("table F present");
        let quarter = table_f
            .quarters
            .values_mut()
            .next()
            .expect("quarter present");
        // Bucket sum = Decimal::MAX; converting that paise sum back to Money
        // overflows Decimal range while formatting the bucket-mismatch error.
        // The exact path must signal fallback so the legacy gate still rejects.
        quarter.stcg15 = Money::new(Decimal::MAX);
        assert!(matches!(
            verify_itr_invariants(&report),
            Err(TaxInvariantError::TableFInternalMismatch { .. })
        ));
    }

    fn sample_realized_gain(
        section: TaxSection,
        gain: Money,
        quarter: Option<AdvanceTaxQuarter>,
    ) -> RealizedGain {
        RealizedGain {
            asset_name: "Test Fund".to_string(),
            folio_number: None,
            isin: None,
            pan: None,
            asset_class: "Equity".to_string(),
            section,
            buy_date: date(2020, 1, 1),
            sell_date: date(2024, 8, 1),
            holding_period_days: 100,
            holding_type: HoldingType::LongTerm,
            units: units("1"),
            buy_nav: nav("1"),
            sell_nav: nav("2"),
            gross_consideration: money("2"),
            cost_of_acquisition: money("1"),
            fmv_as_of_jan31_2018: Nav::ZERO,
            total_fmv_jan31_2018: Money::ZERO,
            deemed_cost_of_acquisition: money("1"),
            transfer_expenses: Money::ZERO,
            gain,
            tax_type: TaxType::Ltcg,
            tax_rate: dec("0.125"),
            tax_before_cess: money("1"),
            cess: money("0.04"),
            estimated_tax: money("1.04"),
            is_grandfathered: false,
            grandfathered_status: "Non-Grandfathered".to_string(),
            advance_tax_quarter: quarter,
        }
    }

    fn base_report() -> TaxReport {
        let summary = calculate_portfolio_tax(
            "Test Fund",
            AssetType::MutualFund,
            &[],
            nav("100"),
            dec("0.30"),
            None,
        );
        TaxReport::new("2024-25", summary, Money::ZERO)
    }

    #[test]
    fn legacy_tax_helpers_display_and_builders() {
        assert_eq!(decimal_to_scaled(dec("0.001"), 2), None);
        assert_eq!(units4_to_units(1234), Some(units("0.1234")));
        assert_eq!(
            rate_to_decimal(portfolio_exact::arithmetic::Rate {
                numerator: 0,
                denominator: 0,
            }),
            None
        );
        assert_eq!(
            rate_to_decimal(portfolio_exact::arithmetic::Rate {
                numerator: 1,
                denominator: 3,
            }),
            None
        );
        assert_eq!(
            rate_to_decimal(portfolio_exact::arithmetic::Rate {
                numerator: 1,
                denominator: 1 << 29,
            }),
            None
        );

        for section in [
            TaxSection::Sec111A15,
            TaxSection::Sec111A20,
            TaxSection::Sec112A10,
            TaxSection::Sec112A12_5,
            TaxSection::Sec50AA,
            TaxSection::Sec112Debt12_5,
            TaxSection::Sec112Debt20,
            TaxSection::Slab,
        ] {
            assert_ne!(section.to_string(), "");
            let _ = exact_section_from_production(section);
        }
        for exact_section in [
            portfolio_exact::tax::TaxSectionKind::Sec111A15,
            portfolio_exact::tax::TaxSectionKind::Sec111A20,
            portfolio_exact::tax::TaxSectionKind::Sec112A10,
            portfolio_exact::tax::TaxSectionKind::Sec112A12_5,
            portfolio_exact::tax::TaxSectionKind::Sec50AA,
            portfolio_exact::tax::TaxSectionKind::Sec112Debt12_5,
            portfolio_exact::tax::TaxSectionKind::Sec112Debt20,
            portfolio_exact::tax::TaxSectionKind::Slab,
        ] {
            let _ = section_from_exact(exact_section);
        }

        for (month, day, expected) in [
            (4, 1, AdvanceTaxQuarter::Q1),
            (6, 16, AdvanceTaxQuarter::Q2A),
            (7, 23, AdvanceTaxQuarter::Q2B),
            (9, 16, AdvanceTaxQuarter::Q3),
            (12, 16, AdvanceTaxQuarter::Q4),
            (3, 16, AdvanceTaxQuarter::Q5),
        ] {
            assert_eq!(
                AdvanceTaxQuarter::from_date_legacy(date(2024, month, day)),
                expected
            );
        }
        assert_eq!(
            format!("{}", AdvanceTaxQuarter::Q1),
            AdvanceTaxQuarter::Q1.as_str()
        );

        let lot = BuyLot::new(date(2024, 1, 1), units("1"), nav("1"), money("1"))
            .with_isin(Isin::new("INE002A01018").unwrap())
            .with_anchor(true);
        assert!(lot.isin.is_some());
        assert!(lot.is_anchor);

        let report = TaxReport::new("2024-25", TaxPortfolioSummary::default(), Money::ZERO)
            .with_pan(Pan::new("ABCDE1234F").unwrap())
            .with_assessee_name("Aarav Sharma")
            .with_assessment_year("2025-26");
        assert!(report.pan.is_some());
        assert_eq!(report.assessee_name.as_deref(), Some("Aarav Sharma"));
        assert_eq!(report.assessment_year.as_deref(), Some("2025-26"));

        let sanitized = sanitize_csv_cell("=SUM(1,2)");
        assert!(sanitized.starts_with('"'));
        assert!(sanitized.contains("=SUM(1,2)"));
    }

    #[test]
    fn legacy_tax_aggregation_and_loss_set_off_paths() {
        let details = vec![
            sample_realized_gain(
                TaxSection::Sec111A15,
                money("10"),
                Some(AdvanceTaxQuarter::Q1),
            ),
            sample_realized_gain(
                TaxSection::Sec111A20,
                money("20"),
                Some(AdvanceTaxQuarter::Q2A),
            ),
            sample_realized_gain(
                TaxSection::Sec112A10,
                money("30"),
                Some(AdvanceTaxQuarter::Q2B),
            ),
            sample_realized_gain(
                TaxSection::Sec112A12_5,
                money("40"),
                Some(AdvanceTaxQuarter::Q3),
            ),
            sample_realized_gain(
                TaxSection::Sec50AA,
                money("50"),
                Some(AdvanceTaxQuarter::Q4),
            ),
            sample_realized_gain(
                TaxSection::Sec112Debt12_5,
                money("60"),
                Some(AdvanceTaxQuarter::Q5),
            ),
            sample_realized_gain(
                TaxSection::Sec112Debt20,
                money("70"),
                Some(AdvanceTaxQuarter::Q1),
            ),
            sample_realized_gain(TaxSection::Slab, money("80"), None),
        ];

        let matrix = build_advance_tax_matrix_legacy(&details);
        assert!(!matrix.quarters.is_empty());
        assert!(!matrix.quarter_totals.is_empty());
        assert_eq!(matrix.statutory_installments.len(), 6);

        let exact_matrix = build_advance_tax_matrix(&details);
        assert!(!exact_matrix.quarters.is_empty());

        let totals = build_section_totals_legacy(&details);
        assert_eq!(totals.len(), 8);
        assert_ne!(build_section_totals(&details).len(), 0);

        let (stcg, ltcg) = apply_capital_loss_set_off(money("100"), money("-50"));
        assert_eq!(stcg, money("100"));
        assert_eq!(ltcg, Money::ZERO);

        let (s1, l1, g1) =
            apply_capital_loss_set_off_with_slab_legacy(money("-10"), money("-20"), money("-30"));
        assert_eq!((s1, l1, g1), (Money::ZERO, Money::ZERO, Money::ZERO));

        let (s2, l2, g2) =
            apply_capital_loss_set_off_with_slab_legacy(money("10"), money("20"), money("30"));
        assert_eq!(s2, money("10"));
        assert_eq!(l2, money("20"));
        assert_eq!(g2, money("30"));

        let (s3, l3, g3) =
            apply_capital_loss_set_off_with_slab_legacy(money("10"), money("-5"), Money::ZERO);
        assert_eq!(s3, money("10"));
        assert_eq!(l3, Money::ZERO);
        assert_eq!(g3, Money::ZERO);
    }

    #[test]
    fn legacy_itr_exact_and_fallback_branches() {
        let mut report = base_report();
        assert!(verify_itr_invariants(&report).is_ok());

        // Exact path check_table_f_quarters_numeric mismatch branches.
        let mut tf = report.summary.table_f.clone().unwrap();
        let key = tf.quarters.keys().next().unwrap().clone();
        {
            let q = tf.quarters.get_mut(&key).unwrap();
            q.stcg15 = money("10");
            q.total_gain = money("20");
        }
        assert!(matches!(
            check_table_f_quarters_numeric(&tf),
            Some(Err(TaxInvariantError::TableFInternalMismatch { .. }))
        ));
        {
            let q = tf.quarters.get_mut(&key).unwrap();
            q.stcg15 = money("10");
            q.total_gain = money("10");
            q.tax_before_cess = money("1");
            q.cess = money("0.04");
            q.estimated_tax = money("2");
            tf.quarter_totals.insert(key.clone(), money("2"));
        }
        assert!(matches!(
            check_table_f_quarters_numeric(&tf),
            Some(Err(TaxInvariantError::TableFInternalMismatch { .. }))
        ));
        {
            let q = tf.quarters.get_mut(&key).unwrap();
            q.tax_before_cess = money("1");
            q.cess = money("0.04");
            q.estimated_tax = money("1.04");
            tf.quarter_totals.insert(key.clone(), money("99"));
        }
        assert!(matches!(
            check_table_f_quarters_numeric(&tf),
            Some(Err(TaxInvariantError::TableFInternalMismatch { .. }))
        ));

        // Exact path surfaces table mismatch through line 1053.
        report.summary.table_f = Some(tf.clone());
        report.summary.realized.total = money("10");
        assert!(matches!(
            verify_itr_invariants(&report),
            Err(TaxInvariantError::TableFInternalMismatch { .. })
        ));

        // Map exact violations to production errors.
        let input = portfolio_exact::tax::ItrInvariantInput {
            financial_year_start: 2024,
            quarterly_gain_sum: 0,
            net_realized: 0,
            exempt_ltcg_112a: 0,
            eligible_ltcg_112a: None,
            taxable_stcg: 0,
            taxable_ltcg: 0,
            taxable_slab: 0,
            realized_stcg: 100,
            realized_ltcg: 0,
            realized_slab: 0,
        };
        let realized = TaxCategorySummary::default();
        for kind in [
            portfolio_exact::tax::ItrInvariantErrorKind::QuarterlyMismatch,
            portfolio_exact::tax::ItrInvariantErrorKind::NegativeExemption,
            portfolio_exact::tax::ItrInvariantErrorKind::ExemptionExceedsLimit,
            portfolio_exact::tax::ItrInvariantErrorKind::NegativeTaxableGain,
            portfolio_exact::tax::ItrInvariantErrorKind::LossSetOffMismatch,
            portfolio_exact::tax::ItrInvariantErrorKind::TableFBucketMismatch,
        ] {
            let violation = portfolio_exact::tax::ItrViolation {
                kind,
                value: 100,
                related: 50,
            };
            assert!(map_itr_exact_violation(violation, &input, &realized).is_some());
        }
        let overflow = portfolio_exact::tax::ItrViolation {
            kind: portfolio_exact::tax::ItrInvariantErrorKind::ArithmeticOverflow,
            value: 0,
            related: 0,
        };
        assert!(map_itr_exact_violation(overflow, &input, &realized).is_none());

        // check_itr_detail_invariants branches.
        let mut detail_report = base_report();
        let fy_start = date(2024, 4, 1);
        let fy_end = date(2025, 3, 31);
        let mut detail = sample_realized_gain(TaxSection::Sec112A12_5, money("10"), None);
        detail.sell_date = date(2020, 1, 1);
        detail_report.summary.realized.details = vec![detail.clone()];
        assert!(matches!(
            check_itr_detail_invariants(&detail_report, fy_start, fy_end),
            Err(TaxInvariantError::OutOfFinancialYear { .. })
        ));

        detail.sell_date = date(2024, 8, 1);
        detail.is_grandfathered = true;
        detail.deemed_cost_of_acquisition = money("5");
        detail.cost_of_acquisition = money("10");
        detail_report.summary.realized.details = vec![detail];
        assert!(matches!(
            check_itr_detail_invariants(&detail_report, fy_start, fy_end),
            Err(TaxInvariantError::SectionRateOrCostViolation { .. })
        ));

        for section in [
            TaxSection::Sec111A15,
            TaxSection::Sec111A20,
            TaxSection::Sec112A10,
            TaxSection::Sec112A12_5,
            TaxSection::Sec112Debt12_5,
            TaxSection::Sec112Debt20,
        ] {
            let mut bad = sample_realized_gain(section, money("10"), None);
            bad.sell_date = date(2024, 8, 1);
            bad.tax_rate = dec("0.99");
            detail_report.summary.realized.details = vec![bad];
            assert!(matches!(
                check_itr_detail_invariants(&detail_report, fy_start, fy_end),
                Err(TaxInvariantError::SectionRateOrCostViolation { .. })
            ));
        }
    }

    #[test]
    fn legacy_itr_legacy_gate_header_and_exemption_branches() {
        let mut bad_fy = base_report();
        bad_fy.financial_year = "bad".to_string();
        assert!(matches!(
            verify_itr_invariants_legacy(&bad_fy),
            Err(TaxInvariantError::InvalidFinancialYear { .. })
        ));

        let mut missing_tf = base_report();
        missing_tf.summary.table_f = None;
        assert!(matches!(
            verify_itr_invariants_legacy(&missing_tf),
            Err(TaxInvariantError::MissingTableF)
        ));

        let mut quarterly = base_report();
        let key = quarterly
            .summary
            .table_f
            .as_ref()
            .unwrap()
            .quarters
            .keys()
            .next()
            .unwrap()
            .clone();
        quarterly
            .summary
            .table_f
            .as_mut()
            .unwrap()
            .quarters
            .get_mut(&key)
            .unwrap()
            .total_gain = money("10");
        assert!(matches!(
            verify_itr_invariants_legacy(&quarterly),
            Err(TaxInvariantError::QuarterlyMismatch { .. })
        ));

        let mut tax_mismatch = base_report();
        tax_mismatch.summary.realized.total = money("10");
        {
            let tf = tax_mismatch.summary.table_f.as_mut().unwrap();
            let q = tf.quarters.get_mut(&key).unwrap();
            q.stcg15 = money("10");
            q.total_gain = money("10");
            q.tax_before_cess = money("1");
            q.cess = money("0.04");
            q.estimated_tax = money("2");
            tf.quarter_totals.insert(key.clone(), money("2"));
        }
        assert!(matches!(
            verify_itr_invariants_legacy(&tax_mismatch),
            Err(TaxInvariantError::TableFInternalMismatch { .. })
        ));

        let mut quarter_total_mismatch = base_report();
        quarter_total_mismatch.summary.realized.total = money("10");
        {
            let tf = quarter_total_mismatch.summary.table_f.as_mut().unwrap();
            let q = tf.quarters.get_mut(&key).unwrap();
            q.stcg15 = money("10");
            q.total_gain = money("10");
            q.tax_before_cess = money("1");
            q.cess = money("0.04");
            q.estimated_tax = money("1.04");
            tf.quarter_totals.insert(key.clone(), money("99"));
        }
        assert!(matches!(
            verify_itr_invariants_legacy(&quarter_total_mismatch),
            Err(TaxInvariantError::TableFInternalMismatch { .. })
        ));

        let mut negative_exemption = base_report();
        negative_exemption.exempt_ltcg_112a = money("-10");
        assert!(matches!(
            verify_itr_invariants_legacy(&negative_exemption),
            Err(TaxInvariantError::NegativeExemption { .. })
        ));

        let mut too_much_exemption = base_report();
        too_much_exemption.exempt_ltcg_112a = money("200000");
        assert!(matches!(
            verify_itr_invariants_legacy(&too_much_exemption),
            Err(TaxInvariantError::ExemptionExceedsLimit { .. })
        ));

        let mut ineligible_exemption = base_report();
        ineligible_exemption.exempt_ltcg_112a = money("100");
        ineligible_exemption.summary.realized.details = vec![sample_realized_gain(
            TaxSection::Sec112A12_5,
            money("10"),
            None,
        )];
        assert!(matches!(
            verify_itr_invariants_legacy(&ineligible_exemption),
            Err(TaxInvariantError::ExemptionExceedsLimit { .. })
        ));

        for mutate in [
            (|r: &mut TaxReport| r.summary.realized.taxable_stcg = money("-1"))
                as fn(&mut TaxReport),
            |r: &mut TaxReport| r.summary.realized.taxable_ltcg = money("-1"),
            |r: &mut TaxReport| r.summary.realized.taxable_slab = money("-1"),
        ] {
            let mut negative_taxable = base_report();
            mutate(&mut negative_taxable);
            assert!(matches!(
                verify_itr_invariants_legacy(&negative_taxable),
                Err(TaxInvariantError::NegativeTaxableGain { .. })
            ));
        }

        let mut loss_mismatch = base_report();
        loss_mismatch.summary.realized.taxable_stcg = money("5");
        assert!(matches!(
            verify_itr_invariants_legacy(&loss_mismatch),
            Err(TaxInvariantError::LossSetOffMismatch { .. })
        ));
    }

    #[test]
    fn legacy_itr_legacy_gate_detail_branches() {
        let mut out_of_fy = base_report();
        let mut out_detail = sample_realized_gain(TaxSection::Sec50AA, money("10"), None);
        out_detail.sell_date = date(2020, 1, 1);
        out_of_fy.summary.realized.details = vec![out_detail];
        assert!(matches!(
            verify_itr_invariants_legacy(&out_of_fy),
            Err(TaxInvariantError::OutOfFinancialYear { .. })
        ));

        let mut gf_bad = base_report();
        let mut gf_detail = sample_realized_gain(TaxSection::Sec112A12_5, money("10"), None);
        gf_detail.is_grandfathered = true;
        gf_detail.deemed_cost_of_acquisition = money("5");
        gf_detail.cost_of_acquisition = money("10");
        gf_bad.summary.realized.details = vec![gf_detail];
        assert!(matches!(
            verify_itr_invariants_legacy(&gf_bad),
            Err(TaxInvariantError::SectionRateOrCostViolation { .. })
        ));

        for section in [
            TaxSection::Sec111A15,
            TaxSection::Sec111A20,
            TaxSection::Sec112A10,
            TaxSection::Sec112A12_5,
            TaxSection::Sec112Debt12_5,
            TaxSection::Sec112Debt20,
        ] {
            let mut bad_rate = base_report();
            let mut bad = sample_realized_gain(section, money("10"), None);
            bad.tax_rate = dec("0.99");
            bad_rate.summary.realized.details = vec![bad];
            assert!(matches!(
                verify_itr_invariants_legacy(&bad_rate),
                Err(TaxInvariantError::SectionRateOrCostViolation { .. })
            ));
        }
    }

    #[test]
    fn portfolio_tax_for_fy_covers_stcg_and_slab_branches() {
        let buy_equity = Transaction::new(
            "b1",
            date(2024, 6, 1),
            crate::holdings::TransactionType::Purchase,
            money("1000"),
            units("10"),
            nav("100"),
            units("10"),
        );
        let sell_equity = Transaction::new(
            "s1",
            date(2024, 7, 1),
            crate::holdings::TransactionType::Redemption,
            money("1200"),
            units("10"),
            nav("120"),
            Units::ZERO,
        );
        let summary = calculate_portfolio_tax_for_fy(
            "HDFC Equity Fund",
            AssetType::MutualFund,
            &[buy_equity, sell_equity],
            nav("120"),
            dec("0.30"),
            None,
            "2024-25",
        )
        .expect("equity fy");
        assert_eq!(summary.realized.stcg, money("200"));

        let buy_debt = Transaction::new(
            "b2",
            date(2023, 5, 1),
            crate::holdings::TransactionType::Purchase,
            money("1000"),
            units("10"),
            nav("100"),
            units("10"),
        );
        let sell_debt = Transaction::new(
            "s2",
            date(2023, 12, 1),
            crate::holdings::TransactionType::Redemption,
            money("1200"),
            units("10"),
            nav("120"),
            Units::ZERO,
        );
        let debt_summary = calculate_portfolio_tax_for_fy(
            "Debt Fund",
            AssetType::MutualFund,
            &[buy_debt, sell_debt],
            nav("120"),
            dec("0.30"),
            None,
            "2023-24",
        )
        .expect("debt fy");
        assert_eq!(debt_summary.realized.slab, money("200"));

        let held_buy = Transaction::new(
            "b3",
            date(2020, 1, 1),
            crate::holdings::TransactionType::Purchase,
            money("1000"),
            units("10"),
            nav("100"),
            units("10"),
        );
        let unrealized_debt = calculate_unrealized_tax(
            "Debt Fund",
            AssetType::MutualFund,
            &[held_buy],
            nav("150"),
            dec("0.30"),
            Some(date(2024, 1, 1)),
            None,
        );
        assert!(unrealized_debt > Money::ZERO);
    }
}

#[cfg(test)]
mod conformance_proptests {
    use super::*;
    use proptest::prelude::*;
    use std::str::FromStr;

    fn money_from(value: i64) -> Money {
        Money::new(Decimal::from_i128_with_scale(i128::from(value), 2))
    }

    fn base_report() -> TaxReport {
        let summary = calculate_portfolio_tax(
            "Test Fund",
            AssetType::MutualFund,
            &[],
            Nav::from_str("100").unwrap(),
            Decimal::from_str("0.30").unwrap(),
            None,
        );
        TaxReport::new("2024-25", summary, Money::ZERO)
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

        /// The exact ITR invariant gate and the legacy gate agree on acceptance
        /// whenever the exact path is in domain.
        #[test]
        fn proptest_conformance_itr_invariants(
            stcg in -100_000_i64..100_000,
            ltcg in -100_000_i64..100_000,
            total in -100_000_i64..100_000,
            quarter_gain in -100_000_i64..100_000,
        ) {
            let mut report = base_report();
            report.summary.realized.stcg = money_from(stcg);
            report.summary.realized.ltcg = money_from(ltcg);
            report.summary.realized.total = money_from(total);
            if let Some(mut table_f) = report.summary.table_f.clone() {
                if let Some(key) = table_f.quarters.keys().next().cloned()
                    && let Some(quarter) = table_f.quarters.get_mut(&key)
                {
                    quarter.total_gain = money_from(quarter_gain);
                }
                report.summary.table_f = Some(table_f);
            }
            let exact = verify_itr_invariants_exact(&report);
            let legacy = verify_itr_invariants_legacy(&report);
            prop_assume!(exact.is_some());
            let exact_verdict = exact.unwrap();
            prop_assert_eq!(exact_verdict.is_ok(), legacy.is_ok());
            if let (Err(exact_error), Err(legacy_error)) = (exact_verdict, legacy) {
                prop_assert_eq!(
                    std::mem::discriminant(&exact_error),
                    std::mem::discriminant(&legacy_error)
                );
            }
        }
    }
}

#[cfg(test)]
mod conformance_proptests_totals {
    use super::*;
    use proptest::prelude::*;
    use std::str::FromStr;

    fn money_from(value: i64) -> Money {
        Money::new(Decimal::from_i128_with_scale(i128::from(value), 2))
    }

    fn realized_gain(
        section: TaxSection,
        gain: Money,
        quarter: Option<AdvanceTaxQuarter>,
    ) -> RealizedGain {
        RealizedGain {
            asset_name: "Test Fund".to_string(),
            folio_number: None,
            isin: None,
            pan: None,
            asset_class: "Equity".to_string(),
            section,
            buy_date: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
            sell_date: NaiveDate::from_ymd_opt(2024, 8, 1).unwrap(),
            holding_period_days: 100,
            holding_type: HoldingType::LongTerm,
            units: Units::new(Decimal::ONE),
            buy_nav: Nav::new(Decimal::ONE),
            sell_nav: Nav::new(Decimal::from_str("2").unwrap()),
            gross_consideration: money_from(2),
            cost_of_acquisition: money_from(1),
            fmv_as_of_jan31_2018: Nav::ZERO,
            total_fmv_jan31_2018: Money::ZERO,
            deemed_cost_of_acquisition: money_from(1),
            transfer_expenses: Money::ZERO,
            gain,
            tax_type: TaxType::Ltcg,
            tax_rate: Decimal::from_str("0.125").unwrap(),
            tax_before_cess: money_from(1),
            cess: money_from(0),
            estimated_tax: money_from(1),
            is_grandfathered: false,
            grandfathered_status: "Non-Grandfathered".to_string(),
            advance_tax_quarter: quarter,
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

        /// Exact section totals agree with the legacy path whenever in domain.
        #[test]
        fn proptest_conformance_section_totals(gain_a in -100_000_i64..100_000, gain_b in -100_000_i64..100_000) {
            let details = [
                realized_gain(TaxSection::Sec112A12_5, money_from(gain_a), Some(AdvanceTaxQuarter::Q1)),
                realized_gain(TaxSection::Sec112Debt20, money_from(gain_b), Some(AdvanceTaxQuarter::Q2A)),
            ];
            let exact = build_section_totals_exact(&details);
            prop_assume!(exact.is_some());
            prop_assert_eq!(exact.unwrap(), build_section_totals_legacy(&details));
        }

        /// Exact advance-tax matrix agrees with the legacy path whenever in domain.
        #[test]
        fn proptest_conformance_advance_tax_matrix(gain_a in -100_000_i64..100_000, gain_b in -100_000_i64..100_000) {
            let details = [
                realized_gain(TaxSection::Sec112A12_5, money_from(gain_a), Some(AdvanceTaxQuarter::Q1)),
                realized_gain(TaxSection::Sec112Debt20, money_from(gain_b), Some(AdvanceTaxQuarter::Q2A)),
            ];
            let exact = build_advance_tax_matrix_exact(&details);
            prop_assume!(exact.is_some());
            prop_assert_eq!(exact.unwrap(), build_advance_tax_matrix_legacy(&details));
        }
    }
}

#[cfg(test)]
mod conformance_proptests_setoff {
    use super::*;
    use proptest::prelude::*;

    fn money_from(value: i64) -> Money {
        Money::new(Decimal::from_i128_with_scale(i128::from(value), 2))
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

        /// Exact loss set-off agrees with the legacy path whenever in domain.
        #[test]
        fn proptest_conformance_loss_set_off(
            stcg in -1_000_000_i64..1_000_000,
            ltcg in -1_000_000_i64..1_000_000,
            slab in -1_000_000_i64..1_000_000,
        ) {
            let exact = apply_capital_loss_set_off_with_slab_exact(
                money_from(stcg),
                money_from(ltcg),
                money_from(slab),
            );
            prop_assume!(exact.is_some());
            prop_assert_eq!(
                exact.unwrap(),
                apply_capital_loss_set_off_with_slab_legacy(
                    money_from(stcg),
                    money_from(ltcg),
                    money_from(slab),
                )
            );
        }
    }
}
