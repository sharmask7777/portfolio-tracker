//! Statutory ELSS lock-in, exit-load, harvesting, and sell-simulation kernels.
//!
//! Numeric paths use checked integer arithmetic only; string interpretation
//! and metadata parsing stay in the production wrapper layer.

use crate::arithmetic::{KernelError, Nav4, Paise, Rate, Units4, apply_rate, nav_times_units};
use crate::date::{CivilDate, add_months, days_between, elss_lock_in_expiry};

use super::classification::{TaxClass, TaxKind};
use super::grandfathering::{GainResult, calculate_gain_with_expenses, compute_deemed_cost};

/// Resolved exit-load fund category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitLoadCategory {
    /// Stock, ELSS, non-mutual-fund, or otherwise zero exit-load asset.
    Exempt,
    /// Overnight fund: 0%.
    Overnight,
    /// Liquid fund: graduated schedule over days 0..=6.
    Liquid,
    /// Arbitrage fund: 0.25% below 30 days.
    Arbitrage,
    /// Parag Parikh Flexi Cap: 2% <365d, 1% <730d, 0% thereafter.
    ParagParikhFlexi,
    /// Standard equity fund: 1% below 365 days.
    Equity,
    /// Debt fund: 0.5% below 90 days.
    Debt,
}

/// Returns the statutory ELSS lock-in expiry (purchase date + 36 months).
///
/// # Errors
///
/// Returns [`KernelError::OutOfDomain`] for an invalid purchase date or
/// [`KernelError::Overflow`] if the target year overflows `i32`.
pub fn elss_lock_in_expiry_kernel(purchase_date: CivilDate) -> Result<CivilDate, KernelError> {
    elss_lock_in_expiry(purchase_date)
}

/// Legacy-compatible alias for the ELSS lock-in expiry helper.
///
/// # Errors
///
/// Returns [`KernelError::OutOfDomain`] for an invalid purchase date or
/// [`KernelError::Overflow`] if month arithmetic overflows.
pub fn elss_lock_in_expiry_date(purchase_date: CivilDate) -> Result<CivilDate, KernelError> {
    add_months(purchase_date, 36)
}

/// Returns `true` when an ELSS lot purchased on `purchase_date` is still
/// locked as of `as_of` (`as_of < purchase_date + 36 months`).
///
/// # Errors
///
/// Returns [`KernelError`] for invalid dates or month-arithmetic overflow.
pub fn is_lot_locked(purchase_date: CivilDate, as_of: CivilDate) -> Result<bool, KernelError> {
    if !as_of.is_valid() {
        return Err(KernelError::OutOfDomain);
    }
    let expiry = elss_lock_in_expiry(purchase_date)?;
    Ok(as_of < expiry)
}

/// Returns the exact rational exit-load rate for a resolved category and
/// non-negative holding-period day count.
///
/// Negative durations are clamped to zero days, matching production
/// `diff_days.max(0)`.
#[must_use]
pub fn exit_load_rate(category: ExitLoadCategory, holding_days: i64) -> Rate {
    let days = holding_days.max(0);
    let zero = Rate {
        numerator: 0,
        denominator: 1,
    };
    match category {
        ExitLoadCategory::Exempt | ExitLoadCategory::Overnight => zero,
        ExitLoadCategory::Liquid => match days {
            0 | 1 => Rate {
                numerator: 70,
                denominator: 1_000_000,
            },
            2 => Rate {
                numerator: 65,
                denominator: 1_000_000,
            },
            3 => Rate {
                numerator: 60,
                denominator: 1_000_000,
            },
            4 => Rate {
                numerator: 55,
                denominator: 1_000_000,
            },
            5 => Rate {
                numerator: 50,
                denominator: 1_000_000,
            },
            6 => Rate {
                numerator: 45,
                denominator: 1_000_000,
            },
            _ => zero,
        },
        ExitLoadCategory::Arbitrage => {
            if days < 30 {
                Rate {
                    numerator: 25,
                    denominator: 10_000,
                }
            } else {
                zero
            }
        }
        ExitLoadCategory::ParagParikhFlexi => {
            if days < 365 {
                Rate {
                    numerator: 2,
                    denominator: 100,
                }
            } else if days < 730 {
                Rate {
                    numerator: 1,
                    denominator: 100,
                }
            } else {
                zero
            }
        }
        ExitLoadCategory::Equity => {
            if days < 365 {
                Rate {
                    numerator: 1,
                    denominator: 100,
                }
            } else {
                zero
            }
        }
        ExitLoadCategory::Debt => {
            if days < 90 {
                Rate {
                    numerator: 5,
                    denominator: 1_000,
                }
            } else {
                zero
            }
        }
    }
}

/// Computes exit load on a paise value from a resolved category/dates or an
/// explicit metadata rate override.
///
/// # Errors
///
/// Returns a [`KernelError`] for invalid dates, an invalid override rate, or
/// checked arithmetic overflow.
pub fn exit_load_amount(
    value: Paise,
    category: ExitLoadCategory,
    buy_date: CivilDate,
    sell_date: CivilDate,
    override_rate: Option<Rate>,
) -> Result<Paise, KernelError> {
    if let Some(rate) = override_rate {
        return apply_rate(value, rate);
    }
    let raw_days = days_between(buy_date, sell_date)?;
    let rate = exit_load_rate(category, raw_days);
    apply_rate(value, rate)
}

