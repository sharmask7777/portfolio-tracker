#![allow(missing_docs, clippy::unwrap_used, clippy::panic)]

use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::str::FromStr;

use portfolio_core::holdings::{Transaction, TransactionType, get_latest_units};
use portfolio_core::performance::{PerformanceOptions, get_metrics};
use portfolio_core::tax::{
    HoldingType, TaxClassification, TaxType, apply_capital_loss_set_off_with_slab,
    compute_deemed_cost, is_equity,
};
use portfolio_core::types::{AssetType, Money, Nav, Units};
use portfolio_core::xray::{CommonStock, FundOverlap};

const HOLDINGS_SCENARIO_JSON: &str = include_str!("../../../formal/scenarios/holdings.json");

fn holdings_scenarios() -> &'static serde_json::Value {
    use std::sync::OnceLock;
    static SCENARIOS: OnceLock<serde_json::Value> = OnceLock::new();
    SCENARIOS.get_or_init(|| {
        serde_json::from_str(HOLDINGS_SCENARIO_JSON)
            .unwrap_or_else(|_| panic!("valid holdings scenario fixture JSON"))
    })
}

fn holdings_fixture_item(id: &str) -> &'static serde_json::Value {
    holdings_scenarios()
        .get("holdings_cases")
        .and_then(serde_json::Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(serde_json::Value::as_str) == Some(id))
        })
        .unwrap_or_else(|| panic!("missing holdings fixture {id}"))
}

fn fixture_str<'a>(item: &'a serde_json::Value, key: &str) -> &'a str {
    item.get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("missing string field {key}"))
}

fn fixture_transaction_type(value: &str) -> TransactionType {
    match value {
        "Purchase" => TransactionType::Purchase,
        "PurchaseSip" => TransactionType::PurchaseSip,
        "Redemption" => TransactionType::Redemption,
        "Buy" => TransactionType::Buy,
        "Sell" => TransactionType::Sell,
        "SwitchIn" => TransactionType::SwitchIn,
        "SwitchOut" => TransactionType::SwitchOut,
        "DividendPayout" => TransactionType::DividendPayout,
        "DividendReinvestment" => TransactionType::DividendReinvestment,
        "Reversal" => TransactionType::Reversal,
        "StampDuty" => TransactionType::StampDuty,
        "Other" => TransactionType::Other,
        other => panic!("unsupported fixture transaction type {other}"),
    }
}

fn fixture_transactions(item: &serde_json::Value) -> Vec<Transaction> {
    item.get("transactions")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing transactions array"))
        .iter()
        .map(parse_fixture_transaction)
        .collect()
}

fn parse_fixture_transaction(tx: &serde_json::Value) -> Transaction {
    Transaction::new(
        fixture_str(tx, "id"),
        NaiveDate::from_str(fixture_str(tx, "date"))
            .unwrap_or_else(|_| panic!("valid fixture date")),
        fixture_transaction_type(fixture_str(tx, "tx_type")),
        Money::from_str(fixture_str(tx, "amount"))
            .unwrap_or_else(|_| panic!("valid fixture amount")),
        Units::from_str(fixture_str(tx, "units")).unwrap_or_else(|_| panic!("valid fixture units")),
        Nav::from_str(fixture_str(tx, "nav")).unwrap_or_else(|_| panic!("valid fixture nav")),
        Units::from_str(fixture_str(tx, "balance"))
            .unwrap_or_else(|_| panic!("valid fixture balance")),
    )
}

const PERFORMANCE_SCENARIO_JSON: &str = include_str!("../../../formal/scenarios/performance.json");

