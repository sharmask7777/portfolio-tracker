#![cfg(kani)]
#![allow(unreachable_pub)]
//! Kani scenario adapters and bounded properties for performance metrics,
//! post-tax values, cash-flow direction, drag attribution, and XIRR guardrails.
//!
//! Adapters call only `portfolio_exact` integer/rational/guard kernels and
//! never reach decimal, chrono, serde, formatting, allocation, or I/O code.
//! Solver convergence and tolerance bounds remain covered by production tests.

use portfolio_exact::arithmetic::{Nav4, Paise, Rate, Units4, nav_times_units};
use portfolio_exact::date::{CivilDate, days_between};
use portfolio_exact::fifo::{
    KernelDepletion, KernelLot, KernelTransaction, replay_lots_in_place,
    resolve_balance_latest_units, suppress_fractional_dust,
};
use portfolio_exact::performance::{
    CashFlowDirection, DragAttributionInput, XirrGuardDecision, absolute_return_ratio,
    clamp_xirr_rate, drag_attribution, external_cash_flow, post_tax_value,
    should_use_absolute_return, xirr_guard,
};
use portfolio_exact::tax::calculate_gain_with_expenses;

const MAX_METRICS_TRANSACTIONS: usize = 8;
const MAX_METRICS_DEPLETIONS: usize = 16;

/// Expected exact projections for one performance metrics scenario.
pub struct MetricsExpectation {
    /// Expected active invested amount in paise.
    pub invested_amount: Paise,
    /// Expected current market value in paise.
    pub current_value: Paise,
    /// Expected nominal gain in paise.
    pub total_gain: Paise,
    /// Expected absolute-return numerator.
    pub absolute_return_num: i128,
    /// Expected positive absolute-return denominator.
    pub absolute_return_den: i128,
    /// Expected estimated unrealized tax in paise, when taxed.
    pub estimated_tax: Option<Paise>,
    /// Expected post-tax value in paise, when taxed.
    pub post_tax_value: Option<Paise>,
    /// Expected post-tax absolute-return numerator, when taxed.
    pub post_tax_return_num: Option<i128>,
    /// Expected positive post-tax absolute-return denominator, when taxed.
    pub post_tax_return_den: Option<i128>,
    /// Expected holding-period days used by the XIRR guard.
    pub holding_days: i64,
    /// Expected XIRR guard branch decision.
    pub expected_decision: XirrGuardDecision,
}

/// Inputs and expectations for one performance metrics scenario.
pub struct MetricsFormalCase<'a> {
    /// Kernel transactions in production processing order.
    pub transactions: &'a [KernelTransaction],
    /// External cash-flow direction for each transaction.
    pub directions: &'a [CashFlowDirection],
    /// Valuation date for terminal cash flow and tax classification.
    pub as_of_date: CivilDate,
    /// Current NAV scaled by `10^4`.
    pub current_nav: Nav4,
    /// Optional explicit units override.
    pub units_override: Option<Units4>,
    /// Optional marginal tax slab for post-tax projections.
    pub tax_slab: Option<Rate>,
    /// Whether the asset is classified as equity for tax projection.
    pub is_equity: bool,
    /// Expected exact projections and guard branch.
    pub expected: MetricsExpectation,
}

/// Inputs and expectations for one exact drag-attribution scenario.
pub struct DragFormalCase {
    /// Nominal annualized XIRR rate.
    pub nominal_xirr: Option<Rate>,
    /// Post-tax annualized XIRR rate.
    pub post_tax_xirr: Option<Rate>,
    /// Debt tax component in paise.
    pub debt_tax: Paise,
    /// Equity tax component in paise.
    pub equity_tax: Paise,
    /// Cess and other tax component in paise.
    pub cess_and_other_tax: Paise,
    /// CPI inflation rate.
    pub cpi_inflation_rate: Rate,
    /// Optional nominal risk-free rate.
    pub risk_free_nominal_rate: Option<Rate>,
    /// Marginal tax slab rate.
    pub tax_slab: Rate,
    /// Expected real post-tax XIRR scaled by `10^6`.
    pub expected_real_post_tax_xirr: Option<i128>,
    /// Expected debt drag scaled by `10^6`.
    pub expected_debt_drag: i128,
    /// Expected equity drag scaled by `10^6`.
    pub expected_equity_drag: i128,
    /// Expected cess and other drag scaled by `10^6`.
    pub expected_cess_and_other_drag: i128,
    /// Expected inflation drag scaled by `10^6`.
    pub expected_inflation_drag: i128,
    /// Expected total tax drag scaled by `10^6`.
    pub expected_total_tax_drag: i128,
    /// Expected total overall drag scaled by `10^6`.
    pub expected_total_overall_drag: i128,
    /// Expected benchmark spread scaled by `10^6`.
    pub expected_benchmark_spread: Option<i128>,
}

