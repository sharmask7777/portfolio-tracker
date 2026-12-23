#![allow(missing_docs, clippy::unwrap_used, clippy::panic)]
#![allow(clippy::expect_used)]
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::str::FromStr;

use portfolio_core::holdings::{Transaction, TransactionType};
use portfolio_core::performance::{PerformanceOptions, get_metrics};
use portfolio_core::tax::{
    AdvanceTaxQuarter, TaxInvariantError, TaxReport, TaxSection, TaxType, calculate_portfolio_tax,
    calculate_unrealized_tax, compute_deemed_cost, get_exit_load,
    simulate_sell_transactions_with_metadata, verify_itr_invariants,
};
use portfolio_core::types::{AssetType, Money, Nav, Units};

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).expect("valid decimal")
}

fn units(s: &str) -> Units {
    Units::from_str(s).expect("valid units")
}

fn nav(s: &str) -> Nav {
    Nav::from_str(s).expect("valid nav")
}

fn money(s: &str) -> Money {
    Money::from_str(s).expect("valid money")
}

fn tx(id: &str, d: NaiveDate, tx_type: TransactionType, u: Units, n: Nav) -> Transaction {
    let amt = u * n;
    let bal = if tx_type.is_inflow() { Units::ZERO } else { u };
    Transaction::new(id, d, tx_type, amt, u, n, bal)
}

const SCENARIO_VECTORS_JSON: &str =
    include_str!("../../../formal/scenarios/tax_compliance/vectors.json");

fn scenario_vectors() -> &'static serde_json::Value {
    use std::sync::OnceLock;
    static VECTORS: OnceLock<serde_json::Value> = OnceLock::new();
    VECTORS.get_or_init(|| {
        serde_json::from_str(SCENARIO_VECTORS_JSON).expect("valid scenario fixture JSON")
    })
}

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

fn performance_transactions(item: &serde_json::Value) -> Vec<Transaction> {
    item.get("transactions")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing performance transactions array"))
        .iter()
        .map(|entry| {
            let tx_type = fixture_tx_kind(field_str(entry, "tx_type"));
            tx(
                field_str(entry, "id"),
                fixture_date(field_str(entry, "date")),
                tx_type,
                units(field_str(entry, "units")),
                nav(field_str(entry, "nav")),
            )
        })
        .collect()
}

fn fixture_tx_kind(value: &str) -> TransactionType {
    match value {
        "Buy" => TransactionType::Buy,
        "Sell" => TransactionType::Sell,
        "Purchase" => TransactionType::Purchase,
        "Redemption" => TransactionType::Redemption,
        other => panic!("unsupported performance fixture transaction type {other}"),
    }
}

fn fixture_item(collection: &str, id: &str) -> &'static serde_json::Value {
    scenario_vectors()
        .get(collection)
        .and_then(serde_json::Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(serde_json::Value::as_str) == Some(id))
        })
        .unwrap_or_else(|| panic!("missing fixture {collection}::{id}"))
}

fn field_str<'a>(item: &'a serde_json::Value, key: &str) -> &'a str {
    item.get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("missing string field {key}"))
}

fn field_array<'a>(item: &'a serde_json::Value, key: &str) -> &'a Vec<serde_json::Value> {
    item.get(key)
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing array field {key}"))
}

fn array_str(array: &[serde_json::Value], index: usize) -> &str {
    array
        .get(index)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("missing array string at index {index}"))
}

fn fixture_date(value: &str) -> NaiveDate {
    NaiveDate::from_str(value).unwrap_or_else(|_| panic!("invalid fixture date {value}"))
}

fn asset_type_from_fixture(value: &str) -> AssetType {
    match value {
        "Stock" => AssetType::Stock,
        "MutualFund" => AssetType::MutualFund,
        other => panic!("unsupported fixture asset type {other}"),
    }
}

#[test]
fn test_unrealized_tax_equity_stcg_post_budget_2024() {
    // Bought 2024-08-01, evaluated on 2024-10-01 (held < 365 days -> STCG 20%)
    let item = fixture_item("rules_cases", "unrealized_tax_equity_stcg_post_budget_2024");
    let txs = vec![tx(
        "t1",
        fixture_date(field_str(item, "buy_date")),
        TransactionType::Buy,
        units(field_str(item, "units")),
        nav(field_str(item, "buy_nav")),
    )];
    let as_of = fixture_date(field_str(item, "sell_date"));
    let current_nav = nav(field_str(item, "sell_nav"));
    let tax_slab = dec(field_str(item, "tax_slab"));

    // Gain = (150 - 100) * 10 = 500
    // Tax Rate for STCG post-budget 2024 is 20%
    // Estimated Tax = 500 * 0.20 = 100
    let estimated_tax = calculate_unrealized_tax(
        field_str(item, "asset_name"),
        AssetType::MutualFund,
        &txs,
        current_nav,
        tax_slab,
        Some(as_of),
        None,
    );

    assert_eq!(estimated_tax, money("104"));
}