fn performance_scenarios() -> &'static serde_json::Value {
    use std::sync::OnceLock;
    static SCENARIOS: OnceLock<serde_json::Value> = OnceLock::new();
    SCENARIOS.get_or_init(|| {
        serde_json::from_str(PERFORMANCE_SCENARIO_JSON)
            .unwrap_or_else(|_| panic!("valid performance scenario fixture JSON"))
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

const XRAY_SCENARIO_JSON: &str = include_str!("../../../formal/scenarios/xray.json");

fn xray_scenarios() -> &'static serde_json::Value {
    use std::sync::OnceLock;
    static SCENARIOS: OnceLock<serde_json::Value> = OnceLock::new();
    SCENARIOS.get_or_init(|| {
        serde_json::from_str(XRAY_SCENARIO_JSON)
            .unwrap_or_else(|_| panic!("valid X-Ray scenario fixture JSON"))
    })
}

fn xray_fixture_item(id: &str) -> &'static serde_json::Value {
    xray_scenarios()
        .get("xray_cases")
        .and_then(serde_json::Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(serde_json::Value::as_str) == Some(id))
        })
        .unwrap_or_else(|| panic!("missing X-Ray fixture {id}"))
}

fn fixture_bool(item: &serde_json::Value, key: &str) -> bool {
    item.get(key)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or_else(|| panic!("missing bool field {key}"))
}

const DEFENSIVE_SCENARIO_JSON: &str =
    include_str!("../../../formal/scenarios/defensive_remaining.json");

fn defensive_scenarios() -> &'static serde_json::Value {
    use std::sync::OnceLock;
    static SCENARIOS: OnceLock<serde_json::Value> = OnceLock::new();
    SCENARIOS.get_or_init(|| {
        serde_json::from_str(DEFENSIVE_SCENARIO_JSON)
            .unwrap_or_else(|_| panic!("valid defensive scenario fixture JSON"))
    })
}

fn defensive_fixture_item(id: &str) -> &'static serde_json::Value {
    defensive_scenarios()
        .get("defensive_cases")
        .and_then(serde_json::Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(serde_json::Value::as_str) == Some(id))
        })
        .unwrap_or_else(|| panic!("missing defensive fixture {id}"))
}

fn fixture_date(item: &serde_json::Value, key: &str) -> NaiveDate {
    NaiveDate::from_str(fixture_str(item, key))
        .unwrap_or_else(|_| panic!("valid fixture date {key}"))
}

fn fixture_asset_type(value: &str) -> AssetType {
    match value {
        "MutualFund" => AssetType::MutualFund,
        "Stock" => AssetType::Stock,
        "FixedDeposit" => AssetType::FixedDeposit,
        "Epf" => AssetType::Epf,
        "Ppf" => AssetType::Ppf,
        "Sgb" => AssetType::Sgb,
        "PhysicalGold" => AssetType::PhysicalGold,
        other => panic!("unsupported fixture asset kind {other}"),
    }
}

fn fixture_holding_type(value: &str) -> HoldingType {
    match value {
        "ShortTerm" => HoldingType::ShortTerm,
        "LongTerm" => HoldingType::LongTerm,
        other => panic!("unsupported fixture holding kind {other}"),
    }
}

fn fixture_tax_type(value: &str) -> TaxType {
    match value {
        "Stcg" => TaxType::Stcg,
        "Ltcg" => TaxType::Ltcg,
        "Slab" => TaxType::Slab,
        other => panic!("unsupported fixture tax type {other}"),
    }
}

fn units(value: &str) -> Units {
    Units::from_str(value).unwrap_or_else(|_| panic!("valid fixture units {value}"))
}

fn nav(value: &str) -> Nav {
    Nav::from_str(value).unwrap_or_else(|_| panic!("valid fixture nav {value}"))
}

fn fixture_asset_category(value: &str) -> portfolio_core::classification::AssetCategory {
    use portfolio_core::classification::AssetCategory;
    match value {
        "Equity" => AssetCategory::Equity,
        "Debt" => AssetCategory::Debt,
        "Hybrid" => AssetCategory::Hybrid,
        "Gold" => AssetCategory::Gold,
        "Cash" => AssetCategory::Cash,
        "Arbitrage" => AssetCategory::Arbitrage,
        "Other" => AssetCategory::Other,
        other => panic!("unsupported fixture asset category {other}"),
    }
}