/// Inputs and expectation for one cash-flow direction scenario.
pub struct CashFlowFormalCase {
    /// Transaction amount in paise.
    pub amount: Paise,
    /// External bank-boundary direction classification.
    pub direction: CashFlowDirection,
    /// Expected signed external cash flow in paise.
    pub expected_amount: Paise,
}

/// Inputs and expectations for one XIRR guardrail check.
pub struct XirrGuardCase {
    /// Holding period in days.
    pub holding_days: i64,
    /// Total invested magnitude in paise.
    pub total_invested: Paise,
    /// Total redeemed magnitude in paise.
    pub total_redeemed: Paise,
    /// Expected guard decision.
    pub expected_decision: XirrGuardDecision,
    /// Optional expected exact absolute-return ratio.
    pub expected_absolute_return: Option<Rate>,
    /// Optional expected clamp minimum boundary.
    pub expected_min_rate: Option<f64>,
    /// Optional expected clamp maximum boundary.
    pub expected_max_rate: Option<f64>,
}

/// Adapter implemented for every generated performance scenario case.
pub trait PerformanceScenario {
    /// Runs the scenario assertions.
    fn check(&self);
}

impl PerformanceScenario for MetricsFormalCase<'_> {
    fn check(&self) {
        check_metrics_case(self);
    }
}

impl PerformanceScenario for DragFormalCase {
    fn check(&self) {
        check_drag_case(self);
    }
}

impl PerformanceScenario for CashFlowFormalCase {
    fn check(&self) {
        check_cash_flow_case(self);
    }
}

fn ratio_matches(actual: Rate, expected_num: i128, expected_den: i128) -> bool {
    match (
        actual.numerator.checked_mul(expected_den),
        expected_num.checked_mul(actual.denominator),
    ) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    }
}

fn add_checked(accumulator: &mut i128, value: i128) -> bool {
    match accumulator.checked_add(value) {
        Some(next) => {
            *accumulator = next;
            true
        }
        None => false,
    }
}

fn check_metrics_tax(
    case: &MetricsFormalCase<'_>,
    lots: &[KernelLot],
    lot_count: usize,
    invested: Paise,
    current: Paise,
) {
    match (case.tax_slab, case.expected.estimated_tax) {
        (None, None) => {
            assert!(case.expected.post_tax_value.is_none());
            assert!(case.expected.post_tax_return_num.is_none());
            assert!(case.expected.post_tax_return_den.is_none());
        }
        (Some(tax_slab), Some(expected_tax)) => {
            assert!(lot_count == 1);
            let lot = lots[0];
            assert!(lot.remaining_units > 0);
            let tax = match calculate_gain_with_expenses(
                case.is_equity,
                lot.purchase_date,
                case.as_of_date,
                lot.remaining_units,
                lot.purchase_nav,
                case.current_nav,
                tax_slab,
                None,
                0,
                false,
            ) {
                Ok(value) => value,
                Err(_) => {
                    assert!(false);
                    return;
                }
            };
            assert!(tax.estimated_tax == expected_tax);
            let post_tax = match post_tax_value(current, tax.estimated_tax) {
                Ok(value) => value,
                Err(_) => {
                    assert!(false);
                    return;
                }
            };
            assert!(Some(post_tax) == case.expected.post_tax_value);
            let post_ratio = match absolute_return_ratio(invested, post_tax) {
                Ok(value) => value,
                Err(_) => {
                    assert!(false);
                    return;
                }
            };
            match (
                case.expected.post_tax_return_num,
                case.expected.post_tax_return_den,
            ) {
                (Some(num), Some(den)) => {
                    assert!(ratio_matches(post_ratio, num, den));
                }
                _ => {
                    assert!(false);
                }
            }
        }
        _ => {
            assert!(false);
        }
    }
}

