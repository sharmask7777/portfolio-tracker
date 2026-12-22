//! Exact performance ratios, post-tax valuation, cash-flow classification,
//! and XIRR guardrail kernels.
//!
//! All monetary values use checked `i128` paise arithmetic and all rates are
//! exact integer rationals from [`crate::arithmetic::Rate`]. The only
//! floating-point operation is the isolated [`crate::performance::clamp_xirr_rate`] guard over the
//! solver's already-computed finite `f64` result; no transcendental functions,
//! decimal arithmetic, allocation, or I/O occur in this module.

use crate::arithmetic::{KernelError, Paise, Rate, round_div_nearest_even};

/// XIRR holding-period threshold in days below which absolute return is used.
pub const XIRR_SHORT_DURATION_DAYS: i64 = 30;
/// Minimum allowed clamped XIRR rate (`-100%`).
pub const XIRR_MIN_RATE: f64 = -1.0;
/// Maximum allowed clamped XIRR rate (`+1000%`).
pub const XIRR_MAX_RATE: f64 = 10.0;
/// Output scale for rounded drag-attribution rates (6 decimal places).
pub const DRAG_RATE_SCALE: i128 = 1_000_000;

/// Exact rational performance result: `numerator / denominator`.
///
/// Uses the shared [`Rate`] shape with a strictly positive denominator for all
/// kernel-produced results.
pub type PerformanceRatio = Rate;

/// Decision produced by the XIRR guard kernel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XirrGuardDecision {
    /// Either total invested or total redeemed is non-positive, so the flow
    /// set cannot produce a valid XIRR.
    InvalidFlowDirections,
    /// Holding period is below 30 days; use the absolute-return ratio instead
    /// of annualizing.
    AbsoluteReturn,
    /// Holding period is at least 30 days; use the annualized solver branch.
    Annualized,
}

/// External bank-boundary direction of a transaction cash flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CashFlowDirection {
    /// Investor cash leaving the bank account (purchase, stamp duty, or other
    /// non-inflow transaction).
    Outflow,
    /// Investor cash returning to the bank account (redemption, sale, switch
    /// out, dividend payout, or reversal).
    Inflow,
    /// Internal scheme action (dividend reinvestment) that never crosses the
    /// investor bank boundary.
    DividendReinvestment,
}

/// Input scales for exact drag attribution over rounded six-decimal rates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragAttributionInput {
    /// Nominal annualized XIRR, if available.
    pub nominal_xirr: Option<Rate>,
    /// Post-tax annualized XIRR, if available.
    pub post_tax_xirr: Option<Rate>,
    /// Debt tax component in paise.
    pub debt_tax: Paise,
    /// Equity tax component in paise.
    pub equity_tax: Paise,
    /// Cess and other expense tax component in paise.
    pub cess_and_other_tax: Paise,
    /// CPI inflation rate as a rational rate.
    pub cpi_inflation: Rate,
    /// Marginal tax slab rate as a rational rate.
    pub tax_slab: Rate,
    /// Optional nominal risk-free benchmark rate.
    pub risk_free_nominal_rate: Option<Rate>,
}

/// Drag-attribution projections rounded to six decimal places and scaled by
/// `10^6` (`-103774` represents `-0.103774`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragAttributionScaled {
    /// Real post-tax XIRR scaled by `10^6`, when defined.
    pub real_post_tax_xirr: Option<i128>,
    /// Debt drag scaled by `10^6`.
    pub debt_drag: i128,
    /// Equity drag scaled by `10^6`.
    pub equity_drag: i128,
    /// Cess and other drag scaled by `10^6`.
    pub cess_and_other_drag: i128,
    /// Inflation drag scaled by `10^6`.
    pub inflation_drag: i128,
    /// Total tax drag scaled by `10^6`.
    pub total_tax_drag: i128,
    /// Total overall drag scaled by `10^6`.
    pub total_overall_drag: i128,
    /// Benchmark spread scaled by `10^6`, when defined.
    pub benchmark_spread: Option<i128>,
}

