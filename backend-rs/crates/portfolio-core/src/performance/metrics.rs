//! Performance metrics calculation (Invested, Current Value, Gains, Absolute Return, CAGR, XIRR).
//!
//! Provides comprehensive portfolio return analytics adhering to institutional financial standards:
//!
//! - **Absolute Return**: Net nominal gain as a percentage of total invested capital:
//!   $$\text{Absolute Return} = \frac{\text{Current Value} - \text{Invested Capital}}{\text{Invested Capital}}$$
//! - **CAGR (Compound Annual Growth Rate)**: Point-to-point geometric progression rate:
//!   $$\text{CAGR} = \left(\frac{\text{Current Value}}{\text{Invested Capital}}\right)^{\frac{365.25}{\text{days}}} - 1$$
//! - **XIRR (Internal Rate of Return)**: Cash-flow-weighted annualized return solving $NPV(r) = 0$.
//! - **Post-Tax Returns**: Calculates estimated unrealized tax liability using applicable tax slabs
//!   and derives net-of-tax portfolio value, post-tax absolute return, and post-tax XIRR.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};

use crate::error::PortfolioError;
use crate::holdings::Transaction;
use crate::performance::xirr::{CashFlow, calculate_xirr};
use crate::types::{AssetType, Money, Nav, Units};
use portfolio_exact::performance as exact_performance;

fn exact_ratio_to_decimal(ratio: portfolio_exact::arithmetic::Rate) -> Option<Decimal> {
    let numerator = Decimal::try_from_i128_with_scale(ratio.numerator, 0).ok()?;
    let denominator = Decimal::try_from_i128_with_scale(ratio.denominator, 0).ok()?;
    if denominator.is_zero() {
        return None;
    }
    Some(numerator / denominator)
}

fn exact_scaled_to_decimal(value: i128, scale: u32) -> Option<Decimal> {
    Decimal::try_from_i128_with_scale(value, scale)
        .ok()
        .map(|decimal| decimal.normalize())
}

/// Comprehensive performance metrics for a position, folio, or aggregated portfolio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerformanceMetrics {
    /// Total capital invested across active holding units.
    pub invested_amount: Money,
    /// Current gross market valuation (`units * current_nav`).
    pub current_value: Money,
    /// Total nominal capital gain or loss (`current_value - invested_amount`).
    pub total_gain: Money,
    /// Simple nominal percentage return (`total_gain / invested_amount`).
    pub absolute_return: Decimal,
    /// Annualized compound growth rate for multi-day single-investment spans.
    pub cagr: Option<Decimal>,
    /// Money-weighted annualized internal rate of return across all cash flows.
    pub xirr: Option<Decimal>,
    /// Annualized internal rate of return net of estimated unrealized capital gains tax.
    pub post_tax_xirr: Option<Decimal>,
    /// Absolute percentage return net of estimated unrealized capital gains tax.
    pub post_tax_absolute_return: Option<Decimal>,
    /// Estimated statutory tax liability on unrealized gains.
    pub estimated_tax: Option<Money>,
}

/// Decomposition of sequential return drag from nominal gross return to real purchasing-power return.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DragDecomposition {
    /// Nominal gross annualized internal rate of return across all cash flows.
    pub nominal_xirr: Option<Decimal>,
    /// Post-tax annualized internal rate of return.
    pub post_tax_xirr: Option<Decimal>,
    /// Drag attributed to Section 50AA debt gains slab taxation.
    pub debt_drag: Decimal,
    /// Drag attributed to Section 112A / 111A equity capital gains taxation.
    pub equity_drag: Decimal,
    /// Drag attributed to Health & Education Cess, surcharge, and expense overheads.
    pub cess_and_other_drag: Decimal,
    /// Drag attributed to CPI inflation eroding purchasing power.
    pub inflation_drag: Decimal,
    /// Total tax drag (nominal XIRR - post-tax XIRR).
    pub total_tax_drag: Decimal,
    /// Total overall drag from nominal gross XIRR to real post-tax XIRR.
    pub total_overall_drag: Decimal,
    /// Net real purchasing-power return after tax and inflation.
    pub real_post_tax_xirr: Option<Decimal>,
    /// Real spread over the real post-tax risk-free benchmark rate.
    pub benchmark_spread: Option<Decimal>,
}

/// Optional configuration and overrides for performance calculation.
#[derive(Debug, Clone, Default)]
pub struct PerformanceOptions {
    /// Explicit unit balance override (e.g. from CAMS/KFintech CAS statement).
    pub current_units_override: Option<Units>,
    /// Marginal tax slab applicable to the investor (e.g. `0.30` for 30%).
    pub tax_slab: Option<Decimal>,
    /// Asset class (MutualFund, Stock, etc.).
    pub asset_type: Option<AssetType>,
    /// Scheme or security name.
    pub asset_name: Option<String>,
    /// As-of evaluation date for valuation and XIRR terminal cash flow.
    pub as_of_date: Option<NaiveDate>,
}

impl PerformanceOptions {
    /// Creates a new default [`PerformanceOptions`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Builder method specifying an explicit active unit balance override.
    pub fn with_units_override(mut self, units: Units) -> Self {
        self.current_units_override = Some(units);
        self
    }

    /// Builder method specifying the investor's tax slab.
    pub fn with_tax_slab(mut self, slab: Decimal) -> Self {
        self.tax_slab = Some(slab);
        self
    }

    /// Builder method specifying the asset type.
    pub fn with_asset_type(mut self, asset_type: AssetType) -> Self {
        self.asset_type = Some(asset_type);
        self
    }

    /// Builder method specifying the asset name.
    pub fn with_asset_name(mut self, asset_name: impl Into<String>) -> Self {
        self.asset_name = Some(asset_name.into());
        self
    }

