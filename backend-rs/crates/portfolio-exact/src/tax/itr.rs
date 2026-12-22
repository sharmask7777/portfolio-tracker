//! Numeric ITR Schedule CG invariant predicates.
//!
//! Mirrors the production invariant gate without strings, formatting, or
//! decimal arithmetic. Production wrappers map violations back to the existing
//! `TaxInvariantError` variants and messages.

use crate::arithmetic::Paise;

use super::loss_setoff::apply_capital_loss_set_off_with_slab;

/// Section 112A exemption limit before Budget 2024 in paise (₹1,00,000).
pub const EXEMPTION_LIMIT_PRE_BUDGET_2024: Paise = 10_000_000;
/// Section 112A exemption limit from FY 2024-25 in paise (₹1,25,000).
pub const EXEMPTION_LIMIT_BUDGET_2024: Paise = 12_500_000;

/// Numeric invariant failure kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItrInvariantErrorKind {
    /// Sum of quarterly Table F gains differs from net realized gains.
    QuarterlyMismatch,
    /// Table F quarter bucket sum differs from its total gain.
    TableFBucketMismatch,
    /// Table F quarter tax components differ from estimated tax.
    TableFTaxMismatch,
    /// Table F quarter total entry differs from estimated tax.
    TableFQuarterTotalMismatch,
    /// Claimed Section 112A exemption is negative.
    NegativeExemption,
    /// Claimed Section 112A exemption exceeds the applicable limit.
    ExemptionExceedsLimit,
    /// A taxable gain bucket is negative.
    NegativeTaxableGain,
    /// Recomputed Section 70 set-off differs from reported taxable gains.
    LossSetOffMismatch,
    /// Checked arithmetic overflowed while validating invariants.
    ArithmeticOverflow,
}

/// A numeric invariant violation with the primary and related values used by
/// production error construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItrViolation {
    /// Failure classification.
    pub kind: ItrInvariantErrorKind,
    /// Primary numeric value involved in the failure.
    pub value: Paise,
    /// Related numeric value (limit, comparison value, or zero).
    pub related: Paise,
}

/// Numeric inputs for the ITR invariant predicate gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItrInvariantInput {
    /// Financial-year start year (for example `2024` for FY 2024-25).
    pub financial_year_start: i32,
    /// Sum of Table F quarterly total gains in paise.
    pub quarterly_gain_sum: Paise,
    /// Total net realized capital gain in paise.
    pub net_realized: Paise,
    /// Claimed Section 112A exempt LTCG in paise.
    pub exempt_ltcg_112a: Paise,
    /// Eligible Section 112A positive LTCG when details are present.
    pub eligible_ltcg_112a: Option<Paise>,
    /// Reported net taxable STCG in paise.
    pub taxable_stcg: Paise,
    /// Reported net taxable LTCG in paise.
    pub taxable_ltcg: Paise,
    /// Reported net taxable slab gain in paise.
    pub taxable_slab: Paise,
    /// Realized STCG before set-off in paise.
    pub realized_stcg: Paise,
    /// Realized LTCG before set-off in paise.
    pub realized_ltcg: Paise,
    /// Realized slab gain before set-off in paise.
    pub realized_slab: Paise,
}

/// Numeric fields of one Table F quarter for internal symmetry checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableFQuarterNumeric {
    /// Sum of the seven section buckets in paise.
    pub bucket_sum: Paise,
    /// Reported quarter total gain in paise.
    pub total_gain: Paise,
    /// Reported tax before cess in paise.
    pub tax_before_cess: Paise,
    /// Reported 4% cess in paise.
    pub cess: Paise,
    /// Reported estimated tax in paise.
    pub estimated_tax: Paise,
    /// Optional `quarter_totals` map entry for this quarter.
    pub quarter_total: Option<Paise>,
}

/// Returns the statutory Section 112A annual exemption limit in paise for the
/// financial-year start year.
#[must_use]
pub const fn section_112a_exemption_limit(financial_year_start: i32) -> Paise {
    if financial_year_start >= 2024 {
        EXEMPTION_LIMIT_BUDGET_2024
    } else {
        EXEMPTION_LIMIT_PRE_BUDGET_2024
    }
}

fn violation(kind: ItrInvariantErrorKind, value: Paise, related: Paise) -> ItrViolation {
    ItrViolation {
        kind,
        value,
        related,
    }
}