#[test]
fn test_get_latest_units_fractional_dust_does_not_resurrect_earlier_balance() {
    // Buy 500 units with balance 500
    // Then redeem with remaining balance recorded as 0.0004 (fractional dust < 0.001)
    let item = holdings_fixture_item(
        "get_latest_units_fractional_dust_does_not_resurrect_earlier_balance",
    );
    let txs = fixture_transactions(item);

    let latest_units = get_latest_units(&txs);
    assert_eq!(
        latest_units,
        Units::ZERO,
        "Fractional dust below 0.001 must return 0 units, NOT resurrect the 500 units from tx-1!"
    );
}

#[test]
fn test_get_latest_units_falls_back_to_fifo_when_balances_are_zero() {
    // Imported transactions without balance tracking (all balance = 0)
    let item = holdings_fixture_item("get_latest_units_falls_back_to_fifo_when_balances_are_zero");
    let txs = fixture_transactions(item);

    let latest_units = get_latest_units(&txs);
    assert_eq!(
        latest_units,
        Units::from_str("150.0000").unwrap(),
        "When transaction balances are zero/unpopulated, FIFO lots must derive the true active units!"
    );
}

#[test]
fn test_get_metrics_as_of_date_evaluation_for_active_holding() {
    // Single purchase on 2023-01-01 evaluated on 2024-01-01 with current NAV 150
    let item = performance_fixture_item("get_metrics_as_of_date_evaluation_for_active_holding");
    let txs = fixture_transactions(item);

    let current_nav = Nav::from_str(fixture_str(item, "current_nav")).unwrap();
    let options = PerformanceOptions::new()
        .with_as_of_date(NaiveDate::from_str(fixture_str(item, "as_of_date")).unwrap());
    let metrics = get_metrics(&txs, current_nav, Some(options));

    assert_eq!(
        metrics.invested_amount,
        Money::from_str(fixture_str(item, "expected_invested_amount")).unwrap()
    );
    assert_eq!(
        metrics.current_value,
        Money::from_str(fixture_str(item, "expected_current_value")).unwrap()
    );
    assert!(
        metrics.xirr.is_some(),
        "XIRR must be computable for active holding when evaluated at valuation date!"
    );
    assert!(
        metrics.cagr.is_some(),
        "CAGR must be computable for active holding held across 1 year!"
    );
}

#[test]
fn test_dividend_reinvestment_does_not_count_as_external_cash_outflow() {
    let item =
        performance_fixture_item("dividend_reinvestment_does_not_count_as_external_cash_outflow");
    let entry = item
        .get("transaction")
        .expect("performance fixture transaction");
    let t_div = parse_fixture_transaction(entry);

    assert_eq!(
        t_div.cash_flow_amount(),
        Money::from_str(fixture_str(item, "expected_cash_flow")).unwrap(),
        "DividendReinvestment does not take external cash from investor bank account, cash flow must be 0 for XIRR!"
    );
}

#[test]
fn test_leap_year_holding_period_statutory_anniversary() {
    // Bought on 2024-01-01 (2024 is leap year, 366 days).
    // Sold on 2024-12-31: exactly 365 days elapsed, but NOT more than 12 months (anniversary is 2025-01-01).
    // Sold on 2025-01-02: more than 12 months -> Long-Term
    let item = defensive_fixture_item("leap_year_holding_period_statutory_anniversary");
    let checks = item
        .get("checks")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing fixture checks"));
    for check in checks {
        let buy_date = fixture_date(check, "buy_date");
        let sell_date = fixture_date(check, "sell_date");
        let classification = TaxClassification::classify(
            fixture_bool(check, "is_equity"),
            buy_date,
            sell_date,
            Decimal::from_str(fixture_str(check, "tax_slab")).unwrap(),
        );
        assert_eq!(
            classification.holding_type,
            fixture_holding_type(fixture_str(check, "expected_holding_kind")),
            "Selling before completing 12 months in a leap year is Short-Term Capital Gain (<= 12 months)!"
        );
        assert_eq!(
            classification.tax_type,
            fixture_tax_type(fixture_str(check, "expected_tax_kind"))
        );
    }
}