fn check_metrics_flows(case: &MetricsFormalCase<'_>, current: Paise) {
    assert!(case.transactions.len() == case.directions.len());
    assert!(case.transactions.len() <= MAX_METRICS_TRANSACTIONS);
    let mut total_invested: i128 = 0;
    let mut total_redeemed: i128 = 0;
    let mut first_date: Option<CivilDate> = None;
    let mut last_date: Option<CivilDate> = None;
    for index in 0..case.transactions.len() {
        let transaction = case.transactions[index];
        let direction = case.directions[index];
        let flow = match external_cash_flow(transaction.amount, direction) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
        if flow < 0 {
            let magnitude = match flow.checked_neg() {
                Some(value) => value,
                None => {
                    assert!(false);
                    return;
                }
            };
            if !add_checked(&mut total_invested, magnitude) {
                assert!(false);
                return;
            }
        } else if flow > 0 && !add_checked(&mut total_redeemed, flow) {
            assert!(false);
            return;
        }
        first_date = Some(match first_date {
            Some(existing) => {
                if transaction.date < existing {
                    transaction.date
                } else {
                    existing
                }
            }
            None => transaction.date,
        });
        last_date = Some(match last_date {
            Some(existing) => {
                if existing < transaction.date {
                    transaction.date
                } else {
                    existing
                }
            }
            None => transaction.date,
        });
    }
    if current > 0 {
        if !add_checked(&mut total_redeemed, current) {
            assert!(false);
            return;
        }
        last_date = Some(match last_date {
            Some(existing) => {
                if existing < case.as_of_date {
                    case.as_of_date
                } else {
                    existing
                }
            }
            None => case.as_of_date,
        });
    }
    let first_date = match first_date {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    let last_date = match last_date {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    let days = match days_between(first_date, last_date) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(days == case.expected.holding_days);
    let decision = xirr_guard(days, total_invested, total_redeemed);
    assert!(decision == case.expected.expected_decision);
}

fn check_metrics_case(case: &MetricsFormalCase<'_>) {
    let mut lots = [KernelLot::EMPTY; MAX_METRICS_TRANSACTIONS];
    let mut depletions = [KernelDepletion::EMPTY; MAX_METRICS_DEPLETIONS];
    let summary = match replay_lots_in_place(case.transactions, &mut lots, &mut depletions) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let latest_units = match resolve_balance_latest_units(case.transactions) {
        Ok(Some(value)) => value,
        Ok(None) => suppress_fractional_dust(summary.remaining_units),
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let current_units = match case.units_override {
        Some(value) => value,
        None => latest_units,
    };
    let (invested, current, total_gain) = if current_units <= 0 {
        (0, 0, 0)
    } else {
        assert!(current_units == summary.remaining_units);
        let mut invested_total: i128 = 0;
        for index in 0..summary.lot_count {
            let lot = lots[index];
            if lot.remaining_units == 0 {
                continue;
            }
            let cost = match nav_times_units(lot.remaining_units, lot.purchase_nav) {
                Ok(value) => value,
                Err(_) => {
                    assert!(false);
                    return;
                }
            };
            if !add_checked(&mut invested_total, cost) {
                assert!(false);
                return;
            }
        }
        let current = match nav_times_units(current_units, case.current_nav) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
        let total_gain = match current.checked_sub(invested_total) {
            Some(value) => value,
            None => {
                assert!(false);
                return;
            }
        };
        (invested_total, current, total_gain)
    };
    assert!(invested == case.expected.invested_amount);
    assert!(current == case.expected.current_value);
    assert!(total_gain == case.expected.total_gain);
    let ratio = match absolute_return_ratio(invested, current) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(ratio_matches(
        ratio,
        case.expected.absolute_return_num,
        case.expected.absolute_return_den
    ));
    check_metrics_tax(case, &lots, summary.lot_count, invested, current);
    check_metrics_flows(case, current);
}

fn check_drag_case(case: &DragFormalCase) {
    let input = DragAttributionInput {
        nominal_xirr: case.nominal_xirr,
        post_tax_xirr: case.post_tax_xirr,
        debt_tax: case.debt_tax,
        equity_tax: case.equity_tax,
        cess_and_other_tax: case.cess_and_other_tax,
        cpi_inflation: case.cpi_inflation_rate,
        tax_slab: case.tax_slab,
        risk_free_nominal_rate: case.risk_free_nominal_rate,
    };
    let result = match drag_attribution(input) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(result.real_post_tax_xirr == case.expected_real_post_tax_xirr);
    assert!(result.debt_drag == case.expected_debt_drag);
    assert!(result.equity_drag == case.expected_equity_drag);
    assert!(result.cess_and_other_drag == case.expected_cess_and_other_drag);
    assert!(result.inflation_drag == case.expected_inflation_drag);
    assert!(result.total_tax_drag == case.expected_total_tax_drag);
    assert!(result.total_overall_drag == case.expected_total_overall_drag);
    assert!(result.benchmark_spread == case.expected_benchmark_spread);
}

fn check_cash_flow_case(case: &CashFlowFormalCase) {
    let actual = match external_cash_flow(case.amount, case.direction) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(actual == case.expected_amount);
}

/// Checks one performance metrics, drag-attribution, or cash-flow scenario.
pub fn check_performance_case<T: PerformanceScenario>(case: &T) {
    case.check();
}

/// Checks one XIRR guardrail branch/ratio/clamp scenario.
#[allow(unreachable_pub)]
pub fn check_xirr_guard_case(case: XirrGuardCase) {
    let decision = xirr_guard(case.holding_days, case.total_invested, case.total_redeemed);
    assert!(decision == case.expected_decision);
    if let Some(expected_ratio) = case.expected_absolute_return {
        let ratio = match absolute_return_ratio(case.total_invested, case.total_redeemed) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
        assert!(ratio_matches(
            ratio,
            expected_ratio.numerator,
            expected_ratio.denominator
        ));
    }
    match (case.expected_min_rate, case.expected_max_rate) {
        (Some(minimum), Some(maximum)) => {
            assert!(matches!(clamp_xirr_rate(minimum), Ok(value) if value == minimum));
            assert!(matches!(clamp_xirr_rate(maximum), Ok(value) if value == maximum));
            assert!(matches!(
                clamp_xirr_rate(minimum - 1.0),
                Ok(value) if value == minimum
            ));
            assert!(matches!(
                clamp_xirr_rate(maximum + 1.0),
                Ok(value) if value == maximum
            ));
            assert!(clamp_xirr_rate(f64::NAN).is_err());
            assert!(clamp_xirr_rate(f64::INFINITY).is_err());
            assert!(clamp_xirr_rate(f64::NEG_INFINITY).is_err());
        }
        (None, None) => {}
        _ => {
            assert!(false);
        }
    }
}

#[kani::proof]
fn property_performance_post_tax_value() {
    let current: i8 = kani::any();
    let tax: i8 = kani::any();
    let invested: i8 = kani::any();
    kani::assume(current >= 0 && current <= 100);
    kani::assume(tax >= 0 && tax <= 100);
    kani::assume(invested > 0 && invested <= 100);
    let current_paise = i128::from(current);
    let tax_paise = i128::from(tax);
    let invested_paise = i128::from(invested);
    let post_tax = match post_tax_value(current_paise, tax_paise) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(post_tax >= 0);
    assert!(post_tax <= current_paise);
    let expected = if current > tax {
        current_paise - tax_paise
    } else {
        0
    };
    assert!(post_tax == expected);
    if tax > 0 && current > 0 {
        assert!(post_tax < current_paise);
    }
    let pre_ratio = match absolute_return_ratio(invested_paise, current_paise) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let post_ratio = match absolute_return_ratio(invested_paise, post_tax) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(post_ratio.denominator == pre_ratio.denominator);
    assert!(post_ratio.numerator <= pre_ratio.numerator);
}

#[kani::proof]
fn property_xirr_duration_guard() {
    let days_any: i16 = kani::any();
    let invested_any: i8 = kani::any();
    let redeemed_any: i8 = kani::any();
    kani::assume(days_any >= -100 && days_any <= 1_000);
    kani::assume(invested_any > 0);
    kani::assume(redeemed_any > 0);
    let days = i64::from(days_any);
    let invested = i128::from(invested_any);
    let redeemed = i128::from(redeemed_any);
    assert!(should_use_absolute_return(days) == (days < 30));
    let decision = xirr_guard(days, invested, redeemed);
    if days < 30 {
        assert!(decision == XirrGuardDecision::AbsoluteReturn);
    } else {
        assert!(decision == XirrGuardDecision::Annualized);
    }
}

fn assert_clamped(input: f64, expected: f64) {
    match clamp_xirr_rate(input) {
        Ok(value) => {
            assert!(value == expected);
        }
        Err(_) => {
            assert!(false);
        }
    }
}

#[kani::proof]
fn property_xirr_clamp() {
    assert_clamped(-2.0, -1.0);
    assert_clamped(-1.0001, -1.0);
    assert_clamped(-1.0, -1.0);
    assert_clamped(-0.5, -0.5);
    assert_clamped(0.0, 0.0);
    assert_clamped(2.5, 2.5);
    assert_clamped(10.0, 10.0);
    assert_clamped(10.0001, 10.0);
    assert_clamped(100.0, 10.0);
    assert!(clamp_xirr_rate(f64::NAN).is_err());
    assert!(clamp_xirr_rate(f64::INFINITY).is_err());
    assert!(clamp_xirr_rate(f64::NEG_INFINITY).is_err());
}
