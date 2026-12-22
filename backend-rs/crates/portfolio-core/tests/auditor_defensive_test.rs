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
    let buy_date = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
    let sell_date = NaiveDate::from_ymd_opt(2024, 12, 31).unwrap();

    let classification = TaxClassification::classify(
        true,
        buy_date,
        sell_date,
        Decimal::from_str("0.30").unwrap(),
    );
    assert_eq!(
        classification.holding_type,
        HoldingType::ShortTerm,
        "Selling before completing 12 months in a leap year is Short-Term Capital Gain (<= 12 months)!"
    );
    assert_eq!(classification.tax_type, TaxType::Stcg);

    // Sold on 2025-01-02: more than 12 months -> Long-Term
    let sell_date_lt = NaiveDate::from_ymd_opt(2025, 1, 2).unwrap();
    let classification_lt = TaxClassification::classify(
        true,
        buy_date,
        sell_date_lt,
        Decimal::from_str("0.30").unwrap(),
    );
    assert_eq!(classification_lt.holding_type, HoldingType::LongTerm);
    assert_eq!(classification_lt.tax_type, TaxType::Ltcg);
}

#[test]
fn test_gold_silver_and_international_funds_are_not_equity() {
    assert!(!is_equity(
        AssetType::MutualFund,
        "Nippon India ETF Gold BeES"
    ));
    assert!(!is_equity(AssetType::MutualFund, "HDFC Gold Fund"));
    assert!(!is_equity(
        AssetType::MutualFund,
        "ICICI Prudential Silver ETF"
    ));
    assert!(!is_equity(
        AssetType::MutualFund,
        "Motilal Oswal Nasdaq 100 FoF"
    ));
    assert!(!is_equity(
        AssetType::MutualFund,
        "Franklin Asian Equity Fund of Fund"
    ));
    assert!(!is_equity(AssetType::MutualFund, "DSP World Gold Fund"));

    // Domestic equity funds remain equity
    assert!(is_equity(
        AssetType::MutualFund,
        "Parag Parikh Flexi Cap Fund"
    ));
    assert!(is_equity(AssetType::MutualFund, "SBI Small Cap Fund"));
}

#[test]
fn test_grandfathering_not_applied_to_short_term_redemptions() {
    // Bought 2018-01-05 (before Jan 31, 2018), but sold 2018-05-10 (holding period ~4 months, STCG)
    let buy_date = NaiveDate::from_ymd_opt(2018, 1, 5).unwrap();
    let sell_date = NaiveDate::from_ymd_opt(2018, 5, 10).unwrap();
    let units = Units::from_str("100.0000").unwrap();
    let buy_nav = Nav::from_str("50.0000").unwrap();
    let sell_nav = Nav::from_str("80.0000").unwrap();
    let fmv = Some(Nav::from_str("70.0000").unwrap());

    let (deemed_cost, is_gf, _, _, _) = compute_deemed_cost(
        buy_date, sell_date, units, buy_nav, sell_nav, fmv, true, false,
    );

    assert!(
        !is_gf,
        "Short-term capital asset can never be grandfathered under Section 55(2)(ac)!"
    );
    assert_eq!(
        deemed_cost,
        buy_nav * units,
        "Deemed cost for short-term gain must be actual cost of acquisition!"
    );
}