/// Computes remaining Section 112A harvesting exemption capacity:
/// `max(0, exemption_limit - realized_ltcg_fy)`.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] if subtraction overflows `i128`.
pub fn harvest_cap(exemption_limit: Paise, realized_ltcg_fy: Paise) -> Result<Paise, KernelError> {
    let remaining = exemption_limit
        .checked_sub(realized_ltcg_fy)
        .ok_or(KernelError::Overflow)?;
    Ok(remaining.max(0))
}

/// Caps a lot's harvestable gain to the non-negative remaining exemption.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] only if negation of the minimum value is
/// required; the current maximum clamp cannot overflow.
pub fn harvestable_gain(lot_gain: Paise, remaining_exemption: Paise) -> Result<Paise, KernelError> {
    let cap = remaining_exemption.max(0);
    Ok(lot_gain.min(cap))
}

/// Numeric input for a single-lot redemption simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SellSimulationInput {
    /// Whether the asset is classified as equity.
    pub is_equity: bool,
    /// Purchase date.
    pub buy_date: CivilDate,
    /// Redemption date.
    pub sell_date: CivilDate,
    /// Units to redeem scaled by `10^4`.
    pub units: Units4,
    /// Original purchase NAV per unit scaled by `10^4`.
    pub buy_nav: Nav4,
    /// Redemption NAV per unit scaled by `10^4`.
    pub sell_nav: Nav4,
    /// Investor marginal slab rate for slab-taxed gains.
    pub tax_slab: Rate,
    /// Optional 31-Jan-2018 grandfathering FMV NAV scaled by `10^4`.
    pub grandfather_nav: Option<Nav4>,
    /// Exact exit-load rate resolved by the wrapper.
    pub exit_load_rate: Rate,
}

/// Numeric result of a single-lot redemption simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SellSimulationNumeric {
    /// Gross estimated redemption value in paise.
    pub estimated_value: Paise,
    /// Exit load deducted from proceeds in paise.
    pub exit_load: Paise,
    /// Gross sale consideration in paise.
    pub gross_consideration: Paise,
    /// Deemed/indexed cost of acquisition in paise.
    pub deemed_cost_of_acquisition: Paise,
    /// Net capital gain after deemed cost and exit load in paise.
    pub gain: Paise,
    /// Tax before 4% cess in paise.
    pub tax_before_cess: Paise,
    /// 4% cess in paise.
    pub cess: Paise,
    /// Estimated tax including cess in paise.
    pub estimated_tax: Paise,
    /// Nominal statutory rate applied to positive gains.
    pub tax_rate: Rate,
    /// Full statutory classification result.
    pub tax_class: TaxClass,
    /// Whether grandfathering/indexation applied.
    pub is_grandfathered: bool,
    /// Fair market value NAV used for grandfathering (zero if not applicable).
    pub fmv_nav: Nav4,
    /// Total FMV value in paise (zero if not applicable).
    pub total_fmv: Paise,
}

/// Simulates tax and exit load for a single lot using exact kernels.
///
/// # Errors
///
/// Returns a [`KernelError`] for invalid dates/rates or checked arithmetic
/// overflow.
pub fn simulate_sell_numeric(
    input: SellSimulationInput,
) -> Result<SellSimulationNumeric, KernelError> {
    let gross = nav_times_units(input.units, input.sell_nav)?;
    let exit_load = apply_rate(gross, input.exit_load_rate)?;
    let gain_result: GainResult = calculate_gain_with_expenses(
        input.is_equity,
        input.buy_date,
        input.sell_date,
        input.units,
        input.buy_nav,
        input.sell_nav,
        input.tax_slab,
        input.grandfather_nav,
        exit_load,
        false,
    )?;
    let deemed = compute_deemed_cost(
        input.buy_date,
        input.sell_date,
        input.units,
        input.buy_nav,
        input.sell_nav,
        input.grandfather_nav,
        input.is_equity,
        false,
    )?;
    Ok(SellSimulationNumeric {
        estimated_value: gross,
        exit_load,
        gross_consideration: gain_result.gross_consideration,
        deemed_cost_of_acquisition: gain_result.deemed_cost_of_acquisition,
        gain: gain_result.gain,
        tax_before_cess: gain_result.tax_before_cess,
        cess: gain_result.cess,
        estimated_tax: gain_result.estimated_tax,
        tax_rate: gain_result.tax_rate,
        tax_class: gain_result.tax_class,
        is_grandfathered: gain_result.is_grandfathered,
        fmv_nav: deemed.fmv_nav,
        total_fmv: deemed.total_fmv,
    })
}

/// Returns `true` when a classification result is slab-taxed.
#[must_use]
pub fn is_slab_taxed(tax_kind: TaxKind) -> bool {
    matches!(tax_kind, TaxKind::Slab)
}