#[test]
fn test_gold_silver_and_international_funds_are_not_equity() {
    let item = defensive_fixture_item("gold_silver_and_international_funds_are_not_equity");
    let asset_type = fixture_asset_type(fixture_str(item, "asset_kind"));
    let checks = item
        .get("checks")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing fixture checks"));
    for check in checks {
        assert_eq!(
            is_equity(asset_type, fixture_str(check, "name")),
            fixture_bool(check, "expected")
        );
    }
}

#[test]
fn test_grandfathering_not_applied_to_short_term_redemptions() {
    // Bought 2018-01-05 (before Jan 31, 2018), but sold 2018-05-10 (holding period ~4 months, STCG)
    let item = defensive_fixture_item("grandfathering_not_applied_to_short_term_redemptions");
    let buy_date = fixture_date(item, "buy_date");
    let sell_date = fixture_date(item, "sell_date");
    let sell_units = units(fixture_str(item, "units"));
    let buy_nav = nav(fixture_str(item, "buy_nav"));
    let sell_nav = nav(fixture_str(item, "sell_nav"));
    let fmv = Some(nav(fixture_str(item, "fmv_nav")));

    let (deemed_cost, is_gf, _, _, _) = compute_deemed_cost(
        buy_date, sell_date, sell_units, buy_nav, sell_nav, fmv, true, false,
    );

    assert_eq!(
        is_gf,
        fixture_bool(item, "expected_is_grandfathered"),
        "Short-term capital asset can never be grandfathered under Section 55(2)(ac)!"
    );
    assert_eq!(
        deemed_cost,
        Money::from_str(fixture_str(item, "expected_deemed_cost")).unwrap(),
        "Deemed cost for short-term gain must be actual cost of acquisition!"
    );
}

#[test]
fn test_section_50aa_debt_loss_set_off_with_stcg() {
    // Taxpayer has:
    // - Section 50AA Debt STCL of -₹20,000 (realized_slab = -20000)
    // - Equity STCG of +₹50,000 (realized_stcg = +50000)
    // - Equity LTCG of +₹30,000 (realized_ltcg = +30000)
    let item = defensive_fixture_item("section_50aa_debt_loss_set_off_with_stcg");
    let stcg = Money::from_str(fixture_str(item, "realized_stcg")).unwrap();
    let ltcg = Money::from_str(fixture_str(item, "realized_ltcg")).unwrap();
    let slab_loss = Money::from_str(fixture_str(item, "realized_slab")).unwrap();

    let (taxable_stcg, taxable_ltcg, taxable_slab) =
        apply_capital_loss_set_off_with_slab(stcg, ltcg, slab_loss);

    assert_eq!(
        taxable_slab,
        Money::from_str(fixture_str(item, "expected_taxable_slab")).unwrap(),
        "Slab loss should be fully absorbed"
    );
    assert_eq!(
        taxable_stcg,
        Money::from_str(fixture_str(item, "expected_taxable_stcg")).unwrap(),
        "Section 50AA STCL of 20,000 should set off Equity STCG down to 30,000!"
    );
    assert_eq!(
        taxable_ltcg,
        Money::from_str(fixture_str(item, "expected_taxable_ltcg")).unwrap(),
        "LTCG remains untouched since STCL was absorbed by STCG"
    );
}

