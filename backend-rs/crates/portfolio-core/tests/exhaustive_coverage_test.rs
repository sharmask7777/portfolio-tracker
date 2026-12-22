#![allow(missing_docs, clippy::unwrap_used, clippy::panic, clippy::pedantic)]
#![allow(clippy::expect_used)]

use chrono::NaiveDate;
use portfolio_core::performance::xirr::{CashFlow, calculate_xirr};
use portfolio_core::tax::{
    apply_capital_loss_set_off_with_slab, available_financial_years, build_advance_tax_matrix,
    build_section_totals,
};
use rust_decimal::Decimal;
use std::str::FromStr;

const PERFORMANCE_SCENARIO_JSON: &str = include_str!("../../../formal/scenarios/performance.json");

fn performance_scenarios() -> &'static serde_json::Value {
    use std::sync::OnceLock;
    static SCENARIOS: OnceLock<serde_json::Value> = OnceLock::new();
    SCENARIOS.get_or_init(|| {
        serde_json::from_str(PERFORMANCE_SCENARIO_JSON).expect("valid performance fixture JSON")
    })
}

fn performance_fixture_item(id: &str) -> &'static serde_json::Value {
    performance_scenarios()
        .get("performance_cases")
        .and_then(serde_json::Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(serde_json::Value::as_str) == Some(id))
        })
        .unwrap_or_else(|| panic!("missing performance fixture {id}"))
}

fn fixture_str<'a>(item: &'a serde_json::Value, key: &str) -> &'a str {
    item.get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("missing fixture field {key}"))
}

fn fixture_date(value: &str) -> NaiveDate {
    NaiveDate::from_str(value).unwrap_or_else(|_| panic!("invalid fixture date {value}"))
}

fn degenerate_check<'a>(item: &'a serde_json::Value, id: &str) -> &'a serde_json::Value {
    item.get("checks")
        .and_then(serde_json::Value::as_array)
        .and_then(|checks| {
            checks
                .iter()
                .find(|check| check.get("id").and_then(serde_json::Value::as_str) == Some(id))
        })
        .unwrap_or_else(|| panic!("missing degenerate XIRR check {id}"))
}

fn flow_vec(check: &serde_json::Value) -> Vec<CashFlow> {
    check
        .get("flows")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing flows array"))
        .iter()
        .map(|entry| CashFlow {
            date: fixture_date(fixture_str(entry, "date")),
            amount: Decimal::from_str(fixture_str(entry, "amount")).expect("valid flow amount"),
        })
        .collect()
}

#[test]
fn test_xirr_degenerate_and_fallback_cases() {
    let item = performance_fixture_item("xirr_degenerate_and_fallback_cases");

    // All negative cashflows
    let all_neg = flow_vec(degenerate_check(item, "all_negative"));
    assert!(calculate_xirr(&all_neg).is_err());

    // All positive cashflows
    let all_pos = flow_vec(degenerate_check(item, "all_positive"));
    assert!(calculate_xirr(&all_pos).is_err());

    // Single cashflow
    let single = flow_vec(degenerate_check(item, "single"));
    assert!(calculate_xirr(&single).is_err());

    // Exact 0% return
    let zero_ret = flow_vec(degenerate_check(item, "zero_return"));
    let xirr_zero = calculate_xirr(&zero_ret).unwrap();
    assert!(xirr_zero.abs() < Decimal::new(1, 4));
}

#[test]
fn test_tax_setoff_and_fy_helpers() {
    // Test available_financial_years on empty slice
    let fys = available_financial_years(&[]);
    assert!(fys.is_empty());

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../formal/scenarios/tax_compliance/vectors.json"
    ))
    .expect("valid scenario fixture JSON");
    let item = fixture
        .get("loss_set_off_cases")
        .and_then(serde_json::Value::as_array)
        .and_then(|items| {
            items.iter().find(|entry| {
                entry.get("id").and_then(serde_json::Value::as_str)
                    == Some("tax_setoff_and_fy_helpers")
            })
        })
        .expect("tax_setoff_and_fy_helpers fixture");
    let field = |key: &str| {
        item.get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_else(|| panic!("missing fixture field {key}"))
    };

    // Test apply_capital_loss_set_off_with_slab
    // STCG = -20000 (loss), LTCG = 60000 (gain), Slab = 10000 (gain)
    let (net_stcg, net_ltcg, net_slab) = apply_capital_loss_set_off_with_slab(
        Decimal::from_str(field("realized_stcg")).unwrap().into(),
        Decimal::from_str(field("realized_ltcg")).unwrap().into(),
        Decimal::from_str(field("realized_slab")).unwrap().into(),
    );
    assert_eq!(net_stcg, Decimal::ZERO.into());
    assert_eq!(net_ltcg + net_slab, Decimal::from(50000).into());

    // Test build_advance_tax_matrix & build_section_totals on empty slice
    let matrix = build_advance_tax_matrix(&[]);
    assert!(!matrix.quarters.is_empty());
    let totals = build_section_totals(&[]);
    assert!(totals.is_empty());
}
