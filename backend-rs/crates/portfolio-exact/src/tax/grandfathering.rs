//! Section 55(2)(ac) deemed-cost, capital-gain, and health/education cess
//! kernels.

use crate::arithmetic::{KernelError, Nav4, Paise, Rate, Units4, apply_rate, nav_times_units};
use crate::date::{CivilDate, cost_inflation_index, days_between, financial_year_start_year};

use super::classification::{TaxClass, classify, is_long_term_holding};
use super::{BUDGET_2024_DATE, CESS_RATE, DEBT_NEW_REGIME_DATE, GRANDFATHER_DATE, validate_rate};

/// Numeric deemed-cost result under Section 55(2)(ac) / Section 112.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeemedCost {
    /// Deemed cost of acquisition in paise.
    pub deemed_cost: Paise,
    /// Whether a grandfathering or indexed-cost regime applied.
    pub is_grandfathered: bool,
    /// Fair market value NAV as of 31-Jan-2018 (zero when not applicable).
    pub fmv_nav: Nav4,
    /// Total FMV value of the disposed units in paise (zero when not applicable).
    pub total_fmv: Paise,
}

/// Numeric capital-gain and estimated-tax result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GainResult {
    /// Gross sale consideration in paise.
    pub gross_consideration: Paise,
    /// Deemed or indexed cost of acquisition in paise.
    pub deemed_cost_of_acquisition: Paise,
    /// Net gain after deemed cost and transfer expenses, in paise.
    pub gain: Paise,
    /// Tax on positive gains before cess, in paise.
    pub tax_before_cess: Paise,
    /// 4% health and education cess, in paise.
    pub cess: Paise,
    /// Tax before cess plus cess, in paise.
    pub estimated_tax: Paise,
    /// Nominal statutory rate applied to the gain.
    pub tax_rate: Rate,
    /// Full statutory classification for the transaction.
    pub tax_class: TaxClass,
    /// Whether the acquisition received grandfathering or indexation treatment.
    pub is_grandfathered: bool,
}

/// Computes deemed cost of acquisition under Section 55(2)(ac) or pre-50AA
/// debt indexation.
///
/// For equity acquired on or before 31-Jan-2018 held long-term (and not a
/// synthetic anchor lot), the deemed unit NAV is
/// `max(actual_nav, min(fmv_nav, sell_nav))`. Pre-50AA debt held long-term and
/// sold before 23-Jul-2024 is indexed by CBDT CII ratios when both indices are
/// available.
///
/// # Errors
///
/// Returns a [`KernelError`] for invalid dates, invalid index ratios, or
/// checked arithmetic overflow.
#[allow(clippy::too_many_arguments)]
pub fn compute_deemed_cost(
    buy_date: CivilDate,
    sell_date: CivilDate,
    units: Units4,
    actual_nav: Nav4,
    sell_nav: Nav4,
    grandfather_nav: Option<Nav4>,
    is_equity_asset: bool,
    is_anchor: bool,
) -> Result<DeemedCost, KernelError> {
    let _ = days_between(buy_date, sell_date)?;
    let cost_of_acquisition = nav_times_units(units, actual_nav)?;
    let is_long_term = is_long_term_holding(is_equity_asset, buy_date, sell_date)?;

    if is_equity_asset && buy_date <= GRANDFATHER_DATE && is_long_term && !is_anchor {
        if let Some(fmv) = grandfather_nav {
            let deemed_unit_nav = actual_nav.max(fmv.min(sell_nav));
            let deemed_cost = nav_times_units(units, deemed_unit_nav)?;
            let total_fmv = nav_times_units(units, fmv)?;
            return Ok(DeemedCost {
                deemed_cost,
                is_grandfathered: true,
                fmv_nav: fmv,
                total_fmv,
            });
        }
        return Ok(DeemedCost {
            deemed_cost: cost_of_acquisition,
            is_grandfathered: true,
            fmv_nav: 0,
            total_fmv: 0,
        });
    }

    if !is_equity_asset && buy_date < DEBT_NEW_REGIME_DATE && !is_anchor {
        if is_long_term && sell_date < BUDGET_2024_DATE {
            let buy_fy = financial_year_start_year(buy_date);
            let sell_fy = financial_year_start_year(sell_date);
            if let (Some(cii_buy), Some(cii_sell)) =
                (cost_inflation_index(buy_fy), cost_inflation_index(sell_fy))
                && cii_buy > 0
                && cii_sell >= cii_buy
            {
                let indexed_cost = apply_rate(
                    cost_of_acquisition,
                    Rate {
                        numerator: i128::from(cii_sell),
                        denominator: i128::from(cii_buy),
                    },
                )?;
                return Ok(DeemedCost {
                    deemed_cost: indexed_cost.max(cost_of_acquisition),
                    is_grandfathered: true,
                    fmv_nav: 0,
                    total_fmv: 0,
                });
            }
        }
        return Ok(DeemedCost {
            deemed_cost: cost_of_acquisition,
            is_grandfathered: true,
            fmv_nav: 0,
            total_fmv: 0,
        });
    }

    Ok(DeemedCost {
        deemed_cost: cost_of_acquisition,
        is_grandfathered: false,
        fmv_nav: 0,
        total_fmv: 0,
    })
}

/// Computes the statutory capital gain, tax before cess, 4% cess, and estimated
/// total tax for a single lot redemption.
///
/// `actual_nav` must already be the zeroed bonus-lot cost where applicable, and
/// `is_equity` encodes the production asset classification decision.
///
/// # Errors
///
/// Returns a [`KernelError`] for invalid dates or rates, division by zero, or
/// checked arithmetic overflow.
#[allow(clippy::too_many_arguments)]
pub fn calculate_gain_with_expenses(
    is_equity: bool,
    buy_date: CivilDate,
    sell_date: CivilDate,
    units: Units4,
    actual_nav: Nav4,
    sell_nav: Nav4,
    tax_slab: Rate,
    grandfather_nav: Option<Nav4>,
    transfer_expenses: Paise,
    is_anchor: bool,
) -> Result<GainResult, KernelError> {
    validate_rate(tax_slab)?;
    let tax_class = classify(is_equity, buy_date, sell_date, tax_slab)?;
    let gross_consideration = nav_times_units(units, sell_nav)?;
    let deemed = compute_deemed_cost(
        buy_date,
        sell_date,
        units,
        actual_nav,
        sell_nav,
        grandfather_nav,
        is_equity,
        is_anchor,
    )?;

    let gain = gross_consideration
        .checked_sub(deemed.deemed_cost)
        .and_then(|value| value.checked_sub(transfer_expenses))
        .ok_or(KernelError::Overflow)?;
    let tax_before_cess = if gain > 0 {
        apply_rate(gain, tax_class.rate)?
    } else {
        0
    };
    let cess = apply_rate(tax_before_cess, CESS_RATE)?;
    let estimated_tax = tax_before_cess
        .checked_add(cess)
        .ok_or(KernelError::Overflow)?;

    Ok(GainResult {
        gross_consideration,
        deemed_cost_of_acquisition: deemed.deemed_cost,
        gain,
        tax_before_cess,
        cess,
        estimated_tax,
        tax_rate: tax_class.rate,
        tax_class,
        is_grandfathered: deemed.is_grandfathered,
    })
}
