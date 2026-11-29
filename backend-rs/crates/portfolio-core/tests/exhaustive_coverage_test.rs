#![allow(missing_docs, clippy::unwrap_used, clippy::pedantic)]

use chrono::NaiveDate;
use portfolio_core::performance::xirr::{CashFlow, calculate_xirr};
use portfolio_core::tax::{
    apply_capital_loss_set_off_with_slab, available_financial_years, build_advance_tax_matrix,
    build_section_totals,
};
use rust_decimal::Decimal;

#[test]
fn test_xirr_degenerate_and_fallback_cases() {
    let d1 = NaiveDate::from_ymd_opt(2023, 1, 1).unwrap();
    let d2 = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();

    // All negative cashflows
    let all_neg = vec![
        CashFlow {
            date: d1,
            amount: Decimal::from(-1000),
        },
        CashFlow {
            date: d2,
            amount: Decimal::from(-500),
        },
    ];
    assert!(calculate_xirr(&all_neg).is_err());

    // All positive cashflows
    let all_pos = vec![
        CashFlow {
            date: d1,
            amount: Decimal::from(1000),
        },
        CashFlow {
            date: d2,
            amount: Decimal::from(500),
        },
    ];
    assert!(calculate_xirr(&all_pos).is_err());

    // Single cashflow
    let single = vec![CashFlow {
        date: d1,
        amount: Decimal::from(-1000),
    }];
    assert!(calculate_xirr(&single).is_err());

    // Exact 0% return
    let zero_ret = vec![
        CashFlow {
            date: d1,
            amount: Decimal::from(-1000),
        },
        CashFlow {
            date: d2,
            amount: Decimal::from(1000),
        },
    ];
    let xirr_zero = calculate_xirr(&zero_ret).unwrap();
    assert!(xirr_zero.abs() < Decimal::new(1, 4));
}

#[test]
fn test_tax_setoff_and_fy_helpers() {
    // Test available_financial_years on empty slice
    let fys = available_financial_years(&[]);
    assert!(fys.is_empty());

    // Test apply_capital_loss_set_off_with_slab
    // STCG = -20000 (loss), LTCG = 60000 (gain), Slab = 10000 (gain)
    let (net_stcg, net_ltcg, net_slab) = apply_capital_loss_set_off_with_slab(
        Decimal::from(-20000).into(),
        Decimal::from(60000).into(),
        Decimal::from(10000).into(),
    );
    assert_eq!(net_stcg, Decimal::ZERO.into());
    assert_eq!(net_ltcg + net_slab, Decimal::from(50000).into());

    // Test build_advance_tax_matrix & build_section_totals on empty slice
    let matrix = build_advance_tax_matrix(&[]);
    assert!(!matrix.quarters.is_empty());
    let totals = build_section_totals(&[]);
    assert!(totals.is_empty());
}