#[test]
fn test_section_50aa_debt_loss_set_off_with_stcg() {
    // Taxpayer has:
    // - Section 50AA Debt STCL of -₹20,000 (realized_slab = -20000)
    // - Equity STCG of +₹50,000 (realized_stcg = +50000)
    // - Equity LTCG of +₹30,000 (realized_ltcg = +30000)
    let stcg = Money::from_str("50000.00").unwrap();
    let ltcg = Money::from_str("30000.00").unwrap();
    let slab_loss = Money::from_str("-20000.00").unwrap();

    let (taxable_stcg, taxable_ltcg, taxable_slab) =
        apply_capital_loss_set_off_with_slab(stcg, ltcg, slab_loss);

    assert_eq!(
        taxable_slab,
        Money::ZERO,
        "Slab loss should be fully absorbed"
    );
    assert_eq!(
        taxable_stcg,
        Money::from_str("30000.00").unwrap(),
        "Section 50AA STCL of 20,000 should set off Equity STCG down to 30,000!"
    );
    assert_eq!(
        taxable_ltcg,
        Money::from_str("30000.00").unwrap(),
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

    assert_eq!(normalize_cas_tx_type("SIP Reversal"), "REVERSAL");
    assert_eq!(
        normalize_cas_tx_type("Dividend Reinvestment"),
        "DIVIDEND_REINVEST"
    );
    assert_eq!(
        normalize_cas_tx_type("Purchase Reinvest"),
        "DIVIDEND_REINVEST"
    );
    assert_eq!(normalize_cas_tx_type("SWP"), "SWP");
    assert_eq!(normalize_cas_tx_type("STP In"), "STP_IN");
    assert_eq!(normalize_cas_tx_type("STP Out"), "STP_OUT");
    assert_eq!(normalize_cas_tx_type("Bonus Allotment"), "BONUS");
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
    use portfolio_core::classification::{AssetCategory, is_domestic_equity_scheme};
    use portfolio_core::insights::{InsightInput, generate_smart_insights};
    use portfolio_core::parser::normalize_cas_tx_type;

    // Test AssetCategory methods
    for cat in [
        AssetCategory::Equity,
        AssetCategory::Debt,
        AssetCategory::Hybrid,
        AssetCategory::Gold,
        AssetCategory::Cash,
        AssetCategory::Arbitrage,
        AssetCategory::Other,
    ] {
        assert_ne!(cat.display_name(), "");
        assert_ne!(cat.color(), "");
    }

    // Test is_domestic_equity_scheme keywords
    assert!(!is_domestic_equity_scheme(
        "Aditya Birla Sun Life Liquid Fund"
    ));
    assert!(!is_domestic_equity_scheme("HDFC Short Term Debt Fund"));
    assert!(!is_domestic_equity_scheme(
        "ICICI Prudential Multi Asset Fund"
    ));
    assert!(!is_domestic_equity_scheme("Nippon India Gold ETF"));
    assert!(!is_domestic_equity_scheme(
        "SBI International Global Opportunities Fund"
    ));
    assert!(!is_domestic_equity_scheme(
        "Franklin Templeton Treasury Bill Fund"
    ));
    assert!(is_domestic_equity_scheme("UTI Nifty 50 Index Fund"));

    // Test normalize_cas_tx_type cases
    assert_eq!(normalize_cas_tx_type("REVERSAL OF PURCHASE"), "REVERSAL");
    assert_eq!(normalize_cas_tx_type("STAMP DUTY CHARGED"), "STAMP_DUTY");
    assert_eq!(normalize_cas_tx_type("SYSTEMATIC WITHDRAWAL PLAN"), "SWP");
    assert_eq!(normalize_cas_tx_type("STP IN FROM SCHEME"), "STP_IN");
    assert_eq!(normalize_cas_tx_type("STP OUT TO SCHEME"), "STP_OUT");
    assert_eq!(normalize_cas_tx_type("SWITCH IN FROM OTHER"), "SWITCH_IN");
    assert_eq!(normalize_cas_tx_type("SWITCH OUT TO OTHER"), "SWITCH_OUT");
    assert_eq!(
        normalize_cas_tx_type("DIVIDEND REINVESTMENT"),
        "DIVIDEND_REINVEST"
    );
    assert_eq!(normalize_cas_tx_type("IDCW PAYOUT"), "DIVIDEND_PAYOUT");
    assert_eq!(normalize_cas_tx_type("BONUS ISSUE ALLOTMENT"), "BONUS");
    assert_eq!(normalize_cas_tx_type("SIP REGISTRATION INSTALLMENT"), "SIP");
    assert_eq!(normalize_cas_tx_type("REDEMPTION PROCEEDS"), "REDEMPTION");
    assert_eq!(normalize_cas_tx_type("PURCHASE OF UNITS"), "PURCHASE");
    assert_eq!(normalize_cas_tx_type("BUY TRANSACTION"), "PURCHASE");
    assert_eq!(normalize_cas_tx_type("NFO ALLOTMENT"), "PURCHASE");
    assert_eq!(normalize_cas_tx_type("ALLOTMENT UNITS"), "PURCHASE");
    assert_eq!(normalize_cas_tx_type("UNRECOGNIZED TRANSACTION"), "OTHER");

    // Test smart insights proliferation
    let insights = generate_smart_insights(&InsightInput {
        total_value: Money::from_str("1000000.00").unwrap(),
        regular_plan_value: Money::ZERO,
        potential_annual_ter_savings: Money::ZERO,
        max_single_stock_pct: 15.0,
        max_single_stock_name: Some("RELIANCE".to_string()),
        active_scheme_count: 18,
    });
    assert!(insights.iter().any(|i| i.code == "SCHEME_PROLIFERATION"));
    assert!(
        insights
            .iter()
            .any(|i| i.code == "SINGLE_STOCK_CONCENTRATION")
    );
}

#[test]
fn test_tax_rules_exit_load_and_simulation_defensive_coverage() {
    use portfolio_core::holdings::{Transaction, TransactionType};
    use portfolio_core::tax::{
        get_exit_load, parse_exit_load_from_metadata, simulate_sell_transactions_with_metadata,
    };
    use portfolio_core::types::{AssetType, Money, Nav, Units};
    use rust_decimal::Decimal;
    use std::str::FromStr;

    // Exit load metadata string parsing
    assert_eq!(
        parse_exit_load_from_metadata("Nil beyond 365 days", 400),
        Some(Decimal::ZERO)
    );
    assert_eq!(
        parse_exit_load_from_metadata("No exit load after 90 days", 100),
        Some(Decimal::ZERO)
    );
    assert_eq!(
        parse_exit_load_from_metadata("No exit load after 90 days", 30),
        None
    );
    assert_eq!(
        parse_exit_load_from_metadata("1% if redeemed within 365 days", 180),
        Some(Decimal::from_str("0.01").unwrap())
    );
    assert_eq!(
        parse_exit_load_from_metadata("1% if redeemed within 365 days", 400),
        Some(Decimal::ZERO)
    );
    assert_eq!(
        parse_exit_load_from_metadata("nil", 10),
        Some(Decimal::ZERO)
    );
    assert_eq!(parse_exit_load_from_metadata("", 10), None);

    // Test is_elss_scheme and is_lot_locked
    use portfolio_core::tax::{is_elss_scheme, is_lot_locked};
    assert!(is_elss_scheme(
        AssetType::MutualFund,
        "Mirae Asset ELSS Tax Saver Fund"
    ));
    assert!(!is_elss_scheme(
        AssetType::Stock,
        "Mirae Asset ELSS Tax Saver Fund"
    ));
    assert!(is_lot_locked(
        NaiveDate::from_ymd_opt(2023, 1, 1).unwrap(),
        NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()
    ));
    assert!(!is_lot_locked(
        NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
        NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()
    ));

    // Test AssetAllocationBreakdown normalize with non-zero
    use portfolio_core::xray::AssetAllocationBreakdown;
    let alloc = AssetAllocationBreakdown {
        equity: Decimal::from(60),
        debt: Decimal::from(30),
        cash: Decimal::from(10),
        alternatives: Decimal::ZERO,
    };
    let norm = alloc.normalize();
    assert_eq!(norm.total(), Decimal::from(100));

    let d0 = NaiveDate::from_ymd_opt(2023, 1, 1).unwrap();
    let liquid_val = Money::from_str("100000.00").unwrap();

    // Liquid graduated schedule
    assert!(
        get_exit_load(
            "Nippon India Liquid Fund",
            AssetType::MutualFund,
            d0,
            d0 + chrono::Duration::days(1),
            liquid_val,
            None
        )
        .to_decimal()
            > Decimal::ZERO
    );
    assert!(
        get_exit_load(
            "Nippon India Liquid Fund",
            AssetType::MutualFund,
            d0,
            d0 + chrono::Duration::days(2),
            liquid_val,
            None
        )
        .to_decimal()
            > Decimal::ZERO
    );
    assert!(
        get_exit_load(
            "Nippon India Liquid Fund",
            AssetType::MutualFund,
            d0,
            d0 + chrono::Duration::days(3),
            liquid_val,
            None
        )
        .to_decimal()
            > Decimal::ZERO
    );
    assert!(
        get_exit_load(
            "Nippon India Liquid Fund",
            AssetType::MutualFund,
            d0,
            d0 + chrono::Duration::days(4),
            liquid_val,
            None
        )
        .to_decimal()
            > Decimal::ZERO
    );
    assert!(
        get_exit_load(
            "Nippon India Liquid Fund",
            AssetType::MutualFund,
            d0,
            d0 + chrono::Duration::days(5),
            liquid_val,
            None
        )
        .to_decimal()
            > Decimal::ZERO
    );
    assert!(
        get_exit_load(
            "Nippon India Liquid Fund",
            AssetType::MutualFund,
            d0,
            d0 + chrono::Duration::days(6),
            liquid_val,
            None
        )
        .to_decimal()
            > Decimal::ZERO
    );
    assert_eq!(
        get_exit_load(
            "Nippon India Liquid Fund",
            AssetType::MutualFund,
            d0,
            d0 + chrono::Duration::days(8),
            liquid_val,
            None
        ),
        Money::ZERO
    );

    // Arbitrage fund exit load
    assert!(
        get_exit_load(
            "Kotak Equity Arbitrage Fund",
            AssetType::MutualFund,
            d0,
            d0 + chrono::Duration::days(15),
            liquid_val,
            None
        )
        .to_decimal()
            > Decimal::ZERO
    );
    assert_eq!(
        get_exit_load(
            "Kotak Equity Arbitrage Fund",
            AssetType::MutualFund,
            d0,
            d0 + chrono::Duration::days(35),
            liquid_val,
            None
        ),
        Money::ZERO
    );

    // Debt fund default exit load (<90 days vs >=90 days)
    assert!(
        get_exit_load(
            "HDFC Corporate Bond Fund",
            AssetType::MutualFund,
            d0,
            d0 + chrono::Duration::days(45),
            liquid_val,
            None
        )
        .to_decimal()
            > Decimal::ZERO
    );
    assert_eq!(
        get_exit_load(
            "HDFC Corporate Bond Fund",
            AssetType::MutualFund,
            d0,
            d0 + chrono::Duration::days(120),
            liquid_val,
            None
        ),
        Money::ZERO
    );

    // simulate_sell_transactions_with_metadata error branches
    let tx = Transaction::new(
        "tx-1",
        NaiveDate::from_ymd_opt(2023, 1, 1).unwrap(),
        TransactionType::Purchase,
        Money::from_str("10000.00").unwrap(),
        Units::from_str("100.0000").unwrap(),
        Nav::from_str("100.0000").unwrap(),
        Units::from_str("100.0000").unwrap(),
    );

    // 1. Zero units error
    let res_zero = simulate_sell_transactions_with_metadata(
        "HDFC Top 100",
        AssetType::MutualFund,
        std::slice::from_ref(&tx),
        Units::ZERO,
        NaiveDate::from_ymd_opt(2023, 6, 1).unwrap(),
        Nav::from_str("110.0000").unwrap(),
        Decimal::from_str("0.30").unwrap(),
        None,
        None,
    );
    assert!(res_zero.is_err());

    // 2. Insufficient units error
    let res_insuff = simulate_sell_transactions_with_metadata(
        "HDFC Top 100",
        AssetType::MutualFund,
        &[tx],
        Units::from_str("200.0000").unwrap(),
        NaiveDate::from_ymd_opt(2023, 6, 1).unwrap(),
        Nav::from_str("110.0000").unwrap(),
        Decimal::from_str("0.30").unwrap(),
        None,
        None,
    );
    assert!(res_insuff.is_err());
}
