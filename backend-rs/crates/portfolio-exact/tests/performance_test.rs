//! Direct tests for exact performance, post-tax, cash-flow, and XIRR guard kernels.
#![allow(clippy::unwrap_used)]

use portfolio_exact::arithmetic::{KernelError, Rate};
use portfolio_exact::performance::{
    CashFlowDirection, DragAttributionInput, XirrGuardDecision, absolute_return_ratio,
    clamp_xirr_rate, drag_attribution, external_cash_flow, post_tax_value, rate_scaled_even,
    real_post_tax_return, should_use_absolute_return, xirr_guard,
};

fn rate(numerator: i128, denominator: i128) -> Rate {
    Rate {
        numerator,
        denominator,
    }
}

#[test]
fn absolute_return_ratio_handles_gain_loss_and_zero_invested() {
    assert_eq!(
        absolute_return_ratio(10_000, 15_000).unwrap(),
        rate(5_000, 10_000)
    );
    assert_eq!(
        absolute_return_ratio(10_000, 8_000).unwrap(),
        rate(-2_000, 10_000)
    );
    assert_eq!(
        absolute_return_ratio(10_000, 10_000).unwrap(),
        rate(0, 10_000)
    );
    assert_eq!(absolute_return_ratio(0, 15_000).unwrap(), rate(0, 1));
    assert_eq!(absolute_return_ratio(-500, 15_000).unwrap(), rate(0, 1));
    assert_eq!(
        absolute_return_ratio(1, i128::MIN),
        Err(KernelError::Overflow)
    );
}

#[test]
fn post_tax_value_and_return_relations_hold() {
    assert_eq!(post_tax_value(150_000, 10_400).unwrap(), 139_600);
    assert_eq!(post_tax_value(10_400, 10_400).unwrap(), 0);
    assert_eq!(post_tax_value(5_000, 10_400).unwrap(), 0);
    assert_eq!(
        post_tax_value(i128::MAX, i128::MIN),
        Err(KernelError::Overflow)
    );

    let pre_ratio = absolute_return_ratio(100_000, 150_000).unwrap();
    let post_ratio =
        absolute_return_ratio(100_000, post_tax_value(150_000, 10_400).unwrap()).unwrap();
    assert_eq!(pre_ratio, rate(50_000, 100_000));
    assert_eq!(post_ratio, rate(39_600, 100_000));
    assert!(
        post_ratio.numerator * pre_ratio.denominator
            <= pre_ratio.numerator * post_ratio.denominator
    );

    // Positive tax on non-negative value never increases post-tax value.
    let current = 250_000_i128;
    let tax = 40_000_i128;
    let post = post_tax_value(current, tax).unwrap();
    assert!(post >= 0);
    assert!(post <= current);
    assert!(post < current);
}

#[test]
fn external_cash_flow_directionality_and_dividend_reinvestment() {
    assert_eq!(
        external_cash_flow(250_000, CashFlowDirection::DividendReinvestment).unwrap(),
        0
    );
    assert_eq!(
        external_cash_flow(250_000, CashFlowDirection::Outflow).unwrap(),
        -250_000
    );
    assert_eq!(
        external_cash_flow(-250_000, CashFlowDirection::Inflow).unwrap(),
        250_000
    );
    assert_eq!(
        external_cash_flow(i128::MIN, CashFlowDirection::Outflow),
        Err(KernelError::Overflow)
    );
    assert_eq!(
        external_cash_flow(i128::MIN, CashFlowDirection::Inflow),
        Err(KernelError::Overflow)
    );
    // Dividend reinvestment short-circuits before magnitude conversion.
    assert_eq!(
        external_cash_flow(i128::MIN, CashFlowDirection::DividendReinvestment).unwrap(),
        0
    );
}

#[test]
fn xirr_guard_short_duration_boundary_and_invalid_flows() {
    assert!(should_use_absolute_return(-1));
    assert!(should_use_absolute_return(0));
    assert!(should_use_absolute_return(29));
    assert!(!should_use_absolute_return(30));
    assert!(!should_use_absolute_return(31));

    assert_eq!(
        xirr_guard(29, 5_000_000, 5_197_131),
        XirrGuardDecision::AbsoluteReturn
    );
    assert_eq!(
        xirr_guard(30, 5_000_000, 5_197_131),
        XirrGuardDecision::Annualized
    );
    assert_eq!(
        xirr_guard(1, 0, 5_197_131),
        XirrGuardDecision::InvalidFlowDirections
    );
    assert_eq!(
        xirr_guard(1, 5_000_000, 0),
        XirrGuardDecision::InvalidFlowDirections
    );
    assert_eq!(
        xirr_guard(0, 100_000, 0),
        XirrGuardDecision::InvalidFlowDirections
    );
    assert_eq!(
        xirr_guard(365, 100_000, 100_000),
        XirrGuardDecision::Annualized
    );
    // Short-duration fallback ratio matches the exact scenario projection.
    let ratio = absolute_return_ratio(5_000_000, 5_197_131).unwrap();
    assert_eq!(ratio.numerator * 5_000_000, 197_131 * ratio.denominator);
}