#[test]
fn test_unrealized_tax_equity_ltcg_post_budget_2024() {
    // Bought 2023-01-01, evaluated on 2024-10-01 (held >= 365 days -> LTCG 12.5%)
    let item = fixture_item("rules_cases", "unrealized_tax_equity_ltcg_post_budget_2024");
    let txs = vec![tx(
        "t1",
        fixture_date(field_str(item, "buy_date")),
        TransactionType::Buy,
        units(field_str(item, "units")),
        nav(field_str(item, "buy_nav")),
    )];
    let as_of = fixture_date(field_str(item, "sell_date"));
    let current_nav = nav(field_str(item, "sell_nav"));
    let tax_slab = dec(field_str(item, "tax_slab"));

    // Gain = (200 - 100) * 10 = 1000
    // Tax Rate for LTCG post-budget 2024 is 12.5%
    // Estimated Tax = 1000 * 0.125 = 125
    let estimated_tax = calculate_unrealized_tax(
        field_str(item, "asset_name"),
        AssetType::MutualFund,
        &txs,
        current_nav,
        tax_slab,
        Some(as_of),
        None,
    );

    assert_eq!(estimated_tax, money("130"));
}

#[test]
fn test_unrealized_tax_debt_section_50aa() {
    // Bought post 01-Apr-2023: Section 50AA applies (taxed at slab rate, e.g. 30%)
    let item = fixture_item("rules_cases", "unrealized_tax_debt_section_50aa");
    let txs = vec![tx(
        "t1",
        fixture_date(field_str(item, "buy_date")),
        TransactionType::Buy,
        units(field_str(item, "units")),
        nav(field_str(item, "buy_nav")),
    )];
    let as_of = fixture_date(field_str(item, "sell_date"));
    let current_nav = nav(field_str(item, "sell_nav"));
    let tax_slab = dec(field_str(item, "tax_slab"));

    // Gain = (120 - 100) * 100 = 2000
    // Tax = 2000 * 0.30 = 600
    let estimated_tax = calculate_unrealized_tax(
        field_str(item, "asset_name"),
        AssetType::MutualFund,
        &txs,
        current_nav,
        tax_slab,
        Some(as_of),
        None,
    );

    assert_eq!(estimated_tax, money("624"));
}

#[test]
fn test_unrealized_tax_loss_yields_zero_tax() {
    // Bought 2024-01-01 at 100, current nav 80 (loss of 200)
    let item = fixture_item("rules_cases", "unrealized_tax_loss_yields_zero_tax");
    let txs = vec![tx(
        "t1",
        fixture_date(field_str(item, "buy_date")),
        TransactionType::Buy,
        units(field_str(item, "units")),
        nav(field_str(item, "buy_nav")),
    )];
    let as_of = fixture_date(field_str(item, "sell_date"));
    let current_nav = nav(field_str(item, "sell_nav"));
    let tax_slab = dec(field_str(item, "tax_slab"));

    let estimated_tax = calculate_unrealized_tax(
        field_str(item, "asset_name"),
        AssetType::MutualFund,
        &txs,
        current_nav,
        tax_slab,
        Some(as_of),
        None,
    );

    assert_eq!(estimated_tax, money("0"));
}

#[test]
fn test_performance_metrics_post_tax_parity() {
    // Exactly matches TypeScript test case:
    // Buy 10 units at 100 on 2026-01-01, current price 150 as of 2026-05-17
    // Gain = 500, STCG Tax (20%) = 100
    // Current Value = 1500, Post-Tax Value = 1400
    // Post-Tax Absolute Return = (1400 - 1000) / 1000 = 0.40
    let item = performance_fixture_item("performance_metrics_post_tax_parity");
    let txs = performance_transactions(item);
    let options = PerformanceOptions::new()
        .with_units_override(units(field_str(item, "units_override")))
        .with_tax_slab(dec(field_str(item, "tax_slab")))
        .with_asset_type(asset_type_from_fixture(field_str(item, "asset_type")))
        .with_asset_name(field_str(item, "asset_name"))
        .with_as_of_date(fixture_date(field_str(item, "as_of_date")));

    let metrics = get_metrics(&txs, nav(field_str(item, "current_nav")), Some(options));

    assert_eq!(
        metrics.estimated_tax,
        Some(money(field_str(item, "expected_estimated_tax")))
    );
    assert_eq!(
        metrics.current_value,
        money(field_str(item, "expected_current_value"))
    );
    assert_eq!(
        metrics.invested_amount,
        money(field_str(item, "expected_invested_amount"))
    );
    assert_eq!(
        metrics.absolute_return,
        dec(field_str(item, "expected_absolute_return"))
    );
    assert_eq!(
        metrics.post_tax_absolute_return,
        Some(dec(field_str(item, "expected_post_tax_absolute_return")))
    );

    // Post-tax XIRR must be strictly less than pre-tax XIRR, but positive
    assert!(metrics.xirr.is_some());
    assert!(metrics.post_tax_xirr.is_some());
    let pre_tax_xirr = metrics.xirr.unwrap();
    let post_tax_xirr = metrics.post_tax_xirr.unwrap();
    assert!(post_tax_xirr < pre_tax_xirr);
    assert!(post_tax_xirr > Decimal::ZERO);
}

#[test]
fn test_closed_position_calculates_realized_xirr() {
    // Buy on 2023-01-01 at 100, sell on 2024-01-01 at 120 (gain of 20%)
    let item = performance_fixture_item("closed_position_calculates_realized_xirr");
    let txs = performance_transactions(item);

    let options =
        PerformanceOptions::new().with_as_of_date(fixture_date(field_str(item, "as_of_date")));
    let metrics = get_metrics(&txs, nav(field_str(item, "current_nav")), Some(options));

    // Units are 0, so invested and current value are 0
    assert_eq!(
        metrics.current_value,
        money(field_str(item, "expected_current_value"))
    );
    assert_eq!(
        metrics.invested_amount,
        money(field_str(item, "expected_invested_amount"))
    );
    // BUT historical realized XIRR must be calculated, not None!
    assert!(metrics.xirr.is_some());
    let xirr = metrics.xirr.unwrap();
    // Annualized return for ~1 year from 10,000 to 12,000 should be ~20% (0.20)
    let min = dec(field_str(item, "expected_xirr_min"));
    let max = dec(field_str(item, "expected_xirr_max"));
    assert!(xirr > min && xirr < max);
}

