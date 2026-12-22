#![allow(missing_docs, clippy::unwrap_used, clippy::panic)]
#![allow(clippy::expect_used)]

use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::str::FromStr;

use portfolio_core::holdings::{Transaction, TransactionType};
use portfolio_core::performance::xirr::{CashFlow, calculate_xirr};
use portfolio_core::performance::{PerformanceOptions, get_metrics};
use portfolio_core::types::{Money, Nav, Units};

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

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn fixture_date(value: &str) -> NaiveDate {
    NaiveDate::from_str(value).unwrap_or_else(|_| panic!("invalid fixture date {value}"))
}

fn fixture_flows(item: &serde_json::Value) -> Vec<CashFlow> {
    item.get("flows")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing flows array"))
        .iter()
        .map(|entry| {
            CashFlow::new(
                fixture_date(fixture_str(entry, "date")),
                dec(fixture_str(entry, "amount")),
            )
        })
        .collect()
}

fn fixture_transactions(item: &serde_json::Value) -> Vec<Transaction> {
    item.get("transactions")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing transactions array"))
        .iter()
        .map(|entry| {
            let tx_type = match fixture_str(entry, "tx_type") {
                "Purchase" => TransactionType::Purchase,
                "StampDuty" => TransactionType::StampDuty,
                "Buy" => TransactionType::Buy,
                "Sell" => TransactionType::Sell,
                other => panic!("unsupported fixture transaction type {other}"),
            };
            Transaction::new(
                fixture_str(entry, "id"),
                fixture_date(fixture_str(entry, "date")),
                tx_type,
                Money::new(dec(fixture_str(entry, "amount"))),
                Units::new(dec(fixture_str(entry, "units"))),
                Nav::new(dec(fixture_str(entry, "nav"))),
                Units::new(dec(fixture_str(entry, "balance"))),
            )
        })
        .collect()
}

#[test]
fn test_xirr_short_duration_under_30_days_falls_back_to_absolute_return() {
    // 3.95% gain over 1 day: on day 0 invest 50,000, on day 1 redeem 51,971.31
    // Mathematically (1.0395)^365 - 1 = 1,398,099 (139 million percent!)
    // Financial guardrail must return the Absolute Return (0.0394262) instead of exploding.
    let item =
        performance_fixture_item("xirr_short_duration_under_30_days_falls_back_to_absolute_return");
    let flows = fixture_flows(item);

    let result = calculate_xirr(&flows).expect("XIRR calculation should succeed with guardrail");
    // Expected absolute return: (51971.31 - 50000) / 50000 = 0.0394262 (3.94%)
    let upper = dec(fixture_str(item, "expected_upper_bound"));
    let expected = dec(fixture_str(item, "expected_absolute_return"));
    assert!(
        result < upper,
        "Short-term duration (< 30 days) must not annualize astronomically, got: {}",
        result
    );
    assert_eq!(result, expected);
}

#[test]
fn test_xirr_clamping_to_max_1000_percent() {
    // Highly extreme compounding over 40 days (diff_days >= 30) that would exceed 1000% (10.0)
    let item = performance_fixture_item("xirr_clamping_to_max_1000_percent");
    let flows = fixture_flows(item);

    let result = calculate_xirr(&flows).expect("XIRR should succeed");
    let max_rate = dec(fixture_str(item, "expected_max_rate"));
    let min_rate = dec(fixture_str(item, "expected_min_rate"));
    assert!(
        result <= max_rate,
        "XIRR must be clamped to maximum 10.0 (1000%), got: {}",
        result
    );
    assert!(
        result >= min_rate,
        "XIRR must be clamped to minimum -1.0 (-100%), got: {}",
        result
    );
}

#[test]
fn test_invesco_arbitrage_scenario_with_proper_as_of_date() {
    // Folio purchased on 2025-12-31 with stamp duty, valued on 2026-10-19 (today)
    // Invested: ~50,000, Current value: 51,971.31 over 292 days
    let item = performance_fixture_item("invesco_arbitrage_scenario_with_proper_as_of_date");
    let txs = fixture_transactions(item);

    let latest_nav = Nav::new(dec(fixture_str(item, "current_nav")));
    let as_of_today = fixture_date(fixture_str(item, "as_of_date"));

    let options = PerformanceOptions::new().with_as_of_date(as_of_today);
    let metrics = get_metrics(&txs, latest_nav, Some(options));

    assert_eq!(
        metrics.invested_amount,
        Money::new(dec(fixture_str(item, "expected_invested_amount")))
    );
    assert_eq!(
        metrics.current_value,
        Money::new(dec(fixture_str(item, "expected_current_value")))
    );
    assert_eq!(
        metrics.total_gain,
        Money::new(dec(fixture_str(item, "expected_total_gain")))
    );

    let xirr = metrics.xirr.expect("XIRR should be present");
    // Over 292 days, a 3.95% return is annualized to ~4.9% - 5.0%, NEVER 1685111% or 1398099%!
    let min = dec(fixture_str(item, "expected_xirr_min"));
    let max = dec(fixture_str(item, "expected_xirr_max"));
    assert!(
        xirr > min && xirr < max,
        "Realistic annualized XIRR expected (~4.9%), got: {}",
        xirr
    );
}