fn validate_rate(rate: Rate) -> Result<(), KernelError> {
    if rate.denominator == 0 {
        return Err(KernelError::DivisionByZero);
    }
    if rate.denominator < 0 {
        return Err(KernelError::OutOfDomain);
    }
    Ok(())
}

/// Computes the exact absolute-return ratio `(current - invested) / invested`.
///
/// Mirrors production semantics: non-positive invested capital yields the zero
/// ratio `0/1`; otherwise the numerator is `current - invested` and the
/// denominator is the positive invested amount.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] if `current - invested` overflows `i128`.
pub fn absolute_return_ratio(
    invested: Paise,
    current: Paise,
) -> Result<PerformanceRatio, KernelError> {
    if invested <= 0 {
        return Ok(Rate {
            numerator: 0,
            denominator: 1,
        });
    }
    let gain = current.checked_sub(invested).ok_or(KernelError::Overflow)?;
    Ok(Rate {
        numerator: gain,
        denominator: invested,
    })
}

/// Computes the post-tax value `max(current_value - estimated_tax, 0)` using the
/// production strict-positive comparison `current_value > estimated_tax`.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] when the checked subtraction overflows
/// `i128`.
pub fn post_tax_value(current_value: Paise, estimated_tax: Paise) -> Result<Paise, KernelError> {
    if current_value > estimated_tax {
        current_value
            .checked_sub(estimated_tax)
            .ok_or(KernelError::Overflow)
    } else {
        Ok(0)
    }
}

/// Returns `true` when a holding period below the 30-day threshold selects the
/// absolute-return guardrail branch.
#[must_use]
pub const fn should_use_absolute_return(holding_days: i64) -> bool {
    holding_days < XIRR_SHORT_DURATION_DAYS
}

/// Decides the XIRR guard branch from holding days and flow totals.
///
/// Non-positive totals on either side produce
/// [`XirrGuardDecision::InvalidFlowDirections`]; otherwise valid positive flows
/// select absolute return for `< 30` days and the annualized branch for
/// `>= 30` days.
#[must_use]
pub const fn xirr_guard(
    holding_days: i64,
    total_invested: Paise,
    total_redeemed: Paise,
) -> XirrGuardDecision {
    if total_invested <= 0 || total_redeemed <= 0 {
        XirrGuardDecision::InvalidFlowDirections
    } else if should_use_absolute_return(holding_days) {
        XirrGuardDecision::AbsoluteReturn
    } else {
        XirrGuardDecision::Annualized
    }
}

/// Clamps a finite solver rate into `[-1.0, 10.0]` (`-100%` to `+1000%`).
///
/// Non-finite values are rejected with [`KernelError::OutOfDomain`] rather than
/// silently producing a clamped or NaN result.
///
/// # Errors
///
/// Returns [`KernelError::OutOfDomain`] for `NaN` or infinite inputs.
pub fn clamp_xirr_rate(rate: f64) -> Result<f64, KernelError> {
    if !rate.is_finite() {
        return Err(KernelError::OutOfDomain);
    }
    if rate < XIRR_MIN_RATE {
        Ok(XIRR_MIN_RATE)
    } else if rate > XIRR_MAX_RATE {
        Ok(XIRR_MAX_RATE)
    } else {
        Ok(rate)
    }
}

/// Converts a transaction amount and direction into a signed external cash flow.
///
/// Dividend reinvestments contribute zero. Outflows are negative `-abs(amount)`
/// and inflows are positive `abs(amount)`.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] when magnitude conversion overflows
/// `i128` (for example `i128::MIN`).
pub fn external_cash_flow(
    amount: Paise,
    direction: CashFlowDirection,
) -> Result<Paise, KernelError> {
    match direction {
        CashFlowDirection::DividendReinvestment => Ok(0),
        CashFlowDirection::Inflow => amount.checked_abs().ok_or(KernelError::Overflow),
        CashFlowDirection::Outflow => {
            let magnitude = amount.checked_abs().ok_or(KernelError::Overflow)?;
            magnitude.checked_neg().ok_or(KernelError::Overflow)
        }
    }
}