#[test]
fn test_fund_overlap_and_common_stock_serialize_numbers_as_floats() {
    let item = xray_fixture_item("fund_overlap_and_common_stock_serialize_numbers_as_floats");
    let stocks = item
        .get("common_stocks")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing fixture common_stocks"));
    let common_stocks: Vec<CommonStock> = stocks
        .iter()
        .map(|stock| CommonStock {
            name: fixture_str(stock, "name").to_string(),
            weight_a: Decimal::from_str(fixture_str(stock, "weight_a"))
                .unwrap_or_else(|_| panic!("valid fixture weight_a")),
            weight_b: Decimal::from_str(fixture_str(stock, "weight_b"))
                .unwrap_or_else(|_| panic!("valid fixture weight_b")),
        })
        .collect();
    let overlap = FundOverlap {
        fund_a: fixture_str(item, "fund_a").to_string(),
        fund_b: fixture_str(item, "fund_b").to_string(),
        overlap_percentage: Decimal::from_str(fixture_str(item, "overlap_percentage"))
            .unwrap_or_else(|_| panic!("valid fixture overlap_percentage")),
        common_stocks,
    };

    let json_str = serde_json::to_string(&overlap).unwrap();
    let fragments = item
        .get("expected_json_fragments")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing fixture expected_json_fragments"));
    let overlap_fragment = fragments
        .first()
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("missing overlap JSON fragment"));
    let weight_a_fragment = fragments
        .get(1)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("missing weightA JSON fragment"));
    let weight_b_fragment = fragments
        .get(2)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("missing weightB JSON fragment"));
    // Verify JSON contains numeric literals, not quoted strings
    assert!(
        json_str.contains(overlap_fragment),
        "overlapPercentage must serialize as float number, got: {}",
        json_str
    );
    assert!(
        json_str.contains(weight_a_fragment),
        "weightA must serialize as float number, got: {}",
        json_str
    );
    assert!(
        json_str.contains(weight_b_fragment),
        "weightB must serialize as float number, got: {}",
        json_str
    );
}

#[test]
fn test_get_latest_units_with_zeroed_intermediate_balances() {
    use portfolio_core::holdings::registry::get_latest_units;
    use portfolio_core::types::Units;

    let item = holdings_fixture_item("get_latest_units_with_zeroed_intermediate_balances");
    let txs = fixture_transactions(item);

    assert_eq!(get_latest_units(&txs), Units::new(Decimal::from(175)));
}

#[test]
fn test_reversal_lots_purchase_and_redemption() {
    use portfolio_core::holdings::lot::process_fifo_lots_with_summary;
    use portfolio_core::types::{Money, Units};

    // Purchase 100 units, then purchase reversal of -40 units -> 60 units left, 0 taxable depletions
    let item = holdings_fixture_item("reversal_lots_purchase_and_redemption");
    let txs = fixture_transactions(item);

    let summary = process_fifo_lots_with_summary(&txs);
    assert!(summary.has_synthetic_anchors);
    assert_eq!(summary.depletions.len(), 0);
    let remaining: Units = summary.active_lots.iter().map(|l| l.remaining_units).sum();
    assert_eq!(remaining, Units::new(Decimal::from(60)));

    // Redemption reversal credits units back as a fresh lot without emitting depletions.
    let redemption_case = item
        .get("additional_cases")
        .and_then(serde_json::Value::as_array)
        .and_then(|cases| cases.first())
        .unwrap_or_else(|| panic!("missing redemption reversal fixture case"));
    let redemption_txs = fixture_transactions(redemption_case);
    let redemption_summary = process_fifo_lots_with_summary(&redemption_txs);
    assert!(redemption_summary.has_synthetic_anchors);
    assert_eq!(redemption_summary.depletions.len(), 1);
    assert_eq!(
        redemption_summary.depletions[0].units,
        Units::from_str("40.0000").unwrap()
    );
    let redemption_remaining: Units = redemption_summary
        .active_lots
        .iter()
        .map(|l| l.remaining_units)
        .sum();
    assert_eq!(redemption_remaining, Units::new(Decimal::from(100)));
    assert_eq!(redemption_summary.active_lots.len(), 2);
    assert_eq!(
        redemption_summary.depletions[0].proceeds,
        Money::from_str("4400.00").unwrap()
    );
    assert_eq!(
        redemption_summary.depletions[0].cost_basis,
        Money::from_str("4000.00").unwrap()
    );
    assert_eq!(
        redemption_summary.depletions[0].realized_gain,
        Money::from_str("400.00").unwrap()
    );
}

#[test]
fn test_normalize_cas_tx_type_ordering() {
    use portfolio_core::parser::normalize_cas_tx_type;

    let item = defensive_fixture_item("normalize_cas_tx_type_ordering");
    let checks = item
        .get("checks")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing fixture checks"));
    for check in checks {
        assert_eq!(
            normalize_cas_tx_type(fixture_str(check, "raw")),
            fixture_str(check, "expected")
        );
    }
}

