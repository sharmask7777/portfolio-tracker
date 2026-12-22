//! Schedule CG Table F advance-tax aggregation kernels.
//!
//! Points carry already-classified statutory section and quarter data. All
//! sums use checked `i128` paise arithmetic without allocation.

use crate::arithmetic::{KernelError, Paise};
use crate::date::{AdvanceTaxQuarter, advance_tax_quarter};

use super::classification::TaxSectionKind;

/// Number of statutory advance-tax quarters (Q1, Q2A, Q2B, Q3, Q4, Q5).
pub const QUARTER_COUNT: usize = 6;
/// Number of Schedule CG Table F gain buckets.
pub const TABLE_F_BUCKET_COUNT: usize = 7;
/// Number of distinct [`TaxSectionKind`] variants for section totals.
pub const SECTION_COUNT: usize = 8;

/// One realized-gain contribution to Table F.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GainPoint {
    /// Statutory quarter in which the gain accrued.
    pub quarter: AdvanceTaxQuarter,
    /// Statutory tax section used for the Table F bucket.
    pub section: TaxSectionKind,
    /// Net realized capital gain in paise.
    pub gain: Paise,
    /// Base tax before 4% cess in paise.
    pub tax_before_cess: Paise,
    /// 4% health and education cess in paise.
    pub cess: Paise,
    /// Total estimated tax in paise.
    pub estimated_tax: Paise,
}

/// Aggregated numeric totals for one Table F quarter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct QuarterTotals {
    /// Section buckets ordered: 111A15, 111A20, 112A10, 112A12_5,
    /// 112Debt12_5, 112Debt20, slab (Sec 50AA and general slab).
    pub buckets: [Paise; TABLE_F_BUCKET_COUNT],
    /// Sum of net gains in this quarter.
    pub total_gain: Paise,
    /// Sum of tax before cess in this quarter.
    pub tax_before_cess: Paise,
    /// Sum of cess in this quarter.
    pub cess: Paise,
    /// Sum of estimated tax in this quarter.
    pub estimated_tax: Paise,
}

/// Annual aggregate of Table F gain and tax totals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AnnualTotals {
    /// Sum of net realized gains across all points.
    pub total_gain: Paise,
    /// Sum of tax before cess across all points.
    pub tax_before_cess: Paise,
    /// Sum of cess across all points.
    pub cess: Paise,
    /// Sum of estimated tax across all points.
    pub estimated_tax: Paise,
}

/// One realized-gain contribution to a statutory section total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionPoint {
    /// Statutory section bucket.
    pub section: TaxSectionKind,
    /// Gross consideration in paise.
    pub gross_consideration: Paise,
    /// Actual historical cost of acquisition in paise.
    pub cost_of_acquisition: Paise,
    /// Deemed or indexed cost of acquisition in paise.
    pub deemed_cost_of_acquisition: Paise,
    /// Transfer expenses or exit load in paise.
    pub transfer_expenses: Paise,
    /// Net capital gain in paise.
    pub gain: Paise,
    /// Base tax before cess in paise.
    pub tax_before_cess: Paise,
    /// 4% cess in paise.
    pub cess: Paise,
    /// Total estimated tax in paise.
    pub estimated_tax: Paise,
}

/// Numeric totals for one statutory section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SectionTotals {
    /// Gross consideration in paise.
    pub gross_consideration: Paise,
    /// Actual historical cost in paise.
    pub cost_of_acquisition: Paise,
    /// Deemed cost in paise.
    pub deemed_cost_of_acquisition: Paise,
    /// Transfer expenses in paise.
    pub transfer_expenses: Paise,
    /// Net capital gain in paise.
    pub total_gain: Paise,
    /// Base tax before cess in paise.
    pub tax_before_cess: Paise,
    /// 4% cess in paise.
    pub cess: Paise,
    /// Total estimated tax in paise.
    pub total_tax: Paise,
}

/// Resolves the statutory quarter for `date` using the Budget 2024 split.
#[must_use]
pub const fn quarter_for_date(date: crate::date::CivilDate) -> AdvanceTaxQuarter {
    advance_tax_quarter(date)
}

/// Returns the dense index (`0..6`) of a statutory quarter.
#[must_use]
pub const fn quarter_index(quarter: AdvanceTaxQuarter) -> usize {
    match quarter {
        AdvanceTaxQuarter::Q1 => 0,
        AdvanceTaxQuarter::Q2A => 1,
        AdvanceTaxQuarter::Q2B => 2,
        AdvanceTaxQuarter::Q3 => 3,
        AdvanceTaxQuarter::Q4 => 4,
        AdvanceTaxQuarter::Q5 => 5,
    }
}