    /// Builder method specifying the valuation as-of date.
    pub fn with_as_of_date(mut self, date: NaiveDate) -> Self {
        self.as_of_date = Some(date);
        self
    }
}

/// Calculates absolute return: `(current_value - invested_amount) / invested_amount`.
///
/// Returns `Decimal::ZERO` if invested amount is zero or negative.
pub fn calculate_absolute_return(invested_amount: Money, current_value: Money) -> Decimal {
    if let (Some(invested_paise), Some(current_paise)) = (
        crate::tax::money_to_paise(invested_amount),
        crate::tax::money_to_paise(current_value),
    ) && let Ok(ratio) = exact_performance::absolute_return_ratio(invested_paise, current_paise)
        && let Some(value) = exact_ratio_to_decimal(ratio)
    {
        return value;
    }
    calculate_absolute_return_legacy(invested_amount, current_value)
}

/// Legacy decimal absolute-return implementation retained for out-of-domain
/// conversion or overflow fallback.
fn calculate_absolute_return_legacy(invested_amount: Money, current_value: Money) -> Decimal {
    if invested_amount.is_zero() || invested_amount.is_negative() {
        return Decimal::ZERO;
    }
    let gain = current_value - invested_amount;
    gain / invested_amount
}

/// Calculates Compound Annual Growth Rate (CAGR).
///
/// # Mathematical Formulation:
///
/// $$\text{CAGR} = \left(\frac{\text{current\_value}}{\text{invested\_amount}}\right)^{\frac{1}{\text{years}}} - 1$$
///
/// where $\text{years} = \frac{\text{end\_date} - \text{start\_date}}{365.25}$.
/// The 365.25 factor accounts for leap years over multi-year holding periods.
///
/// # Errors
/// - [`PortfolioError::InvalidTransaction`] if `invested_amount <= 0`, `current_value < 0`,
///   or `end_date <= start_date`.
pub fn calculate_cagr(
    invested_amount: Money,
    current_value: Money,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<Decimal, PortfolioError> {
    if invested_amount <= Money::ZERO {
        return Err(PortfolioError::InvalidTransaction {
            reason: "Invested amount must be greater than zero for CAGR calculation".to_string(),
        });
    }
    if current_value < Money::ZERO {
        return Err(PortfolioError::InvalidTransaction {
            reason: "Current value cannot be negative for CAGR calculation".to_string(),
        });
    }
    let diff_days = (end_date - start_date).num_days();
    if diff_days <= 0 {
        return Err(PortfolioError::InvalidTransaction {
            reason: "End date must be strictly after start date for CAGR calculation".to_string(),
        });
    }
    if current_value.is_zero() {
        return Ok(Decimal::from(-1));
    }

    let years = diff_days as f64 / 365.25;
    let inv_f64 = invested_amount
        .to_f64()
        .ok_or_else(|| PortfolioError::InvalidTransaction {
            reason: "Failed to convert invested_amount to f64".to_string(),
        })?;
    let cur_f64 = current_value
        .to_f64()
        .ok_or_else(|| PortfolioError::InvalidTransaction {
            reason: "Failed to convert current_value to f64".to_string(),
        })?;

    let ratio = cur_f64 / inv_f64;
    let cagr_f64 = ratio.powf(1.0 / years) - 1.0;

    let dec_cagr =
        Decimal::from_f64_retain(cagr_f64).ok_or_else(|| PortfolioError::InvalidTransaction {
            reason: "Failed to convert CAGR result to Decimal".to_string(),
        })?;

    let rounded = dec_cagr.round_dp(8).normalize();
    if rounded.is_zero() {
        Ok(Decimal::ZERO)
    } else {
        Ok(rounded)
    }
}

/// Calculates Fisher-deflated Real Post-Tax XIRR.
///
/// # Mathematical Formulation:
///
/// $$r_{\text{real}} = \frac{1 + r_{\text{post-tax}}}{1 + i_{\text{inflation}}} - 1$$
///
/// # Invariants & Error Safeguards:
/// - If nominal post-tax XIRR is `None` (undefined cash flows), returns `Ok(None)`.
/// - If deflator $1 + i_{\text{inflation}} \le 0$ ($i \le -100\%$), returns [`PortfolioError::InvalidTransaction`].
/// - Normalizes and rounds to 6 decimal places ($10^{-6}$ precision).
pub fn calculate_post_tax_real_xirr(
    nominal_post_tax_xirr: Option<Decimal>,
    cpi_inflation_rate: Decimal,
) -> Result<Option<Decimal>, PortfolioError> {
    if let Some(post_tax) = nominal_post_tax_xirr
        && let Some(post_tax_rate) = crate::tax::decimal_to_rate(post_tax)
        && let Some(inflation_rate) = crate::tax::decimal_to_rate(cpi_inflation_rate)
        && let Ok(real_rate) =
            exact_performance::real_post_tax_return(post_tax_rate, inflation_rate)
        && let Ok(scaled) = exact_performance::rate_scaled_even(real_rate, 1_000_000)
        && let Some(value) = exact_scaled_to_decimal(scaled, 6)
    {
        return Ok(Some(value));
    }
    if nominal_post_tax_xirr.is_none() {
        return Ok(None);
    }
    calculate_post_tax_real_xirr_legacy(nominal_post_tax_xirr, cpi_inflation_rate)
}

/// Legacy decimal real post-tax XIRR retained for out-of-domain conversion or
/// overflow fallback and validation errors.
fn calculate_post_tax_real_xirr_legacy(
    nominal_post_tax_xirr: Option<Decimal>,
    cpi_inflation_rate: Decimal,
) -> Result<Option<Decimal>, PortfolioError> {
    let Some(post_tax) = nominal_post_tax_xirr else {
        return Ok(None);
    };
    let divisor = Decimal::ONE + cpi_inflation_rate;
    if divisor <= Decimal::ZERO {
        return Err(PortfolioError::InvalidTransaction {
            reason: format!(
                "CPI inflation rate {} results in non-positive deflator (1 + i <= 0)",
                cpi_inflation_rate
            ),
        });
    }
    let real = ((Decimal::ONE + post_tax) / divisor) - Decimal::ONE;
    Ok(Some(real.round_dp(6).normalize()))
}

/// Computes a closed-form proportional decomposition of return drags from nominal to real purchasing power.
///
/// # Mathematical Invariants:
/// Enforces the exact identity:
/// $$\text{XIRR}_{\text{nominal}} - (\text{debt\_drag} + \text{equity\_drag} + \text{cess\_drag} + \text{inflation\_drag}) \equiv \text{XIRR}_{\text{real}}$$
///
/// Intermediate tax drags are apportioned proportionally from total tax drag
/// $\Delta_{\text{tax}} = \text{XIRR}_{\text{nominal}} - \text{XIRR}_{\text{post-tax}}$ based on
/// the relative proportions of statutory debt tax (Section 50AA), equity tax (Section 112A/111A),
/// and cess/expenses.
pub fn calculate_drag_attribution(
    nominal_xirr: Option<Decimal>,
    post_tax_xirr: Option<Decimal>,
    debt_tax: Money,
    equity_tax: Money,
    cess_and_other_tax: Money,
    cpi_inflation_rate: Decimal,
    risk_free_nominal_rate: Option<Decimal>,
) -> Result<DragDecomposition, PortfolioError> {
    calculate_drag_attribution_with_slab(
        nominal_xirr,
        post_tax_xirr,
        debt_tax,
        equity_tax,
        cess_and_other_tax,
        cpi_inflation_rate,
        risk_free_nominal_rate,
        Decimal::from_str_exact("0.30").unwrap_or(Decimal::ZERO),
    )
}

/// Builds exact rational drag-attribution inputs from production decimal values.
fn exact_drag_input(
    nominal_xirr: Option<Decimal>,
    post_tax_xirr: Option<Decimal>,
    taxes: [Money; 3],
    cpi_inflation_rate: Decimal,
    risk_free_nominal_rate: Option<Decimal>,
    tax_slab: Decimal,
) -> Option<portfolio_exact::performance::DragAttributionInput> {
    let [debt_tax, equity_tax, cess_and_other_tax] = taxes;
    Some(portfolio_exact::performance::DragAttributionInput {
        nominal_xirr: match nominal_xirr {
            Some(value) => Some(crate::tax::decimal_to_rate(value)?),
            None => None,
        },
        post_tax_xirr: match post_tax_xirr {
            Some(value) => Some(crate::tax::decimal_to_rate(value)?),
            None => None,
        },
        debt_tax: crate::tax::money_to_paise(debt_tax)?,
        equity_tax: crate::tax::money_to_paise(equity_tax)?,
        cess_and_other_tax: crate::tax::money_to_paise(cess_and_other_tax)?,
        cpi_inflation: crate::tax::decimal_to_rate(cpi_inflation_rate)?,
        tax_slab: crate::tax::decimal_to_rate(tax_slab)?,
        risk_free_nominal_rate: match risk_free_nominal_rate {
            Some(value) => Some(crate::tax::decimal_to_rate(value)?),
            None => None,
        },
    })
}

fn drag_decomposition_from_exact(
    nominal_xirr: Option<Decimal>,
    post_tax_xirr: Option<Decimal>,
    scaled: portfolio_exact::performance::DragAttributionScaled,
) -> Option<DragDecomposition> {
    let real_post_tax_xirr = match scaled.real_post_tax_xirr {
        Some(value) => Some(exact_scaled_to_decimal(value, 6)?),
        None => None,
    };
    let benchmark_spread = match scaled.benchmark_spread {
        Some(value) => Some(exact_scaled_to_decimal(value, 6)?),
        None => None,
    };
    Some(DragDecomposition {
        nominal_xirr,
        post_tax_xirr,
        debt_drag: exact_scaled_to_decimal(scaled.debt_drag, 6)?,
        equity_drag: exact_scaled_to_decimal(scaled.equity_drag, 6)?,
        cess_and_other_drag: exact_scaled_to_decimal(scaled.cess_and_other_drag, 6)?,
        inflation_drag: exact_scaled_to_decimal(scaled.inflation_drag, 6)?,
        total_tax_drag: exact_scaled_to_decimal(scaled.total_tax_drag, 6)?,
        total_overall_drag: exact_scaled_to_decimal(scaled.total_overall_drag, 6)?,
        real_post_tax_xirr,
        benchmark_spread,
    })
}

/// Computes drag attribution with an explicit marginal `tax_slab` (e.g. `0.30` for 30%).
///
/// Delegates in-domain rational components to the exact performance kernel and
/// falls back to the legacy decimal path for out-of-domain conversions or
/// overflow. Computes `inflation_drag = post_tax_xirr - real_post_tax_xirr` even
/// when `nominal_xirr <= 0`.
#[allow(clippy::too_many_arguments)]
pub fn calculate_drag_attribution_with_slab(
    nominal_xirr: Option<Decimal>,
    post_tax_xirr: Option<Decimal>,
    debt_tax: Money,
    equity_tax: Money,
    cess_and_other_tax: Money,
    cpi_inflation_rate: Decimal,
    risk_free_nominal_rate: Option<Decimal>,
    tax_slab: Decimal,
) -> Result<DragDecomposition, PortfolioError> {
    if let Some(input) = exact_drag_input(
        nominal_xirr,
        post_tax_xirr,
        [debt_tax, equity_tax, cess_and_other_tax],
        cpi_inflation_rate,
        risk_free_nominal_rate,
        tax_slab,
    ) && let Ok(scaled) = exact_performance::drag_attribution(input)
        && let Some(decomposition) =
            drag_decomposition_from_exact(nominal_xirr, post_tax_xirr, scaled)
    {
        return Ok(decomposition);
    }
    calculate_drag_attribution_with_slab_legacy(
        nominal_xirr,
        post_tax_xirr,
        debt_tax,
        equity_tax,
        cess_and_other_tax,
        cpi_inflation_rate,
        risk_free_nominal_rate,
        tax_slab,
    )
}

/// Legacy decimal drag-attribution implementation retained for out-of-domain
/// conversion, overflow, and validation-error fallback.
#[allow(clippy::too_many_arguments)]
fn calculate_drag_attribution_with_slab_legacy(
    nominal_xirr: Option<Decimal>,
    post_tax_xirr: Option<Decimal>,
    debt_tax: Money,
    equity_tax: Money,
    cess_and_other_tax: Money,
    cpi_inflation_rate: Decimal,
    risk_free_nominal_rate: Option<Decimal>,
    tax_slab: Decimal,
) -> Result<DragDecomposition, PortfolioError> {
    let real_post_tax_xirr = calculate_post_tax_real_xirr(post_tax_xirr, cpi_inflation_rate)?;

    let (debt_drag, equity_drag, cess_drag, inflation_drag) =
        match (nominal_xirr, post_tax_xirr, real_post_tax_xirr) {
            (Some(nom), Some(pt), Some(real)) => {
                let total_tax_drag = (nom - pt).max(Decimal::ZERO);
                let total_tax = debt_tax + equity_tax + cess_and_other_tax;

                let (d_drag, eq_drag, c_drag) = if total_tax.is_positive()
                    && total_tax_drag.is_sign_positive()
                    && !total_tax_drag.is_zero()
                {
                    let d_ratio = debt_tax / total_tax;
                    let eq_ratio = equity_tax / total_tax;
                    let d_drag = (total_tax_drag * d_ratio).round_dp(6);
                    let eq_drag = (total_tax_drag * eq_ratio).round_dp(6);
                    let c_drag = (total_tax_drag - d_drag - eq_drag).round_dp(6);
                    (d_drag, eq_drag, c_drag)
                } else {
                    (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO)
                };

                let inf_drag = (pt - real).round_dp(6);
                (d_drag, eq_drag, c_drag, inf_drag)
            }
            _ => (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO, Decimal::ZERO),
        };

    // Risk-free benchmark comparison using configurable marginal tax slab
    let benchmark_spread =
        if let (Some(real), Some(rf_nom)) = (real_post_tax_xirr, risk_free_nominal_rate) {
            let retention = (Decimal::ONE - tax_slab).max(Decimal::ZERO);
            let rf_post_tax = rf_nom * retention;
            let rf_real = calculate_post_tax_real_xirr(Some(rf_post_tax), cpi_inflation_rate)?
                .unwrap_or(Decimal::ZERO);
            Some((real - rf_real).round_dp(6))
        } else {
            None
        };

    let total_tax_drag = match (nominal_xirr, post_tax_xirr) {
        (Some(nom), Some(pt)) if nom > Decimal::ZERO => (nom - pt).max(Decimal::ZERO).round_dp(6),
        _ => Decimal::ZERO,
    };

    let total_overall_drag = match (nominal_xirr, real_post_tax_xirr) {
        (Some(nom), Some(real)) => (nom - real).round_dp(6),
        _ => total_tax_drag,
    };

    Ok(DragDecomposition {
        nominal_xirr,
        post_tax_xirr,
        debt_drag,
        equity_drag,
        cess_and_other_drag: cess_drag,
        inflation_drag,
        total_tax_drag,
        total_overall_drag,
        real_post_tax_xirr,
        benchmark_spread,
    })
}

/// Aggregates performance metrics for a given set of transactions and current valuation price.
///
/// # Return Computation Process:
/// 1. Resolves active units using options override or [`crate::holdings::get_latest_units`].
/// 2. If active units are zero or negative, computes realized XIRR across past cash flows
///    and sets current holding values to zero.
/// 3. Computes active invested capital via FIFO tax lot cost basis (`units * purchase_nav`).
/// 4. Computes gross market value, nominal gain, absolute return, and CAGR.
/// 5. Constructs dated cash flows including a terminal cash flow `+current_value` at `as_of_date`
///    and solves for annualized XIRR.
/// 6. If tax slab and asset details are provided, calculates estimated unrealized capital gains tax,
///    post-tax valuation, post-tax absolute return, and post-tax XIRR.
pub fn get_metrics(
    transactions: &[Transaction],
    current_price: Nav,
    options: Option<PerformanceOptions>,
) -> PerformanceMetrics {
    let current_units = options
        .as_ref()
        .and_then(|o| o.current_units_override)
        .unwrap_or_else(|| crate::holdings::get_latest_units(transactions));

    if current_units.is_zero() || current_units.is_negative() {
        let flows: Vec<CashFlow> = transactions
            .iter()
            .map(super::super::holdings::Transaction::to_cash_flow)
            .collect();
        let xirr = calculate_xirr(&flows).ok();

        return PerformanceMetrics {
            invested_amount: Money::ZERO,
            current_value: Money::ZERO,
            total_gain: Money::ZERO,
            absolute_return: Decimal::ZERO,
            cagr: None,
            xirr,
            post_tax_xirr: xirr,
            post_tax_absolute_return: None,
            estimated_tax: None,
        };
    }

    let current_value = current_price * current_units;

    // Calculate invested amount from active FIFO tax lots
    let (active_lots, _) = crate::holdings::process_fifo_lots(transactions);
    let active_lot_units: Units = active_lots.iter().map(|l| l.remaining_units).sum();

    let invested_amount = if active_lot_units.is_positive() {
        let fifo_cost: Money = active_lots
            .iter()
            .map(|lot| lot.remaining_units * lot.purchase_nav)
            .sum();

        // If units were overridden and differ from active lots, pro-rate cost
        if current_units == active_lot_units {
            fifo_cost
        } else {
            let ratio = (current_units / active_lot_units).unwrap_or(Decimal::ONE);
            fifo_cost * ratio
        }
    } else {
        Money::ZERO
    };

    let total_gain = current_value - invested_amount;
    let absolute_return = calculate_absolute_return(invested_amount, current_value);

    let first_date = transactions.iter().map(|t| t.date).min();
    let last_date = transactions.iter().map(|t| t.date).max();
    let as_of_date = options
        .as_ref()
        .and_then(|o| o.as_of_date)
        .or(last_date)
        .unwrap_or_default();

    let cagr = if let Some(start) = first_date {
        if start < as_of_date && invested_amount.is_positive() {
            calculate_cagr(invested_amount, current_value, start, as_of_date).ok()
        } else {
            None
        }
    } else {
        None
    };

    let mut flows: Vec<CashFlow> = transactions
        .iter()
        .map(super::super::holdings::Transaction::to_cash_flow)
        .collect();

    if current_value.is_positive() {
        flows.push(CashFlow::new(as_of_date, current_value.to_decimal()));
    }

    let xirr = calculate_xirr(&flows).ok();

    let mut estimated_tax = None;
    let mut post_tax_xirr = None;
    let mut post_tax_absolute_return = None;

    if let Some(PerformanceOptions {
        tax_slab: Some(tax_slab),
        asset_type: Some(asset_type),
        asset_name: Some(asset_name),
        ..
    }) = options.as_ref()
    {
        let est_tax = crate::tax::calculate_unrealized_tax(
            asset_name,
            *asset_type,
            transactions,
            current_price,
            *tax_slab,
            Some(as_of_date),
            None,
        );
        estimated_tax = Some(est_tax);
        let post_tax_val = if let (Some(current_paise), Some(tax_paise)) = (
            crate::tax::money_to_paise(current_value),
            crate::tax::money_to_paise(est_tax),
        ) && let Ok(value) =
            exact_performance::post_tax_value(current_paise, tax_paise)
            && let Some(money) = crate::holdings::exact_money(value)
        {
            money
        } else if current_value > est_tax {
            current_value - est_tax
        } else {
            Money::ZERO
        };
        post_tax_absolute_return = Some(calculate_absolute_return(invested_amount, post_tax_val));

        let mut post_tax_flows: Vec<CashFlow> = transactions
            .iter()
            .map(super::super::holdings::Transaction::to_cash_flow)
            .collect();
        if post_tax_val.is_positive() {
            post_tax_flows.push(CashFlow::new(as_of_date, post_tax_val.to_decimal()));
        }
        post_tax_xirr = calculate_xirr(&post_tax_flows).ok();
    }

    PerformanceMetrics {
        invested_amount,
        current_value,
        total_gain,
        absolute_return,
        cagr,
        xirr,
        post_tax_xirr,
        post_tax_absolute_return,
        estimated_tax,
    }
}

/// Day-over-day portfolio valuation change summary.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DayChangeSummary {
    /// Total rupee change (`sum(units * (current_nav - previous_nav))`).
    pub day_change: Money,
    /// Percentage change relative to previous day's total value.
    pub day_change_pct: f64,
    /// Previous day's total portfolio value.
    pub previous_total_value: Money,
}