#[test]
fn test_advance_tax_quarters_and_table_f() {
    let item = fixture_item("advance_tax_cases", "advance_tax_quarters_and_table_f");
    let dates = field_array(item, "dates");
    let q1 = AdvanceTaxQuarter::from_date(fixture_date(array_str(dates, 0)));
    assert_eq!(q1, AdvanceTaxQuarter::Q1);

    let q2a = AdvanceTaxQuarter::from_date(fixture_date(array_str(dates, 1)));
    assert_eq!(q2a, AdvanceTaxQuarter::Q2A);

    let q2b = AdvanceTaxQuarter::from_date(fixture_date(array_str(dates, 2)));
    assert_eq!(q2b, AdvanceTaxQuarter::Q2B);

    let q3 = AdvanceTaxQuarter::from_date(fixture_date(array_str(dates, 3)));
    assert_eq!(q3, AdvanceTaxQuarter::Q3);

    let q4 = AdvanceTaxQuarter::from_date(fixture_date(array_str(dates, 4)));
    assert_eq!(q4, AdvanceTaxQuarter::Q4);

    let q5 = AdvanceTaxQuarter::from_date(fixture_date(array_str(dates, 5)));
    assert_eq!(q5, AdvanceTaxQuarter::Q5);
}

#[test]
fn test_capital_loss_set_off_rules() {
    // LTCL set off against LTCG
    // STCL set off against STCG first, then LTCG
    let item = fixture_item("loss_set_off_cases", "capital_loss_set_off_rules");
    let txs: Vec<Transaction> = field_array(item, "transactions")
        .iter()
        .map(|entry| {
            let tx_type = match field_str(entry, "tx_type") {
                "Buy" => TransactionType::Buy,
                "Sell" => TransactionType::Sell,
                other => panic!("unsupported fixture transaction type {other}"),
            };
            tx(
                field_str(entry, "id"),
                fixture_date(field_str(entry, "date")),
                tx_type,
                units(field_str(entry, "units")),
                nav(field_str(entry, "nav")),
            )
        })
        .collect();

    let summary = calculate_portfolio_tax(
        field_str(item, "asset_name"),
        AssetType::MutualFund,
        &txs,
        nav("200"),
        dec(field_str(item, "tax_slab")),
        None,
    );

    // Realized STCG = -4,000 (STCL)
    // Realized LTCG = +10,000
    // STCL sets off against LTCG: remaining taxable LTCG = 6,000, taxable STCG = 0
    assert_eq!(summary.realized.taxable_stcg, money("0"));
    assert_eq!(summary.realized.taxable_ltcg, money("6000"));
}

#[test]
fn test_exit_load_calculation_and_metadata_parsing() {
    let item = fixture_item("rules_cases", "exit_load_calculation_and_metadata_parsing");
    let checks = field_array(item, "checks");
    let check = |index: usize| &checks[index];
    let buy = fixture_date(field_str(check(0), "buy_date"));
    let val = money(field_str(check(0), "value"));
    let stock_name = field_str(check(0), "asset_name");
    let stock_type = asset_type_from_fixture(field_str(check(0), "asset_type"));
    let elss_name = field_str(check(1), "asset_name");
    let pp_date_1 = fixture_date(field_str(check(2), "sell_date"));
    let pp_date_2 = fixture_date(field_str(check(3), "sell_date"));
    let pp_date_3 = fixture_date(field_str(check(4), "sell_date"));
    let eq_name = field_str(check(5), "asset_name");
    let eq_date_1 = fixture_date(field_str(check(5), "sell_date"));
    let eq_date_2 = fixture_date(field_str(check(6), "sell_date"));
    let arb_name = field_str(check(7), "asset_name");
    let arb_date_1 = fixture_date(field_str(check(7), "sell_date"));
    let arb_date_2 = fixture_date(field_str(check(8), "sell_date"));
    let meta_name = field_str(check(9), "asset_name");
    let meta_date_1 = fixture_date(field_str(check(9), "sell_date"));
    let meta_date_2 = fixture_date(field_str(check(10), "sell_date"));
    let meta = field_str(check(9), "metadata");

    // Stocks: 0% exit load
    assert_eq!(
        get_exit_load(
            stock_name,
            stock_type,
            buy,
            fixture_date(field_str(check(0), "sell_date")),
            val,
            None
        ),
        money("0")
    );

    // ELSS: 0% exit load
    assert_eq!(
        get_exit_load(
            elss_name,
            AssetType::MutualFund,
            buy,
            fixture_date(field_str(check(1), "sell_date")),
            val,
            None
        ),
        money("0")
    );

    // Parag Parikh: 2% < 365d, 1% < 730d, 0% >= 730d
    let pp = field_str(check(2), "asset_name");
    assert_eq!(
        get_exit_load(pp, AssetType::MutualFund, buy, pp_date_1, val, None),
        money("2000") // 2%
    );
    assert_eq!(
        get_exit_load(pp, AssetType::MutualFund, buy, pp_date_2, val, None),
        money("1000") // 1%
    );
    assert_eq!(
        get_exit_load(pp, AssetType::MutualFund, buy, pp_date_3, val, None),
        money("0")
    );

    // Standard Equity: 1% < 365d, 0% >= 365d
    let eq = eq_name;
    assert_eq!(
        get_exit_load(eq, AssetType::MutualFund, buy, eq_date_1, val, None),
        money("1000") // 1%
    );
    assert_eq!(
        get_exit_load(eq, AssetType::MutualFund, buy, eq_date_2, val, None),
        money("0")
    );

    // Arbitrage: 0.25% < 30d, 0% >= 30d
    let arb = arb_name;
    assert_eq!(
        get_exit_load(arb, AssetType::MutualFund, buy, arb_date_1, val, None),
        money("250") // 0.25%
    );
    assert_eq!(
        get_exit_load(arb, AssetType::MutualFund, buy, arb_date_2, val, None),
        money("0")
    );

    // Metadata tier parsing
    assert_eq!(
        get_exit_load(
            meta_name,
            AssetType::MutualFund,
            buy,
            meta_date_1,
            val,
            Some(meta)
        ),
        money("1000")
    );
    assert_eq!(
        get_exit_load(
            meta_name,
            AssetType::MutualFund,
            buy,
            meta_date_2,
            val,
            Some(meta)
        ),
        money("0")
    );
}