#[test]
fn xirr_clamp_boundaries_and_non_finite_handling() {
    assert_eq!(clamp_xirr_rate(-1.0), Ok(-1.0));
    assert_eq!(clamp_xirr_rate(10.0), Ok(10.0));
    assert_eq!(clamp_xirr_rate(-1.0001), Ok(-1.0));
    assert_eq!(clamp_xirr_rate(10.0001), Ok(10.0));
    assert_eq!(clamp_xirr_rate(-0.3), Ok(-0.3));
    assert_eq!(clamp_xirr_rate(0.0), Ok(0.0));
    assert_eq!(clamp_xirr_rate(2.5), Ok(2.5));
    assert!(clamp_xirr_rate(f64::NAN).is_err());
    assert!(clamp_xirr_rate(f64::INFINITY).is_err());
    assert!(clamp_xirr_rate(f64::NEG_INFINITY).is_err());
}

#[test]
fn real_post_tax_return_and_rounding() {
    let real = real_post_tax_return(rate(7, 50), rate(3, 50)).unwrap();
    assert_eq!(rate_scaled_even(real, 1_000_000).unwrap(), 75_472);

    let negative = real_post_tax_return(rate(-1, 20), rate(3, 50)).unwrap();
    assert_eq!(rate_scaled_even(negative, 1_000_000).unwrap(), -103_774);

    assert_eq!(
        real_post_tax_return(rate(1, 10), rate(-1, 1)),
        Err(KernelError::OutOfDomain)
    );
    assert_eq!(
        real_post_tax_return(rate(1, 10), rate(-3, 2)),
        Err(KernelError::OutOfDomain)
    );
    assert_eq!(
        rate_scaled_even(rate(10, 1), 1_000_000).unwrap(),
        10_000_000
    );
    assert_eq!(rate_scaled_even(rate(1, 2), 1).unwrap(), 0);
    assert_eq!(rate_scaled_even(rate(3, 2), 1).unwrap(), 2);
}

#[test]
fn drag_attribution_negative_xirr_exact_components() {
    let result = drag_attribution(DragAttributionInput {
        nominal_xirr: Some(rate(-1, 20)),
        post_tax_xirr: Some(rate(-1, 20)),
        debt_tax: 0,
        equity_tax: 0,
        cess_and_other_tax: 0,
        cpi_inflation: rate(3, 50),
        tax_slab: rate(3, 10),
        risk_free_nominal_rate: None,
    })
    .unwrap();

    assert_eq!(result.real_post_tax_xirr, Some(-103_774));
    assert_eq!(result.debt_drag, 0);
    assert_eq!(result.equity_drag, 0);
    assert_eq!(result.cess_and_other_drag, 0);
    assert_eq!(result.inflation_drag, 53_774);
    assert_eq!(result.total_tax_drag, 0);
    assert_eq!(result.total_overall_drag, 53_774);
    assert_eq!(result.benchmark_spread, None);
    assert!(result.inflation_drag > 0);
}

#[test]
fn drag_attribution_proportional_tax_components_and_identity() {
    let result = drag_attribution(DragAttributionInput {
        nominal_xirr: Some(rate(91, 500)),
        post_tax_xirr: Some(rate(7, 50)),
        debt_tax: 300_000,
        equity_tax: 600_000,
        cess_and_other_tax: 100_000,
        cpi_inflation: rate(3, 50),
        tax_slab: rate(3, 10),
        risk_free_nominal_rate: Some(rate(13, 200)),
    })
    .unwrap();

    assert_eq!(result.real_post_tax_xirr, Some(75_472));
    assert_eq!(result.debt_drag, 12_600);
    assert_eq!(result.equity_drag, 25_200);
    assert_eq!(result.cess_and_other_drag, 4_200);
    assert_eq!(result.inflation_drag, 64_528);
    assert_eq!(result.total_tax_drag, 42_000);
    assert_eq!(result.total_overall_drag, 106_528);
    assert_eq!(result.benchmark_spread, Some(89_151));

    // Scaled-to-micro-rate identity: nominal - sum(drags) == real within 1e-6.
    let total_drags: i128 =
        result.debt_drag + result.equity_drag + result.cess_and_other_drag + result.inflation_drag;
    assert!((182_000_i128 - total_drags - result.real_post_tax_xirr.unwrap()).abs() <= 1);
}