#[test]
fn test_build_portfolio_hierarchy_and_expense_analysis() {
    use portfolio_core::types::Money;
    use portfolio_core::xray::catalog::CatalogHolding;
    use portfolio_core::xray::hierarchy::{
        ExpenseSchemeInput, HierarchySchemeInput, build_portfolio_hierarchy,
        compute_expense_analysis,
    };
    use rust_decimal::Decimal;

    let item = xray_fixture_item("build_portfolio_hierarchy_and_expense_analysis");
    let raw_schemes = item
        .get("schemes")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing fixture schemes"));
    let schemes: Vec<HierarchySchemeInput> = raw_schemes
        .iter()
        .map(|scheme| {
            let holdings = scheme
                .get("holdings")
                .and_then(serde_json::Value::as_array)
                .map_or_else(Vec::new, |items| {
                    items
                        .iter()
                        .map(|holding| CatalogHolding {
                            name: fixture_str(holding, "name").to_string(),
                            sector: holding
                                .get("sector")
                                .and_then(serde_json::Value::as_str)
                                .map(str::to_string),
                            weight_pct: Decimal::from_str(fixture_str(holding, "weight_pct"))
                                .unwrap_or_else(|_| panic!("valid fixture weight_pct")),
                        })
                        .collect()
                });
            HierarchySchemeInput {
                scheme_name: fixture_str(scheme, "scheme_name").to_string(),
                asset_class: fixture_str(scheme, "asset_class").to_string(),
                is_arbitrage: fixture_bool(scheme, "is_arbitrage"),
                current_value: Money::from_str(fixture_str(scheme, "current_value"))
                    .unwrap_or_else(|_| panic!("valid fixture current_value")),
                holdings,
            }
        })
        .collect();

    let tree = build_portfolio_hierarchy(&schemes, fixture_bool(item, "exclude_arbitrage"));
    let expected_tree_count = item
        .get("expected_tree_count")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_else(|| panic!("missing expected_tree_count"));
    assert_eq!(
        tree.len(),
        usize::try_from(expected_tree_count).unwrap_or(0)
    );
    let expected_root_bps = item
        .get("expected_root_parent_bps")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| panic!("missing expected_root_parent_bps"));
    assert_eq!(tree[0].parent_bps, expected_root_bps);
    let expected_sector_bps_sum = item
        .get("expected_sector_bps_sum")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| panic!("missing expected_sector_bps_sum"));
    let sector_bps_sum: i64 = tree[0].children.iter().map(|c| c.parent_bps).sum();
    assert_eq!(sector_bps_sum, expected_sector_bps_sum);

    let raw_expenses = item
        .get("expense_schemes")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing fixture expense_schemes"));
    let expense_schemes: Vec<ExpenseSchemeInput> = raw_expenses
        .iter()
        .map(|scheme| ExpenseSchemeInput {
            scheme_name: fixture_str(scheme, "scheme_name").to_string(),
            current_value: Money::from_str(fixture_str(scheme, "current_value"))
                .unwrap_or_else(|_| panic!("valid fixture expense current_value")),
            explicit_ter_pct: scheme
                .get("explicit_ter_pct")
                .and_then(serde_json::Value::as_f64),
        })
        .collect();
    let exp = compute_expense_analysis(&expense_schemes);
    assert!(exp.potential_annual_savings.is_positive());
    let min_ter = fixture_str(item, "expected_weighted_avg_ter_min_exclusive")
        .parse::<f64>()
        .unwrap_or_else(|_| panic!("valid weighted average TER threshold"));
    assert!(exp.weighted_avg_ter_pct > min_ter);
}