#[test]
fn test_withdrawal_simulation_ltcg_12_5_and_exit_load() {
    // Buy 100 units @ 100 on 2023-01-01 (Rs 10,000)
    // Sell on 2024-08-01 (post Budget 2024) @ 200 (Market value Rs 20,000)
    // Holding > 365 days -> LTCG @ 12.5%
    // Exit load = 0 (held > 1 year)
    let item = fixture_item(
        "rules_cases",
        "withdrawal_simulation_ltcg_12_5_and_exit_load",
    );
    let txs = vec![tx(
        "t1",
        fixture_date(field_str(item, "buy_date")),
        TransactionType::Buy,
        units(field_str(item, "units")),
        nav(field_str(item, "buy_nav")),
    )];

    let sim = simulate_sell_transactions_with_metadata(
        field_str(item, "asset_name"),
        AssetType::MutualFund,
        &txs,
        units(field_str(item, "units")),
        fixture_date(field_str(item, "sell_date")),
        nav(field_str(item, "sell_nav")),
        dec(field_str(item, "tax_slab")),
        None,
        None,
    )
    .expect("simulation succeeded");

    assert_eq!(sim.estimated_value, money("20000"));
    assert_eq!(sim.total_gain, money("10000"));
    assert_eq!(sim.exit_load, money("0"));

    assert_eq!(sim.matched_lots.len(), 1);
    let lot = &sim.matched_lots[0];
    assert_eq!(lot.tax_type, TaxType::Ltcg);
    assert_eq!(lot.section, TaxSection::Sec112A12_5);
    assert_eq!(lot.tax_rate, dec("0.125")); // 12.5%!
    assert_eq!(lot.tax_before_cess, money("1250")); // 10000 * 12.5% = 1250
    assert_eq!(lot.cess, money("50")); // 1250 * 4% = 50
    assert_eq!(lot.estimated_tax, money("1300")); // 1250 + 50 = 1300
}

#[test]
fn test_withdrawal_simulation_stcg_20_and_exit_load() {
    // Buy 100 units @ 100 on 2024-05-01 (Rs 10,000)
    // Sell on 2024-08-01 (post Budget 2024) @ 200 (Market value Rs 20,000)
    // Holding < 365 days -> STCG @ 20%
    // Exit load = 1% on 20,000 = Rs 200
    // Gain net of exit load = 20,000 - 10,000 - 200 = Rs 9,800
    // Tax before cess = 9,800 * 20% = Rs 1,960
    // Cess = 1,960 * 4% = Rs 78.40
    let item = fixture_item("rules_cases", "withdrawal_simulation_stcg_20_and_exit_load");
    let txs = vec![tx(
        "t1",
        fixture_date(field_str(item, "buy_date")),
        TransactionType::Buy,
        units(field_str(item, "units")),
        nav(field_str(item, "buy_nav")),
    )];

    let sim = simulate_sell_transactions_with_metadata(
        field_str(item, "asset_name"),
        AssetType::MutualFund,
        &txs,
        units(field_str(item, "units")),
        fixture_date(field_str(item, "sell_date")),
        nav(field_str(item, "sell_nav")),
        dec(field_str(item, "tax_slab")),
        None,
        None,
    )
    .expect("simulation succeeded");

    assert_eq!(sim.estimated_value, money("20000"));
    assert_eq!(sim.exit_load, money("200"));
    assert_eq!(sim.total_gain, money("9800")); // reduced by transfer expenses!

    assert_eq!(sim.matched_lots.len(), 1);
    let lot = &sim.matched_lots[0];
    assert_eq!(lot.tax_type, TaxType::Stcg);
    assert_eq!(lot.section, TaxSection::Sec111A20);
    assert_eq!(lot.tax_rate, dec("0.20")); // 20%!
    assert_eq!(lot.tax_before_cess, money("1960"));
    assert_eq!(lot.cess, money("78.40"));
    assert_eq!(lot.estimated_tax, money("2038.40"));
}