/// Applies the Fisher-style post-tax real return
/// `(1 + post_tax) / (1 + inflation) - 1 = (post_tax - inflation) / (1 + inflation)`
/// exactly over rational rates.
///
/// # Errors
///
/// - [`KernelError::DivisionByZero`] or [`KernelError::OutOfDomain`] for invalid
///   rate denominators.
/// - [`KernelError::OutOfDomain`] when `1 + inflation <= 0`.
/// - [`KernelError::Overflow`] on checked arithmetic overflow.
pub fn real_post_tax_return(post_tax: Rate, inflation: Rate) -> Result<Rate, KernelError> {
    validate_rate(post_tax)?;
    validate_rate(inflation)?;
    let one_plus_inflation = inflation
        .denominator
        .checked_add(inflation.numerator)
        .ok_or(KernelError::Overflow)?;
    if one_plus_inflation <= 0 {
        return Err(KernelError::OutOfDomain);
    }
    let numerator = post_tax
        .numerator
        .checked_mul(inflation.denominator)
        .and_then(|left| {
            inflation
                .numerator
                .checked_mul(post_tax.denominator)
                .and_then(|right| left.checked_sub(right))
        })
        .ok_or(KernelError::Overflow)?;
    let denominator = post_tax
        .denominator
        .checked_mul(one_plus_inflation)
        .ok_or(KernelError::Overflow)?;
    Ok(Rate {
        numerator,
        denominator,
    })
}

/// Rounds an exact rational rate multiplied by `scale` to the nearest integer
/// with banker's rounding.
///
/// # Errors
///
/// Returns a [`KernelError`] for invalid denominators or checked overflow.
pub fn rate_scaled_even(rate: Rate, scale: i128) -> Result<i128, KernelError> {
    validate_rate(rate)?;
    let scaled = rate
        .numerator
        .checked_mul(scale)
        .ok_or(KernelError::Overflow)?;
    round_div_nearest_even(scaled, rate.denominator)
}

fn rate_from_scaled6(value: i128) -> Rate {
    Rate {
        numerator: value,
        denominator: DRAG_RATE_SCALE,
    }
}

fn rate_subtract(left: Rate, right: Rate) -> Result<Rate, KernelError> {
    validate_rate(left)?;
    validate_rate(right)?;
    let left_scaled = left
        .numerator
        .checked_mul(right.denominator)
        .ok_or(KernelError::Overflow)?;
    let right_scaled = right
        .numerator
        .checked_mul(left.denominator)
        .ok_or(KernelError::Overflow)?;
    let numerator = left_scaled
        .checked_sub(right_scaled)
        .ok_or(KernelError::Overflow)?;
    let denominator = left
        .denominator
        .checked_mul(right.denominator)
        .ok_or(KernelError::Overflow)?;
    Ok(Rate {
        numerator,
        denominator,
    })
}

fn rate_multiply(left: Rate, right: Rate) -> Result<Rate, KernelError> {
    validate_rate(left)?;
    validate_rate(right)?;
    let numerator = left
        .numerator
        .checked_mul(right.numerator)
        .ok_or(KernelError::Overflow)?;
    let denominator = left
        .denominator
        .checked_mul(right.denominator)
        .ok_or(KernelError::Overflow)?;
    Ok(Rate {
        numerator,
        denominator,
    })
}

fn rate_scale(rate: Rate) -> Result<i128, KernelError> {
    rate_scaled_even(rate, DRAG_RATE_SCALE)
}

fn tax_drag_components(
    raw_drag: Rate,
    input: &DragAttributionInput,
) -> Result<(i128, i128, i128), KernelError> {
    let total_tax = input
        .debt_tax
        .checked_add(input.equity_tax)
        .and_then(|sum| sum.checked_add(input.cess_and_other_tax))
        .ok_or(KernelError::Overflow)?;
    if total_tax <= 0 || raw_drag.numerator <= 0 {
        return Ok((0, 0, 0));
    }
    let debt_ratio = Rate {
        numerator: input.debt_tax,
        denominator: total_tax,
    };
    let equity_ratio = Rate {
        numerator: input.equity_tax,
        denominator: total_tax,
    };
    let debt_scaled = rate_scale(rate_multiply(raw_drag, debt_ratio)?)?;
    let equity_scaled = rate_scale(rate_multiply(raw_drag, equity_ratio)?)?;
    let remaining = rate_subtract(
        rate_subtract(raw_drag, rate_from_scaled6(debt_scaled))?,
        rate_from_scaled6(equity_scaled),
    )?;
    let cess_scaled = rate_scale(remaining)?;
    Ok((debt_scaled, equity_scaled, cess_scaled))
}