#[test]
fn test_calculate_drag_attribution_with_negative_xirr() {
    use portfolio_core::performance::metrics::calculate_drag_attribution;
    use portfolio_core::types::Money;
    use rust_decimal::Decimal;
    use std::str::FromStr;

    let item = performance_fixture_item("calculate_drag_attribution_with_negative_xirr");
    let res = calculate_drag_attribution(
        Some(Decimal::from_str(fixture_str(item, "nominal_xirr")).unwrap()),
        Some(Decimal::from_str(fixture_str(item, "post_tax_xirr")).unwrap()),
        Money::from_str(fixture_str(item, "debt_tax")).unwrap(),
        Money::from_str(fixture_str(item, "equity_tax")).unwrap(),
        Money::from_str(fixture_str(item, "cess_and_other_tax")).unwrap(),
        Decimal::from_str(fixture_str(item, "cpi_inflation_rate")).unwrap(),
        None,
    )
    .unwrap();

    assert!(
        res.inflation_drag > Decimal::ZERO,
        "inflation_drag should be positive even when nominal_xirr <= 0"
    );
}

#[test]
fn test_classification_and_parser_and_insights_coverage() {
    use portfolio_core::classification::is_domestic_equity_scheme;
    use portfolio_core::insights::{InsightInput, generate_smart_insights};
    use portfolio_core::parser::normalize_cas_tx_type;

    let item = defensive_fixture_item("classification_and_parser_and_insights_coverage");

    // Test AssetCategory methods
    let categories = item
        .get("asset_categories")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing asset_categories fixture"));
    for category in categories {
        let cat = fixture_asset_category(
            category
                .as_str()
                .unwrap_or_else(|| panic!("valid asset category")),
        );
        assert_ne!(cat.display_name(), "");
        assert_ne!(cat.color(), "");
    }

    // Test is_domestic_equity_scheme keywords
    let equity_checks = item
        .get("equity_checks")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing equity_checks fixture"));
    for check in equity_checks {
        assert_eq!(
            is_domestic_equity_scheme(fixture_str(check, "name")),
            fixture_bool(check, "expected")
        );
    }

    // Test normalize_cas_tx_type cases
    let cas_checks = item
        .get("cas_tx_checks")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing cas_tx_checks fixture"));
    for check in cas_checks {
        assert_eq!(
            normalize_cas_tx_type(fixture_str(check, "raw")),
            fixture_str(check, "expected")
        );
    }

    // Test smart insights proliferation
    let insight_input = item
        .get("insight_input")
        .unwrap_or_else(|| panic!("missing insight_input fixture"));
    let insights = generate_smart_insights(&InsightInput {
        total_value: Money::from_str(fixture_str(insight_input, "total_value")).unwrap(),
        regular_plan_value: Money::from_str(fixture_str(insight_input, "regular_plan_value"))
            .unwrap(),
        potential_annual_ter_savings: Money::from_str(fixture_str(
            insight_input,
            "potential_annual_ter_savings",
        ))
        .unwrap(),
        max_single_stock_pct: fixture_str(insight_input, "max_single_stock_pct")
            .parse::<f64>()
            .unwrap(),
        max_single_stock_name: Some(
            fixture_str(insight_input, "max_single_stock_name").to_string(),
        ),
        active_scheme_count: usize::try_from(
            insight_input
                .get("active_scheme_count")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or_else(|| panic!("missing active_scheme_count")),
        )
        .unwrap(),
    });
    let expected_insights = item
        .get("expected_insights")
        .unwrap_or_else(|| panic!("missing expected_insights fixture"));
    let expected_codes = expected_insights
        .get("codes")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing expected insight codes"));
    for code in expected_codes {
        let expected_code = code
            .as_str()
            .unwrap_or_else(|| panic!("valid expected insight code"));
        assert!(insights.iter().any(|i| i.code == expected_code));
    }
}