fn construct_test_tax_report(
    fy: &str,
    net_realized: Money,
    quarterly_gains: &[Money],
    exempt_112a: Money,
    taxable_stcg: Money,
    taxable_ltcg: Money,
) -> TaxReport {
    use std::collections::HashMap;
    let mut quarters = HashMap::new();
    let q_names = [
        AdvanceTaxQuarter::Q1.as_str(),
        AdvanceTaxQuarter::Q2A.as_str(),
        AdvanceTaxQuarter::Q2B.as_str(),
        AdvanceTaxQuarter::Q3.as_str(),
        AdvanceTaxQuarter::Q4.as_str(),
        AdvanceTaxQuarter::Q5.as_str(),
    ];
    for (i, &name) in q_names.iter().enumerate() {
        let gain = quarterly_gains.get(i).copied().unwrap_or(Money::ZERO);
        let q_data = portfolio_core::tax::TableFQuarterData {
            ltcg12_5: gain,
            total_gain: gain,
            ..Default::default()
        };
        quarters.insert(name.to_string(), q_data);
    }

    let summary = portfolio_core::tax::TaxPortfolioSummary {
        has_synthetic_anchors: false,
        realized: portfolio_core::tax::TaxCategorySummary {
            stcg: taxable_stcg,
            ltcg: taxable_ltcg,
            slab: Money::ZERO,
            total: net_realized,
            taxable_stcg,
            taxable_ltcg,
            taxable_slab: Money::ZERO,
            details: Vec::new(),
        },
        unrealized: Default::default(),
        table_f: Some(portfolio_core::tax::AdvanceTaxAccrualMatrix {
            quarters,
            quarter_totals: HashMap::new(),
            ..Default::default()
        }),
        section_totals: None,
    };

    TaxReport::new(fy, summary, exempt_112a)
}

fn report_from_fixture_check(check: &serde_json::Value) -> TaxReport {
    let quarterly_gains: Vec<Money> = field_array(check, "quarterly_gains")
        .iter()
        .map(|value| money(value.as_str().expect("string quarterly gain")))
        .collect();
    construct_test_tax_report(
        field_str(check, "financial_year"),
        money(field_str(check, "net_realized")),
        &quarterly_gains,
        money(field_str(check, "exempt_ltcg_112a")),
        money(field_str(check, "taxable_stcg")),
        money(field_str(check, "taxable_ltcg")),
    )
}

#[test]
fn test_itr_invariant_gate_rejects_quarterly_mismatch() {
    // Total net realized is 500, but quarterly gains sum to 100
    let item = fixture_item("itr_cases", "itr_invariant_gate_rejects_quarterly_mismatch");
    let invalid_report = report_from_fixture_check(&field_array(item, "checks")[0]);
    let result = verify_itr_invariants(&invalid_report);
    assert!(result.is_err());
    match result.unwrap_err() {
        TaxInvariantError::QuarterlyMismatch {
            quarterly_sum,
            net_realized,
        } => {
            assert_eq!(quarterly_sum, money("100"));
            assert_eq!(net_realized, money("500"));
        }
        err => panic!("Unexpected error: {:?}", err),
    }
}

#[test]
fn test_itr_invariant_gate_rejects_exceeding_112a_exemption() {
    // FY 2024-25 limit is 125,000, claiming 130,000
    let item = fixture_item(
        "itr_cases",
        "itr_invariant_gate_rejects_exceeding_112a_exemption",
    );
    let checks = field_array(item, "checks");
    let invalid_report = report_from_fixture_check(&checks[0]);
    let result = verify_itr_invariants(&invalid_report);
    assert!(result.is_err());
    match result.unwrap_err() {
        TaxInvariantError::ExemptionExceedsLimit { claimed, limit } => {
            assert_eq!(claimed, money("130000"));
            assert_eq!(limit, money("125000"));
        }
        err => panic!("Unexpected error: {:?}", err),
    }

    // FY 2023-24 limit is 100,000, claiming 105,000
    let invalid_pre_report = report_from_fixture_check(&checks[1]);
    let result_pre = verify_itr_invariants(&invalid_pre_report);
    assert!(result_pre.is_err());
}

#[test]
fn test_itr_invariant_gate_rejects_negative_112a_exemption() {
    let item = fixture_item(
        "itr_cases",
        "itr_invariant_gate_rejects_negative_112a_exemption",
    );
    let invalid_report = report_from_fixture_check(&field_array(item, "checks")[0]);
    let result = verify_itr_invariants(&invalid_report);
    assert!(result.is_err());
    match result.unwrap_err() {
        TaxInvariantError::NegativeExemption { claimed } => {
            assert_eq!(claimed, money("-5000"));
        }
        err => panic!("Unexpected error: {:?}", err),
    }
}

#[test]
fn test_itr_invariant_gate_rejects_negative_taxable_gain() {
    let item = fixture_item(
        "itr_cases",
        "itr_invariant_gate_rejects_negative_taxable_gain",
    );
    let invalid_report = report_from_fixture_check(&field_array(item, "checks")[0]);
    let result = verify_itr_invariants(&invalid_report);
    assert!(result.is_err());
    match result.unwrap_err() {
        TaxInvariantError::NegativeTaxableGain { taxable_gain } => {
            assert_eq!(taxable_gain, money("-50"));
        }
        err => panic!("Unexpected error: {:?}", err),
    }
}

#[test]
fn test_itr_invariant_gate_accepts_valid_report() {
    let item = fixture_item("itr_cases", "itr_invariant_gate_accepts_valid_report");
    let valid_report = report_from_fixture_check(&field_array(item, "checks")[0]);
    assert!(verify_itr_invariants(&valid_report).is_ok());
}