fn benchmark_spread_scaled(
    input: &DragAttributionInput,
    real_scaled: Option<i128>,
) -> Result<Option<i128>, KernelError> {
    let (Some(real_scaled), Some(risk_free)) = (real_scaled, input.risk_free_nominal_rate) else {
        return Ok(None);
    };
    validate_rate(input.tax_slab)?;
    let one = Rate {
        numerator: 1,
        denominator: 1,
    };
    let retention_raw = rate_subtract(one, input.tax_slab)?;
    let retention = if retention_raw.numerator < 0 {
        Rate {
            numerator: 0,
            denominator: 1,
        }
    } else {
        retention_raw
    };
    let risk_free_post_tax = rate_multiply(risk_free, retention)?;
    let risk_free_real = real_post_tax_return(risk_free_post_tax, input.cpi_inflation)?;
    let risk_free_real_scaled = rate_scale(risk_free_real)?;
    let spread = rate_scale(rate_subtract(
        rate_from_scaled6(real_scaled),
        rate_from_scaled6(risk_free_real_scaled),
    )?)?;
    Ok(Some(spread))
}

/// Computes exact rounded drag attribution components from rational inputs.
///
/// The output matches production's six-decimal rounding semantics, including
/// the `total_tax_drag = max(nominal - post_tax, 0)` rule and zero tax drag for
/// non-positive nominal XIRR.
///
/// # Errors
///
/// Returns a [`KernelError`] for invalid rate denominators or checked overflow.
pub fn drag_attribution(input: DragAttributionInput) -> Result<DragAttributionScaled, KernelError> {
    if let Some(rate) = input.nominal_xirr {
        validate_rate(rate)?;
    }
    if let Some(rate) = input.post_tax_xirr {
        validate_rate(rate)?;
    }
    if let Some(rate) = input.risk_free_nominal_rate {
        validate_rate(rate)?;
    }

    let real_scaled = match input.post_tax_xirr {
        Some(post_tax) => Some(rate_scale(real_post_tax_return(
            post_tax,
            input.cpi_inflation,
        )?)?),
        None => None,
    };

    let (debt_drag, equity_drag, cess_and_other_drag, inflation_drag) =
        match (input.nominal_xirr, input.post_tax_xirr, real_scaled) {
            (Some(nominal), Some(post_tax), Some(real_scaled)) => {
                let raw_drag = rate_subtract(nominal, post_tax)?;
                let (debt, equity, cess) = tax_drag_components(raw_drag, &input)?;
                let inflation =
                    rate_scale(rate_subtract(post_tax, rate_from_scaled6(real_scaled))?)?;
                (debt, equity, cess, inflation)
            }
            _ => (0, 0, 0, 0),
        };

    let total_tax_drag = match (input.nominal_xirr, input.post_tax_xirr) {
        (Some(nominal), Some(post_tax)) if nominal.numerator > 0 => {
            let difference = rate_subtract(nominal, post_tax)?;
            let positive = if difference.numerator > 0 {
                difference
            } else {
                Rate {
                    numerator: 0,
                    denominator: 1,
                }
            };
            rate_scale(positive)?
        }
        _ => 0,
    };

    let total_overall_drag = match (input.nominal_xirr, real_scaled) {
        (Some(nominal), Some(real_scaled)) => {
            rate_scale(rate_subtract(nominal, rate_from_scaled6(real_scaled))?)?
        }
        _ => total_tax_drag,
    };

    let benchmark_spread = benchmark_spread_scaled(&input, real_scaled)?;

    Ok(DragAttributionScaled {
        real_post_tax_xirr: real_scaled,
        debt_drag,
        equity_drag,
        cess_and_other_drag,
        inflation_drag,
        total_tax_drag,
        total_overall_drag,
        benchmark_spread,
    })
}