/// Computes the aggregate day-over-day change from `(units, current_nav, previous_nav)` tuples.
pub fn compute_day_change(items: &[(crate::types::Units, Nav, Nav)]) -> DayChangeSummary {
    let mut day_change = Money::ZERO;
    let mut previous_total_value = Money::ZERO;

    for &(units, current_nav, previous_nav) in items {
        if units.is_positive() && previous_nav.is_positive() {
            day_change += Money::new(
                units.as_decimal() * (current_nav.as_decimal() - previous_nav.as_decimal()),
            );
            previous_total_value += units * previous_nav;
        }
    }

    let day_change_pct = if previous_total_value.is_positive() {
        let ratio =
            (day_change.as_decimal() / previous_total_value.as_decimal()) * Decimal::from(100);
        ratio.to_f64().unwrap_or(0.0)
    } else {
        0.0
    };

    DayChangeSummary {
        day_change,
        day_change_pct,
        previous_total_value,
    }
}

/// Summary of portfolio valuation excluding cash-futures arbitrage funds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExArbitrageSummary {
    /// Total portfolio value including arbitrage funds.
    pub total_value: Money,
    /// Value of arbitrage funds excluded.
    pub arbitrage_value: Money,
    /// Portfolio value excluding arbitrage funds.
    pub ex_arbitrage_value: Money,
    /// Total invested amount excluding arbitrage funds.
    pub ex_arbitrage_invested: Money,
}