#[test]
fn test_section_112a_harvest_ticket_compliance() {
    use portfolio_core::tax::harvesting::{
        FolioHarvestingInput, generate_section_112a_harvest_ticket,
    };

    let item = fixture_item("rules_cases", "section_112a_harvest_ticket_compliance");
    let holdings = field_array(item, "holdings");
    let equity_holding = &holdings[0];
    let elss_holding = &holdings[1];
    let pp_holding = &holdings[2];
    let as_of = fixture_date(field_str(item, "as_of"));
    let realized_ltcg = money(field_str(item, "realized_ltcg_fy"));

    // 1. Standard Equity Fund: purchased on 2023-01-01 (>365d, no exit load)
    let equity_txs = vec![tx(
        "tx-eq1",
        fixture_date(field_str(equity_holding, "buy_date")),
        TransactionType::Buy,
        units(field_str(equity_holding, "units")),
        nav(field_str(equity_holding, "buy_nav")),
    )];
    let equity_input = FolioHarvestingInput::new(
        field_str(equity_holding, "asset_name"),
        AssetType::MutualFund,
        &equity_txs,
        nav(field_str(equity_holding, "current_nav")),
    )
    .with_folio_id(field_str(equity_holding, "folio_id"));

    // 2. ELSS Fund: purchased on 2023-01-01 (774 days holding: >365d LTCG, but <1095d LOCKED)
    let elss_txs = vec![tx(
        "tx-elss1",
        fixture_date(field_str(elss_holding, "buy_date")),
        TransactionType::Buy,
        units(field_str(elss_holding, "units")),
        nav(field_str(elss_holding, "buy_nav")),
    )];
    let elss_input = FolioHarvestingInput::new(
        field_str(elss_holding, "asset_name"),
        AssetType::MutualFund,
        &elss_txs,
        nav(field_str(elss_holding, "current_nav")),
    )
    .with_folio_id(field_str(elss_holding, "folio_id"));

    // 3. Parag Parikh Flexi Cap: purchased on 2024-01-01 (439 days holding: >365d LTCG, but 1% exit load active <730d)
    let pp_txs = vec![tx(
        "tx-pp1",
        fixture_date(field_str(pp_holding, "buy_date")),
        TransactionType::Buy,
        units(field_str(pp_holding, "units")),
        nav(field_str(pp_holding, "buy_nav")),
    )];
    let pp_input = FolioHarvestingInput::new(
        field_str(pp_holding, "asset_name"),
        AssetType::MutualFund,
        &pp_txs,
        nav(field_str(pp_holding, "current_nav")),
    )
    .with_folio_id(field_str(pp_holding, "folio_id"));

    let inputs = vec![equity_input, elss_input, pp_input];

    let ticket = generate_section_112a_harvest_ticket(&inputs, as_of, realized_ltcg, None);

    // Statutory ₹1.25L exemption - ₹50k realized = ₹75,000 remaining
    assert_eq!(ticket.remaining_exemption, money("75000"));
    assert_eq!(ticket.realized_ltcg_fy, money("50000"));

    // ELSS and Parag Parikh must be excluded from opportunities
    assert_eq!(ticket.opportunities.len(), 1);
    let op = &ticket.opportunities[0];
    assert_eq!(op.folio_id.as_deref(), Some("folio-eq1"));
    assert_eq!(
        op.scheme_name,
        "Mirae Asset Large Cap Fund - Direct Plan - Growth"
    );
    assert_eq!(op.unrealized_gain, money("50000")); // Full 50k unrealized gain is harvested
    assert_eq!(ticket.total_potential_harvest, money("50000"));
    // Statutory savings @ 12.5% = ₹6,250
    assert_eq!(ticket.estimated_tax_savings, money("6250"));
}

#[test]
fn test_fy_scoped_tax_report_and_schedule_cg_csv_generation() {
    use portfolio_core::holdings::{Transaction, TransactionType};
    use portfolio_core::tax::{
        TaxReport, available_financial_years, calculate_portfolio_tax_for_fy,
        generate_itr_schedule_cg_csv,
    };
    use portfolio_core::types::{AssetType, Money, Nav, Units};

    let item = fixture_item(
        "report_totals_cases",
        "fy_scoped_tax_report_and_schedule_cg_csv_generation",
    );
    let buy_units = Units::from_str(field_str(item, "units")).unwrap();
    let buy_nav = Nav::from_str(field_str(item, "buy_nav")).unwrap();
    let sell_nav = Nav::from_str(field_str(item, "sell_nav")).unwrap();
    let txs = vec![
        Transaction {
            id: "b1".to_string(),
            date: NaiveDate::from_str(field_str(item, "buy_date")).unwrap(),
            tx_type: TransactionType::Purchase,
            amount: buy_units * buy_nav,
            units: buy_units,
            nav: buy_nav,
            balance: buy_units,
            external_id: None,
        },
        Transaction {
            id: "s1".to_string(),
            date: NaiveDate::from_str(field_str(item, "sell_date")).unwrap(),
            tx_type: TransactionType::Redemption,
            amount: buy_units * sell_nav,
            units: buy_units,
            nav: sell_nav,
            balance: Units::ZERO,
            external_id: None,
        },
    ];

    let summary = calculate_portfolio_tax_for_fy(
        field_str(item, "asset_name"),
        AssetType::MutualFund,
        &txs,
        sell_nav,
        Decimal::from_str(field_str(item, "tax_slab")).unwrap(),
        None,
        field_str(item, "financial_year"),
    )
    .expect("FY 2024-25 summary");

    let fys = available_financial_years(&summary.realized.details);
    assert!(fys.contains(&"2024-25".to_string()));

    let report = TaxReport {
        financial_year: "2024-25".to_string(),
        assessment_year: Some("2025-26".to_string()),
        assessee_name: Some("Aarav Sharma".to_string()),
        pan: portfolio_core::types::Pan::from_str("ABCDE1234F").ok(),
        summary,
        exempt_ltcg_112a: Money::from_str("50000").unwrap(),
    };
    let csv = generate_itr_schedule_cg_csv(&report);
    assert!(csv.contains("Synthetic Equity Fund"));
}

