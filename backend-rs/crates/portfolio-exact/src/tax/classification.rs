//! Unified statutory holding-period and rate classification kernel.

use crate::arithmetic::{KernelError, Rate};
use crate::date::{CivilDate, add_months, days_between};

use super::{
    BUDGET_2024_DATE, DEBT_NEW_REGIME_DATE, RATE_DEBT_LTCG_POST_BUDGET, RATE_DEBT_LTCG_PRE_BUDGET,
    RATE_EQUITY_LTCG_POST_BUDGET, RATE_EQUITY_LTCG_PRE_BUDGET, RATE_EQUITY_STCG_POST_BUDGET,
    RATE_EQUITY_STCG_PRE_BUDGET, validate_rate,
};

/// Holding period category under the Income Tax Act.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldingKind {
    /// Held for less than the applicable statutory long-term threshold.
    ShortTerm,
    /// Held for at least the applicable statutory long-term threshold.
    LongTerm,
}

/// Capital-gains tax treatment category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxKind {
    /// Short-term capital gains.
    Stcg,
    /// Long-term capital gains.
    Ltcg,
    /// Income taxed at the investor's marginal slab rate.
    Slab,
}

/// Statutory section and rate regime under the Income Tax Act.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxSectionKind {
    /// Section 111A equity STCG at 15% (pre-Budget 2024).
    Sec111A15,
    /// Section 111A equity STCG at 20% (post-Budget 2024).
    Sec111A20,
    /// Section 112A equity LTCG at 10% (pre-Budget 2024).
    Sec112A10,
    /// Section 112A equity LTCG at 12.5% (post-Budget 2024).
    Sec112A12_5,
    /// Section 50AA debt mutual funds taxed at slab (purchased on/after 01-Apr-2023).
    Sec50AA,
    /// Section 112 debt LTCG at 12.5% unindexed (post-Budget 2024).
    Sec112Debt12_5,
    /// Section 112 debt LTCG at 20% with indexation (pre-Budget 2024).
    Sec112Debt20,
    /// General short-term gains taxed at slab.
    Slab,
}

/// Complete statutory classification result for a transaction or holding lot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaxClass {
    /// Short-term or long-term holding category.
    pub holding_kind: HoldingKind,
    /// STCG, LTCG, or slab tax treatment.
    pub tax_kind: TaxKind,
    /// Statutory section and rate regime.
    pub section_kind: TaxSectionKind,
    /// Exact nominal rate before cess.
    pub rate: Rate,
    /// Exact elapsed calendar days between purchase and sale.
    pub holding_days: i64,
}

/// Determines whether a holding qualifies as long-term using calendar-month
/// anniversaries matching `chrono::Months` clamping and the Budget 2024 debt
/// threshold change from 36 to 24 months.
///
/// # Errors
///
/// Returns [`KernelError::OutOfDomain`] for an invalid date or
/// [`KernelError::Overflow`] when month arithmetic overflows.
pub fn is_long_term_holding(
    is_equity: bool,
    purchase_date: CivilDate,
    realization_date: CivilDate,
) -> Result<bool, KernelError> {
    if !realization_date.is_valid() {
        return Err(KernelError::OutOfDomain);
    }
    let threshold_months = if is_equity {
        12
    } else if realization_date >= BUDGET_2024_DATE {
        24
    } else {
        36
    };
    let anniversary = add_months(purchase_date, threshold_months)?;
    Ok(realization_date >= anniversary)
}

/// Classifies a transaction under Indian statutory capital-gains rules,
/// mirroring the production classification decision table.
///
/// # Errors
///
/// Returns a [`KernelError`] for invalid dates, an invalid slab denominator, or
/// overflow while computing elapsed days.
pub fn classify(
    is_equity: bool,
    buy_date: CivilDate,
    sell_date: CivilDate,
    slab: Rate,
) -> Result<TaxClass, KernelError> {
    validate_rate(slab)?;
    let holding_days = days_between(buy_date, sell_date)?;
    let is_post_budget_2024 = sell_date >= BUDGET_2024_DATE;
    let is_post_debt_regime = buy_date >= DEBT_NEW_REGIME_DATE;
    let is_ltcg = is_long_term_holding(is_equity, buy_date, sell_date)?;

    let (holding_kind, tax_kind, section_kind, rate) = if is_equity {
        if is_ltcg {
            if is_post_budget_2024 {
                (
                    HoldingKind::LongTerm,
                    TaxKind::Ltcg,
                    TaxSectionKind::Sec112A12_5,
                    RATE_EQUITY_LTCG_POST_BUDGET,
                )
            } else {
                (
                    HoldingKind::LongTerm,
                    TaxKind::Ltcg,
                    TaxSectionKind::Sec112A10,
                    RATE_EQUITY_LTCG_PRE_BUDGET,
                )
            }
        } else if is_post_budget_2024 {
            (
                HoldingKind::ShortTerm,
                TaxKind::Stcg,
                TaxSectionKind::Sec111A20,
                RATE_EQUITY_STCG_POST_BUDGET,
            )
        } else {
            (
                HoldingKind::ShortTerm,
                TaxKind::Stcg,
                TaxSectionKind::Sec111A15,
                RATE_EQUITY_STCG_PRE_BUDGET,
            )
        }
    } else if is_post_debt_regime {
        (
            HoldingKind::ShortTerm,
            TaxKind::Slab,
            TaxSectionKind::Sec50AA,
            slab,
        )
    } else if is_ltcg {
        if is_post_budget_2024 {
            (
                HoldingKind::LongTerm,
                TaxKind::Ltcg,
                TaxSectionKind::Sec112Debt12_5,
                RATE_DEBT_LTCG_POST_BUDGET,
            )
        } else {
            (
                HoldingKind::LongTerm,
                TaxKind::Ltcg,
                TaxSectionKind::Sec112Debt20,
                RATE_DEBT_LTCG_PRE_BUDGET,
            )
        }
    } else {
        (
            HoldingKind::ShortTerm,
            TaxKind::Slab,
            TaxSectionKind::Slab,
            slab,
        )
    };

    Ok(TaxClass {
        holding_kind,
        tax_kind,
        section_kind,
        rate,
        holding_days,
    })
}