/// Returns the distinct section index (`0..8`) used by section totals.
#[must_use]
pub const fn section_index(section: TaxSectionKind) -> usize {
    match section {
        TaxSectionKind::Sec111A15 => 0,
        TaxSectionKind::Sec111A20 => 1,
        TaxSectionKind::Sec112A10 => 2,
        TaxSectionKind::Sec112A12_5 => 3,
        TaxSectionKind::Sec112Debt12_5 => 4,
        TaxSectionKind::Sec112Debt20 => 5,
        TaxSectionKind::Sec50AA => 6,
        TaxSectionKind::Slab => 7,
    }
}

/// Returns the Table F bucket index (`0..7`) for a section; Section 50AA
/// and general slab gains share the final slab bucket.
#[must_use]
pub const fn table_f_bucket_index(section: TaxSectionKind) -> usize {
    match section {
        TaxSectionKind::Sec111A15 => 0,
        TaxSectionKind::Sec111A20 => 1,
        TaxSectionKind::Sec112A10 => 2,
        TaxSectionKind::Sec112A12_5 => 3,
        TaxSectionKind::Sec112Debt12_5 => 4,
        TaxSectionKind::Sec112Debt20 => 5,
        TaxSectionKind::Sec50AA | TaxSectionKind::Slab => 6,
    }
}

fn add_checked(left: Paise, right: Paise) -> Result<Paise, KernelError> {
    left.checked_add(right).ok_or(KernelError::Overflow)
}

/// Aggregates gain points into the six statutory quarter totals of Table F.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] when any checked aggregate overflows
/// `i128`.
pub fn table_f_quarter_totals(
    points: &[GainPoint],
) -> Result<[QuarterTotals; QUARTER_COUNT], KernelError> {
    let mut quarters = [QuarterTotals::default(); QUARTER_COUNT];
    for point in points {
        let totals = &mut quarters[quarter_index(point.quarter)];
        let bucket = table_f_bucket_index(point.section);
        totals.buckets[bucket] = add_checked(totals.buckets[bucket], point.gain)?;
        totals.total_gain = add_checked(totals.total_gain, point.gain)?;
        totals.tax_before_cess = add_checked(totals.tax_before_cess, point.tax_before_cess)?;
        totals.cess = add_checked(totals.cess, point.cess)?;
        totals.estimated_tax = add_checked(totals.estimated_tax, point.estimated_tax)?;
    }
    Ok(quarters)
}

/// Aggregates gain points into annual Table F totals.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] when any checked aggregate overflows
/// `i128`.
pub fn annual_aggregate(points: &[GainPoint]) -> Result<AnnualTotals, KernelError> {
    let mut totals = AnnualTotals::default();
    for point in points {
        totals.total_gain = add_checked(totals.total_gain, point.gain)?;
        totals.tax_before_cess = add_checked(totals.tax_before_cess, point.tax_before_cess)?;
        totals.cess = add_checked(totals.cess, point.cess)?;
        totals.estimated_tax = add_checked(totals.estimated_tax, point.estimated_tax)?;
    }
    Ok(totals)
}

/// Aggregates numeric section totals indexed by [`section_index`].
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] when any checked aggregate overflows
/// `i128`.
pub fn aggregate_section_totals(
    points: &[SectionPoint],
) -> Result<[Option<SectionTotals>; SECTION_COUNT], KernelError> {
    let mut totals: [Option<SectionTotals>; SECTION_COUNT] = [None; SECTION_COUNT];
    for point in points {
        let slot = &mut totals[section_index(point.section)];
        let entry = slot.get_or_insert_with(SectionTotals::default);
        entry.gross_consideration =
            add_checked(entry.gross_consideration, point.gross_consideration)?;
        entry.cost_of_acquisition =
            add_checked(entry.cost_of_acquisition, point.cost_of_acquisition)?;
        entry.deemed_cost_of_acquisition = add_checked(
            entry.deemed_cost_of_acquisition,
            point.deemed_cost_of_acquisition,
        )?;
        entry.transfer_expenses = add_checked(entry.transfer_expenses, point.transfer_expenses)?;
        entry.total_gain = add_checked(entry.total_gain, point.gain)?;
        entry.tax_before_cess = add_checked(entry.tax_before_cess, point.tax_before_cess)?;
        entry.cess = add_checked(entry.cess, point.cess)?;
        entry.total_tax = add_checked(entry.total_tax, point.estimated_tax)?;
    }
    Ok(totals)
}