#[test]
fn test_cost_inflation_index_table_coverage() {
    use portfolio_core::tax::constants::cost_inflation_index;
    let item = fixture_item("rules_cases", "cost_inflation_index_table_coverage");
    let range_start = item
        .get("range_start")
        .and_then(serde_json::Value::as_i64)
        .expect("range_start") as i32;
    let range_count = item
        .get("range_count")
        .and_then(serde_json::Value::as_i64)
        .expect("range_count") as i32;
    let out_of_range_year = item
        .get("out_of_range_year")
        .and_then(serde_json::Value::as_i64)
        .expect("out_of_range_year") as i32;
    assert_eq!(range_start, 2001);
    assert_eq!(range_start + range_count - 1, 2025);
    assert_eq!(out_of_range_year, 1999);
    for year in 2001..=2025 {
        assert!(cost_inflation_index(year).is_some());
    }
    assert!(cost_inflation_index(1999).is_none());
}

#[test]
fn test_exit_load_parag_parikh_liquid_and_arbitrage_are_zero() {
    use portfolio_core::tax::rules::get_exit_load;
    use portfolio_core::types::{AssetType, Money};
    let item = fixture_item(
        "rules_cases",
        "exit_load_parag_parikh_liquid_and_arbitrage_are_zero",
    );
    let checks = field_array(item, "checks");
    let check = |index: usize| &checks[index];
    let buy = NaiveDate::from_str(field_str(check(0), "buy_date")).unwrap();
    let sell = NaiveDate::from_str(field_str(check(0), "sell_date")).unwrap();
    let val = Money::from_str(field_str(check(0), "value")).unwrap();
    assert_eq!(
        get_exit_load(
            field_str(check(0), "asset_name"),
            AssetType::MutualFund,
            buy,
            sell,
            val,
            None
        ),
        Money::ZERO
    );
    assert_eq!(
        get_exit_load(
            field_str(check(1), "asset_name"),
            AssetType::MutualFund,
            buy,
            sell,
            val,
            None
        ),
        Money::ZERO
    );
    assert_eq!(
        get_exit_load(
            field_str(check(2), "asset_name"),
            AssetType::MutualFund,
            buy,
            sell,
            val,
            None
        ),
        Money::ZERO
    );
    assert!(
        get_exit_load(
            field_str(check(3), "asset_name"),
            AssetType::MutualFund,
            buy,
            sell,
            val,
            None
        ) > Money::ZERO
    );
}

#[test]
fn test_table_f_and_section_totals_serialize_money_as_json_numbers() {
    use portfolio_core::tax::{
        AdvanceTaxAccrualMatrix, BuyLot, SectionTotalData, build_advance_tax_matrix,
        build_section_totals, calculate_gain,
    };

    let item = fixture_item(
        "report_totals_cases",
        "table_f_and_section_totals_serialize_money_as_json_numbers",
    );
    let buy_units = units(field_str(item, "units"));
    let buy_nav = nav(field_str(item, "buy_nav"));
    let buy_lot = BuyLot::new(
        fixture_date(field_str(item, "buy_date")),
        buy_units,
        buy_nav,
        buy_units * buy_nav,
    );
    let gain = calculate_gain(
        field_str(item, "asset_name"),
        AssetType::MutualFund,
        &buy_lot,
        buy_units,
        nav(field_str(item, "sell_nav")),
        fixture_date(field_str(item, "sell_date")),
        Decimal::from_str(field_str(item, "tax_slab")).unwrap(),
        None,
    );

    let matrix = build_advance_tax_matrix(std::slice::from_ref(&gain));
    let matrix_json = serde_json::to_value(&matrix).expect("serialize AdvanceTaxAccrualMatrix");
    let q2b = &matrix_json["quarters"]["Q2b (23/07 - 15/09)"];
    assert!(
        q2b["ltcg12_5"].is_number(),
        "ltcg12_5 must serialize as JSON number"
    );
    assert!(
        q2b["totalGain"].is_number(),
        "totalGain must serialize as JSON number"
    );
    assert!(
        q2b["estimatedTax"].is_number(),
        "estimatedTax must serialize as JSON number"
    );
    assert!(
        matrix_json["quarterTotals"]["Q2b (23/07 - 15/09)"].is_number(),
        "quarterTotals entry must serialize as JSON number"
    );

    let matrix_roundtrip: AdvanceTaxAccrualMatrix =
        serde_json::from_value(matrix_json).expect("round-trip AdvanceTaxAccrualMatrix");
    assert_eq!(matrix_roundtrip, matrix);

    let section_totals = build_section_totals(&[gain]);
    let section_json = serde_json::to_value(&section_totals).expect("serialize SectionTotalsMap");
    let first_section = section_json.as_object().unwrap().values().next().unwrap();
    assert!(
        first_section["totalGain"].is_number(),
        "SectionTotalData.totalGain must serialize as JSON number"
    );
    assert!(
        first_section["totalTax"].is_number(),
        "SectionTotalData.totalTax must serialize as JSON number"
    );

    let section_roundtrip: std::collections::HashMap<String, SectionTotalData> =
        serde_json::from_value(section_json).expect("round-trip SectionTotalsMap");
    assert_eq!(section_roundtrip, section_totals);
}