#[test]
fn test_tax_rules_exit_load_and_simulation_defensive_coverage() {
    use portfolio_core::tax::{
        get_exit_load, parse_exit_load_from_metadata, simulate_sell_transactions_with_metadata,
    };
    use portfolio_core::types::Money;
    use rust_decimal::Decimal;
    use std::str::FromStr;

    let item = defensive_fixture_item("tax_rules_exit_load_and_simulation_defensive_coverage");

    // Exit load metadata string parsing
    let metadata_checks = item
        .get("metadata_parse_checks")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing metadata_parse_checks fixture"));
    for check in metadata_checks {
        let expected = check
            .get("expected_rate")
            .and_then(serde_json::Value::as_str)
            .map(|value| Decimal::from_str(value).unwrap());
        assert_eq!(
            parse_exit_load_from_metadata(
                fixture_str(check, "metadata"),
                check
                    .get("holding_days")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or_else(|| panic!("missing holding_days"))
            ),
            expected
        );
    }

    // Test is_elss_scheme and is_lot_locked
    use portfolio_core::tax::{is_elss_scheme, is_lot_locked};
    let elss_checks = item
        .get("elss_scheme_checks")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing elss_scheme_checks fixture"));
    for check in elss_checks {
        assert_eq!(
            is_elss_scheme(
                fixture_asset_type(fixture_str(check, "asset_kind")),
                fixture_str(check, "name")
            ),
            fixture_bool(check, "expected")
        );
    }
    let lock_checks = item
        .get("lot_lock_checks")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing lot_lock_checks fixture"));
    for check in lock_checks {
        assert_eq!(
            is_lot_locked(
                fixture_date(check, "purchase_date"),
                fixture_date(check, "as_of_date")
            ),
            fixture_bool(check, "expected_locked")
        );
    }

    // Test AssetAllocationBreakdown normalize with non-zero
    use portfolio_core::xray::AssetAllocationBreakdown;
    let allocation = item
        .get("allocation")
        .unwrap_or_else(|| panic!("missing allocation fixture"));
    let components = allocation
        .get("components")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing allocation components"));
    let component = |index: usize| {
        Decimal::from_str(
            components[index]
                .as_str()
                .unwrap_or_else(|| panic!("valid allocation component")),
        )
        .unwrap()
    };
    let alloc = AssetAllocationBreakdown {
        equity: component(0),
        debt: component(1),
        cash: component(2),
        alternatives: component(3),
    };
    let norm = alloc.normalize();
    let expected_total = allocation
        .get("expected_total_numerator")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| panic!("missing expected_total_numerator"));
    let expected_denominator = allocation
        .get("expected_denominator")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| panic!("missing expected_denominator"));
    assert_eq!(
        norm.total(),
        Decimal::from(expected_total) * Decimal::from(expected_denominator)
            / Decimal::from(expected_denominator)
    );

    let exit_checks = item
        .get("exit_load_checks")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing exit_load_checks fixture"));
    for check in exit_checks {
        let value = Money::from_str(fixture_str(check, "value")).unwrap();
        let load = get_exit_load(
            fixture_str(check, "fund_name"),
            fixture_asset_type(fixture_str(check, "asset_kind")),
            fixture_date(check, "buy_date"),
            fixture_date(check, "sell_date"),
            value,
            None,
        );
        match fixture_str(check, "expected_relation") {
            "positive" => {
                assert!(load.to_decimal() > Decimal::ZERO);
            }
            "zero" => assert_eq!(load, Money::ZERO),
            other => panic!("unsupported expected relation {other}"),
        }
    }

    // simulate_sell_transactions_with_metadata error branches
    let sell_errors = item
        .get("sell_error_checks")
        .unwrap_or_else(|| panic!("missing sell_error_checks fixture"));
    let tx = parse_fixture_transaction(
        sell_errors
            .get("transaction")
            .unwrap_or_else(|| panic!("missing sell error transaction")),
    );
    for check in sell_errors
        .get("checks")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("missing sell_error_checks.checks"))
    {
        let result = simulate_sell_transactions_with_metadata(
            fixture_str(sell_errors, "asset_name"),
            fixture_asset_type(fixture_str(sell_errors, "asset_kind")),
            std::slice::from_ref(&tx),
            units(fixture_str(check, "units")),
            fixture_date(sell_errors, "sell_date"),
            nav(fixture_str(sell_errors, "current_nav")),
            Decimal::from_str(fixture_str(sell_errors, "tax_slab")).unwrap(),
            None,
            None,
        );
        assert_eq!(result.is_err(), fixture_bool(check, "expected_error"));
    }
}