/// Checks that the sum of Table F quarterly gains equals net realized gains.
///
/// # Errors
///
/// Returns [`ItrInvariantErrorKind::QuarterlyMismatch`] with the quarterly sum
/// and net realized values.
pub fn check_quarterly_sum(
    quarterly_gain_sum: Paise,
    net_realized: Paise,
) -> Result<(), ItrViolation> {
    if quarterly_gain_sum != net_realized {
        return Err(violation(
            ItrInvariantErrorKind::QuarterlyMismatch,
            quarterly_gain_sum,
            net_realized,
        ));
    }
    Ok(())
}

/// Checks numeric future/taxable/loss-set-off invariants in the same order as
/// the production ITR gate.
///
/// # Errors
///
/// Returns the first [`ItrViolation`] found.
pub fn check_itr_invariants(input: &ItrInvariantInput) -> Result<(), ItrViolation> {
    check_quarterly_sum(input.quarterly_gain_sum, input.net_realized)?;

    if input.exempt_ltcg_112a < 0 {
        return Err(violation(
            ItrInvariantErrorKind::NegativeExemption,
            input.exempt_ltcg_112a,
            0,
        ));
    }

    let limit = section_112a_exemption_limit(input.financial_year_start);
    if input.exempt_ltcg_112a > limit {
        return Err(violation(
            ItrInvariantErrorKind::ExemptionExceedsLimit,
            input.exempt_ltcg_112a,
            limit,
        ));
    }

    if let Some(eligible) = input.eligible_ltcg_112a
        && input.exempt_ltcg_112a > eligible
    {
        return Err(violation(
            ItrInvariantErrorKind::ExemptionExceedsLimit,
            input.exempt_ltcg_112a,
            eligible,
        ));
    }

    if input.taxable_stcg < 0 {
        return Err(violation(
            ItrInvariantErrorKind::NegativeTaxableGain,
            input.taxable_stcg,
            0,
        ));
    }
    if input.taxable_ltcg < 0 {
        return Err(violation(
            ItrInvariantErrorKind::NegativeTaxableGain,
            input.taxable_ltcg,
            0,
        ));
    }
    if input.taxable_slab < 0 {
        return Err(violation(
            ItrInvariantErrorKind::NegativeTaxableGain,
            input.taxable_slab,
            0,
        ));
    }

    let total_taxable = input
        .taxable_stcg
        .checked_add(input.taxable_ltcg)
        .and_then(|sum| sum.checked_add(input.taxable_slab))
        .ok_or(violation(ItrInvariantErrorKind::ArithmeticOverflow, 0, 0))?;
    if total_taxable < 0 {
        return Err(violation(
            ItrInvariantErrorKind::NegativeTaxableGain,
            total_taxable,
            0,
        ));
    }

    let (expected_stcg, expected_ltcg, expected_slab) = apply_capital_loss_set_off_with_slab(
        input.realized_stcg,
        input.realized_ltcg,
        input.realized_slab,
    )
    .map_err(|_| violation(ItrInvariantErrorKind::ArithmeticOverflow, 0, 0))?;
    if (expected_stcg, expected_ltcg, expected_slab)
        != (input.taxable_stcg, input.taxable_ltcg, input.taxable_slab)
    {
        let expected_total = expected_stcg
            .checked_add(expected_ltcg)
            .and_then(|sum| sum.checked_add(expected_slab))
            .ok_or(violation(ItrInvariantErrorKind::ArithmeticOverflow, 0, 0))?;
        return Err(violation(
            ItrInvariantErrorKind::LossSetOffMismatch,
            expected_total,
            total_taxable,
        ));
    }

    Ok(())
}

/// Checks internal numeric symmetry for a single Table F quarter.
///
/// # Errors
///
/// Returns the first [`ItrViolation`] found.
pub fn check_table_f_quarter(quarter: &TableFQuarterNumeric) -> Result<(), ItrViolation> {
    if quarter.bucket_sum != quarter.total_gain {
        return Err(violation(
            ItrInvariantErrorKind::TableFBucketMismatch,
            quarter.bucket_sum,
            quarter.total_gain,
        ));
    }
    let tax_sum = quarter
        .tax_before_cess
        .checked_add(quarter.cess)
        .ok_or(violation(ItrInvariantErrorKind::ArithmeticOverflow, 0, 0))?;
    if tax_sum != quarter.estimated_tax {
        return Err(violation(
            ItrInvariantErrorKind::TableFTaxMismatch,
            tax_sum,
            quarter.estimated_tax,
        ));
    }
    if let Some(quarter_total) = quarter.quarter_total
        && quarter_total != quarter.estimated_tax
    {
        return Err(violation(
            ItrInvariantErrorKind::TableFQuarterTotalMismatch,
            quarter_total,
            quarter.estimated_tax,
        ));
    }
    Ok(())
}