fn field_bool(item: &serde_json::Value, key: &str) -> bool {
    item.get(key)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or_else(|| panic!("missing bool {key}"))
}

fn fixture_optional_nav(item: &serde_json::Value, key: &str) -> Option<Nav> {
    item.get(key).and_then(serde_json::Value::as_str).map(nav)
}

/// Runs `compute_deemed_cost` on one canonical branch fixture.
fn run_deemed_cost_case(id: &str) -> (Money, bool, Nav, Money) {
    let item = fixture_item("deemed_cost_cases", id);
    let (deemed_cost, is_grandfathered, _status, fmv_nav, total_fmv) = compute_deemed_cost(
        fixture_date(field_str(item, "buy_date")),
        fixture_date(field_str(item, "sell_date")),
        units(field_str(item, "units")),
        nav(field_str(item, "buy_nav")),
        nav(field_str(item, "sell_nav")),
        fixture_optional_nav(item, "fmv_nav"),
        field_bool(item, "is_equity"),
        field_bool(item, "is_anchor"),
    );
    (deemed_cost, is_grandfathered, fmv_nav, total_fmv)
}

#[test]
fn test_deemed_cost_debt_ltcg_cii_indexed_gain_pre_budget() {
    // Bought FY 2015-16 (CII 254), sold FY 2023-24 (CII 348) before the Budget
    // 2024 cutoff: indexed cost = 10000.00 * 348 / 254 = 13700.7874 -> 13700.79.
    let (deemed_cost, is_grandfathered, fmv_nav, total_fmv) =
        run_deemed_cost_case("debt_ltcg_cii_indexed_gain_pre_budget");
    assert_eq!(deemed_cost, money("13700.79"));
    assert!(is_grandfathered);
    assert_eq!(fmv_nav, nav("0"));
    assert_eq!(total_fmv, money("0"));
}

#[test]
fn test_deemed_cost_debt_ltcg_post_budget_no_indexation() {
    // Held long-term and bought before Section 50AA, but sold after 23-Jul-2024:
    // grandfathered flag stays true while the cost is not indexed.
    let (deemed_cost, is_grandfathered, fmv_nav, total_fmv) =
        run_deemed_cost_case("debt_ltcg_post_budget_no_indexation");
    assert_eq!(deemed_cost, money("10000.00"));
    assert!(is_grandfathered);
    assert_eq!(fmv_nav, nav("0"));
    assert_eq!(total_fmv, money("0"));
}

#[test]
fn test_deemed_cost_debt_short_term_skips_grandfathering() {
    // Held 7 months: the pre-50AA regime flag is set (grandfathered), but the
    // short-term gain is slab-taxed and the cost is not indexed.
    let (deemed_cost, is_grandfathered, fmv_nav, total_fmv) =
        run_deemed_cost_case("debt_short_term_skips_grandfathering");
    assert_eq!(deemed_cost, money("10000.00"));
    assert!(is_grandfathered);
    assert_eq!(fmv_nav, nav("0"));
    assert_eq!(total_fmv, money("0"));
}

#[test]
fn test_deemed_cost_equity_grandfathering_anchor_bypass() {
    // A synthetic anchor lot bypasses Section 55(2)(ac) even when the other
    // conditions (equity, pre-2018, long-term) hold.
    let (deemed_cost, is_grandfathered, fmv_nav, total_fmv) =
        run_deemed_cost_case("equity_grandfathering_anchor_bypass");
    assert_eq!(deemed_cost, money("10000.00"));
    assert!(!is_grandfathered);
    assert_eq!(fmv_nav, nav("0"));
    assert_eq!(total_fmv, money("0"));
}

#[test]
fn test_deemed_cost_equity_grandfathering_missing_fmv() {
    // Pre-2018 equity with no FMV recorded: grandfathered, but cost stays actual
    // and the FMV projection is zero.
    let (deemed_cost, is_grandfathered, fmv_nav, total_fmv) =
        run_deemed_cost_case("equity_grandfathering_missing_fmv");
    assert_eq!(deemed_cost, money("10000.00"));
    assert!(is_grandfathered);
    assert_eq!(fmv_nav, nav("0"));
    assert_eq!(total_fmv, money("0"));
}

#[test]
fn test_deemed_cost_debt_missing_cii_year_falls_back_to_cost() {
    // Buy FY 2000-01 is outside the CII table (which starts at 2001): the kernel
    // keeps the actual cost and still reports the pre-50AA grandfathering flag.
    let (deemed_cost, is_grandfathered, fmv_nav, total_fmv) =
        run_deemed_cost_case("debt_missing_cii_year_falls_back_to_cost");
    assert_eq!(deemed_cost, money("10000.00"));
    assert!(is_grandfathered);
    assert_eq!(fmv_nav, nav("0"));
    assert_eq!(total_fmv, money("0"));
}