/// Computes portfolio totals excluding arbitrage schemes (identified by `is_arbitrage` flag).
///
/// Input slice elements are `(current_value, invested_amount, is_arbitrage)`.
pub fn compute_ex_arbitrage_summary(items: &[(Money, Money, bool)]) -> ExArbitrageSummary {
    let mut total_value = Money::ZERO;
    let mut arbitrage_value = Money::ZERO;
    let mut ex_arbitrage_value = Money::ZERO;
    let mut ex_arbitrage_invested = Money::ZERO;

    for &(val, inv, is_arb) in items {
        total_value += val;
        if is_arb {
            arbitrage_value += val;
        } else {
            ex_arbitrage_value += val;
            ex_arbitrage_invested += inv;
        }
    }

    ExArbitrageSummary {
        total_value,
        arbitrage_value,
        ex_arbitrage_value,
        ex_arbitrage_invested,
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

    fn money(s: &str) -> Money {
        Money::from_str(s).expect("valid money")
    }

    fn units(s: &str) -> Units {
        Units::from_str(s).expect("valid units")
    }

    fn nav(s: &str) -> Nav {
        Nav::from_str(s).expect("valid nav")
    }

    #[test]
    fn test_cagr_multi_year_single_investment() {
        // 10,000 invested on 2020-01-01, value 14,641 on 2024-01-01 (4 years = 1461 days / 365.25 = 4.0 years)
        // 10,000 * 1.1^4 = 14,641 -> exactly 10% CAGR
        let cagr = calculate_cagr(
            money("10000"),
            money("14641"),
            date(2020, 1, 1),
            date(2024, 1, 1),
        )
        .expect("CAGR calculation should succeed");

        assert_eq!(cagr, dec("0.1"));
    }

    #[test]
    fn test_cagr_two_year_approximate() {
        // 100 invested on 2022-01-01, value 121 on 2024-01-01
        let cagr = calculate_cagr(
            money("100"),
            money("121"),
            date(2022, 1, 1),
            date(2024, 1, 1),
        )
        .expect("CAGR calculation should succeed");

        // Approximately 10%
        let diff = (cagr - dec("0.10")).abs();
        assert!(diff < dec("0.001"), "CAGR diff was {diff}");
    }

    #[test]
    fn test_cagr_edge_cases() {
        // Zero invested amount -> error
        assert!(matches!(
            calculate_cagr(
                Money::ZERO,
                money("100"),
                date(2023, 1, 1),
                date(2024, 1, 1)
            ),
            Err(PortfolioError::InvalidTransaction { .. })
        ));

        // Negative current value -> error
        assert!(matches!(
            calculate_cagr(
                money("100"),
                money("-50"),
                date(2023, 1, 1),
                date(2024, 1, 1)
            ),
            Err(PortfolioError::InvalidTransaction { .. })
        ));

        // End date <= start date -> error
        assert!(matches!(
            calculate_cagr(
                money("100"),
                money("110"),
                date(2024, 1, 1),
                date(2023, 1, 1)
            ),
            Err(PortfolioError::InvalidTransaction { .. })
        ));
        assert!(matches!(
            calculate_cagr(
                money("100"),
                money("110"),
                date(2024, 1, 1),
                date(2024, 1, 1)
            ),
            Err(PortfolioError::InvalidTransaction { .. })
        ));

        // Zero current value -> 100% loss (-1)
        let total_loss = calculate_cagr(
            money("100"),
            Money::ZERO,
            date(2023, 1, 1),
            date(2024, 1, 1),
        )
        .expect("Zero current value should return -1");
        assert_eq!(total_loss, dec("-1"));
    }

    #[test]
    fn test_absolute_return() {
        assert_eq!(
            calculate_absolute_return(money("100"), money("150")),
            dec("0.5")
        );
        assert_eq!(
            calculate_absolute_return(money("100"), money("80")),
            dec("-0.2")
        );
        assert_eq!(
            calculate_absolute_return(Money::ZERO, money("100")),
            Decimal::ZERO
        );
    }

    #[test]
    fn test_performance_metrics_single_buy_with_as_of_date() {
        use crate::holdings::TransactionType;

        let tx = Transaction::new(
            "tx-1",
            date(2023, 1, 1),
            TransactionType::Purchase,
            money("10000"),
            units("100"),
            nav("100"),
            units("100"),
        );

        // Without as_of_date, single buy defaults to tx.date, so XIRR has identical dates and returns None
        let metrics_no_date = get_metrics(std::slice::from_ref(&tx), nav("120"), None);
        assert_eq!(metrics_no_date.invested_amount, money("10000"));
        assert_eq!(metrics_no_date.current_value, money("12000"));
        assert_eq!(metrics_no_date.total_gain, money("2000"));
        assert_eq!(metrics_no_date.absolute_return, dec("0.2"));
        assert_eq!(metrics_no_date.xirr, None);

        // With explicit as_of_date 1 year later, XIRR and CAGR are calculated accurately
        let options = PerformanceOptions::new().with_as_of_date(date(2024, 1, 1));
        let metrics = get_metrics(&[tx], nav("120"), Some(options));
        assert_eq!(metrics.invested_amount, money("10000"));
        assert_eq!(metrics.current_value, money("12000"));
        assert_eq!(metrics.total_gain, money("2000"));
        assert_eq!(metrics.absolute_return, dec("0.2"));
        assert_eq!(metrics.xirr, Some(dec("0.2")));
        assert!(metrics.cagr.is_some());
    }

    #[test]
    fn test_performance_metrics_with_tax_slab_and_post_tax() {
        use crate::holdings::TransactionType;

        let tx = Transaction::new(
            "tx-1",
            date(2023, 1, 1),
            TransactionType::Purchase,
            money("10000"),
            units("100"),
            nav("100"),
            units("100"),
        );

        let options = PerformanceOptions::new()
            .with_as_of_date(date(2024, 1, 1))
            .with_tax_slab(dec("0.30"))
            .with_asset_type(AssetType::MutualFund)
            .with_asset_name("Test Equity Scheme");

        let metrics = get_metrics(&[tx], nav("150"), Some(options));

        // Invested: 10,000; Current Value: 15,000; Unrealized Gain: 5,000
        assert_eq!(metrics.invested_amount, money("10000"));
        assert_eq!(metrics.current_value, money("15000"));
        assert_eq!(metrics.total_gain, money("5000"));
        assert_eq!(metrics.absolute_return, dec("0.5"));
        assert_eq!(metrics.xirr, Some(dec("0.5")));

        // Post-tax metrics
        // Gain = 5,000; LTCG rate (pre-budget 2024) = 10% -> Tax = 500 + 4% cess = 520
        // Post-tax value = 14,480 -> Post-tax return = 44.80% (0.448)
        assert_eq!(metrics.estimated_tax, Some(money("520")));
        assert_eq!(metrics.post_tax_absolute_return, Some(dec("0.448")));
        assert_eq!(metrics.post_tax_xirr, Some(dec("0.448")));
    }

    #[test]
    fn test_performance_metrics_zero_units_returns_empty() {
        let metrics = get_metrics(&[], nav("100"), None);
        assert_eq!(metrics.invested_amount, Money::ZERO);
        assert_eq!(metrics.current_value, Money::ZERO);
        assert_eq!(metrics.total_gain, Money::ZERO);
        assert_eq!(metrics.absolute_return, Decimal::ZERO);
        assert_eq!(metrics.cagr, None);
        assert_eq!(metrics.xirr, None);
        assert_eq!(metrics.post_tax_xirr, None);
        assert_eq!(metrics.post_tax_absolute_return, None);
        assert_eq!(metrics.estimated_tax, None);
    }

    #[test]
    fn test_performance_metrics_serde_camel_case_parity() {
        use crate::holdings::TransactionType;

        let tx = Transaction::new(
            "tx-1",
            date(2023, 1, 1),
            TransactionType::Purchase,
            money("10000"),
            units("100"),
            nav("100"),
            units("100"),
        );
        let options = PerformanceOptions::new()
            .with_as_of_date(date(2024, 1, 1))
            .with_tax_slab(dec("0.30"))
            .with_asset_type(AssetType::MutualFund)
            .with_asset_name("Test Equity Scheme");

        let metrics = get_metrics(&[tx], nav("150"), Some(options));
        let json = serde_json::to_string(&metrics).expect("serialization should succeed");

        // Verify camelCase JSON keys
        assert!(json.contains("\"investedAmount\":"));
        assert!(json.contains("\"currentValue\":"));
        assert!(json.contains("\"totalGain\":"));
        assert!(json.contains("\"absoluteReturn\":"));
        assert!(json.contains("\"cagr\":"));
        assert!(json.contains("\"xirr\":"));
        assert!(json.contains("\"postTaxXirr\":"));
        assert!(json.contains("\"postTaxAbsoluteReturn\":"));
        assert!(json.contains("\"estimatedTax\":"));

        // Roundtrip deserialization
        let deserialized: PerformanceMetrics =
            serde_json::from_str(&json).expect("deserialization should succeed");
        assert_eq!(deserialized, metrics);
    }

    #[test]
    fn test_calculate_post_tax_real_xirr_success() {
        // Post-tax 14.0% with 6.0% inflation -> (1.14 / 1.06) - 1 = 0.075471698... -> 0.075472
        let real = calculate_post_tax_real_xirr(Some(dec("0.14")), dec("0.06"))
            .expect("should calculate")
            .expect("should be some");
        assert_eq!(real, dec("0.075472"));
    }

    #[test]
    fn test_calculate_post_tax_real_xirr_none_input() {
        let result = calculate_post_tax_real_xirr(None, dec("0.06")).expect("should succeed");
        assert_eq!(result, None);
    }

    #[test]
    fn test_calculate_post_tax_real_xirr_degenerate_deflator() {
        // -1.0 means 1 + i = 0 -> error
        let err = calculate_post_tax_real_xirr(Some(dec("0.10")), dec("-1.0"));
        assert!(matches!(
            err,
            Err(PortfolioError::InvalidTransaction { .. })
        ));

        // -1.5 means 1 + i < 0 -> error
        let err2 = calculate_post_tax_real_xirr(Some(dec("0.10")), dec("-1.5"));
        assert!(matches!(
            err2,
            Err(PortfolioError::InvalidTransaction { .. })
        ));
    }

    #[test]
    fn test_calculate_drag_attribution_exact_identity() {
        let nom_val = dec("0.182");
        let nominal = Some(nom_val); // 18.2%
        let post_tax = Some(dec("0.140")); // 14.0% -> total tax drag = 0.042
        let debt_tax = money("3000"); // 30% of 10,000
        let equity_tax = money("6000"); // 60% of 10,000
        let cess_tax = money("1000"); // 10% of 10,000
        let inflation = dec("0.06"); // 6% inflation
        let rf = Some(dec("0.065")); // 6.5% risk-free nominal

        let drag = calculate_drag_attribution(
            nominal, post_tax, debt_tax, equity_tax, cess_tax, inflation, rf,
        )
        .expect("drag attribution should succeed");

        assert_eq!(drag.nominal_xirr, nominal);
        assert_eq!(drag.debt_drag, dec("0.0126")); // 0.042 * 0.3
        assert_eq!(drag.equity_drag, dec("0.0252")); // 0.042 * 0.6
        assert_eq!(drag.cess_and_other_drag, dec("0.0042")); // 0.042 * 0.1
        let tax_sum = drag.debt_drag + drag.equity_drag + drag.cess_and_other_drag;
        assert_eq!(tax_sum, dec("0.042"));

        let real = drag.real_post_tax_xirr.expect("real xirr present");
        assert_eq!(real, dec("0.075472"));

        // Invariant: nominal - sum(drags) == real (within rounding bounds Delta <= 10^-6)
        let total_drags =
            drag.debt_drag + drag.equity_drag + drag.cess_and_other_drag + drag.inflation_drag;
        let delta = (nom_val - total_drags - real).abs();
        assert!(
            delta <= dec("0.000001"),
            "Drag identity violated: delta = {delta}"
        );
        assert!(drag.benchmark_spread.is_some());
    }

    #[test]
    fn test_compute_day_change_positive_and_zero() {
        let items = vec![
            (
                crate::types::Units::from_str("100").unwrap(),
                Nav::from_str("110").unwrap(),
                Nav::from_str("100").unwrap(),
            ),
            (
                crate::types::Units::from_str("50").unwrap(),
                Nav::from_str("90").unwrap(),
                Nav::from_str("100").unwrap(),
            ),
        ];
        let summary = compute_day_change(&items);
        // 100*(110-100) + 50*(90-100) = 1000 - 500 = 500
        assert_eq!(summary.day_change, money("500"));
        assert_eq!(summary.previous_total_value, money("15000"));
        assert!((summary.day_change_pct - (500.0 / 15000.0 * 100.0)).abs() < 1e-6);

        let empty_summary = compute_day_change(&[]);
        assert_eq!(empty_summary.day_change, Money::ZERO);
        assert_eq!(empty_summary.day_change_pct, 0.0);
    }

    #[test]
    fn test_compute_ex_arbitrage_summary() {
        let items = vec![
            (money("100000"), money("80000"), false),
            (money("50000"), money("45000"), true),
        ];
        let summary = compute_ex_arbitrage_summary(&items);
        assert_eq!(summary.total_value, money("150000"));
        assert_eq!(summary.arbitrage_value, money("50000"));
        assert_eq!(summary.ex_arbitrage_value, money("100000"));
        assert_eq!(summary.ex_arbitrage_invested, money("80000"));
    }

    #[test]
    fn legacy_metric_fallbacks_and_drag_paths() {
        assert_eq!(
            exact_ratio_to_decimal(portfolio_exact::arithmetic::Rate {
                numerator: 1,
                denominator: 0,
            }),
            None
        );
        assert_eq!(
            calculate_absolute_return_legacy(money("100"), money("110")),
            dec("0.1")
        );
        assert_eq!(
            calculate_absolute_return_legacy(Money::ZERO, money("110")),
            Decimal::ZERO
        );
        assert_eq!(
            calculate_absolute_return_legacy(money("-1"), money("110")),
            Decimal::ZERO
        );
        assert_eq!(
            calculate_post_tax_real_xirr_legacy(None, dec("0.06")).unwrap(),
            None
        );
        let real = calculate_post_tax_real_xirr_legacy(Some(dec("0.10")), dec("0.05"))
            .unwrap()
            .expect("real");
        assert!(real > dec("0.04"));

        let none_drag = calculate_drag_attribution_with_slab(
            None,
            None,
            Money::ZERO,
            Money::ZERO,
            Money::ZERO,
            dec("0.05"),
            None,
            dec("0.30"),
        )
        .expect("drag");
        assert_eq!(none_drag.total_tax_drag, Decimal::ZERO);
        assert_eq!(none_drag.total_overall_drag, Decimal::ZERO);

        let fallback = calculate_drag_attribution_with_slab(
            Some(dec("0.18")),
            Some(dec("0.14")),
            money("3000"),
            money("6000"),
            money("1000"),
            dec("-2"),
            Some(dec("0.06")),
            dec("0.30"),
        );
        assert!(fallback.is_err());

        let legacy = calculate_drag_attribution_with_slab_legacy(
            Some(dec("0.18")),
            Some(dec("0.14")),
            money("3000"),
            money("6000"),
            money("1000"),
            dec("0.06"),
            Some(dec("0.06")),
            dec("0.30"),
        )
        .expect("legacy drag");
        assert_eq!(legacy.debt_drag, dec("0.012"));
        assert!(legacy.benchmark_spread.is_some());

        let zero_tax_legacy = calculate_drag_attribution_with_slab_legacy(
            Some(dec("0.18")),
            Some(dec("0.14")),
            Money::ZERO,
            Money::ZERO,
            Money::ZERO,
            dec("0.06"),
            None,
            dec("0.30"),
        )
        .expect("zero tax drag");
        assert_eq!(zero_tax_legacy.debt_drag, Decimal::ZERO);
        assert!(zero_tax_legacy.benchmark_spread.is_none());

        let none_legacy = calculate_drag_attribution_with_slab_legacy(
            None,
            None,
            Money::ZERO,
            Money::ZERO,
            Money::ZERO,
            dec("0.06"),
            None,
            dec("0.30"),
        )
        .expect("none drag");
        assert_eq!(none_legacy.total_tax_drag, Decimal::ZERO);
    }

    #[test]
    fn empty_metrics_skip_cagr_and_current_flow() {
        let metrics = get_metrics(&[], Nav::ZERO, None);
        assert_eq!(metrics.invested_amount, Money::ZERO);
        assert_eq!(metrics.current_value, Money::ZERO);
        assert!(metrics.cagr.is_none());
        assert!(metrics.xirr.is_none());
    }
}

#[cfg(test)]
mod conformance_proptests_return {
    use super::*;
    use proptest::prelude::*;

    fn money(value: i64) -> Money {
        Money::new(Decimal::from_i128_with_scale(i128::from(value), 2))
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

        /// The exact absolute-return path agrees with the legacy decimal one.
        #[test]
        fn proptest_conformance_absolute_return(
            invested in 1_i64..1_000_000,
            current in 0_i64..1_000_000,
        ) {
            prop_assert_eq!(
                calculate_absolute_return(money(invested), money(current)),
                calculate_absolute_return_legacy(money(invested), money(current))
            );
        }
    }
}
