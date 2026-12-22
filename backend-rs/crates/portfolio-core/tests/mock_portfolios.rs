#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Canonical 10 Mock Portfolios Test Specification.
//!
//! Inputs and expected values are loaded from the shared canonical fixture
//! `backend-rs/formal/scenarios/mock_portfolios.json`, which is also the source
//! for the Lean and Kani cross-domain scenario certificates.

use std::str::FromStr;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::Value;

use portfolio_core::error::PortfolioError;
use portfolio_core::holdings::{
    FamilyRegistry, Folio, ManagedProfile, Portfolio, Transaction, TransactionType,
    consolidate_by_scheme, get_latest_units,
};
use portfolio_core::performance::{PerformanceOptions, get_metrics};
use portfolio_core::tax::{
    BuyLot, TaxType, calculate_gain, calculate_portfolio_tax, is_elss, is_equity, simulate_sell,
};
use portfolio_core::types::{AssetType, FolioNumber, Isin, Money, Nav, Pan, Units};

const MOCK_SCENARIO_JSON: &str = include_str!("../../../formal/scenarios/mock_portfolios.json");

fn mock_scenarios() -> &'static Value {
    use std::sync::OnceLock;
    static SCENARIOS: OnceLock<Value> = OnceLock::new();
    SCENARIOS.get_or_init(|| {
        serde_json::from_str(MOCK_SCENARIO_JSON)
            .unwrap_or_else(|_| panic!("valid mock portfolios fixture JSON"))
    })
}

fn mock_item(id: &str) -> &'static Value {
    mock_scenarios()
        .get("mock_cases")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(id))
        })
        .unwrap_or_else(|| panic!("missing mock fixture {id}"))
}

fn fixture_str<'a>(item: &'a Value, key: &str) -> &'a str {
    item.get(key)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("missing fixture string field {key}"))
}

fn fixture_bool(item: &Value, key: &str) -> bool {
    item.get(key)
        .and_then(Value::as_bool)
        .unwrap_or_else(|| panic!("missing fixture bool field {key}"))
}

fn fixture_number(item: &Value, key: &str) -> String {
    match item.get(key) {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Number(value)) => value.to_string(),
        _ => panic!("missing fixture number field {key}"),
    }
}

fn fixture_date(item: &Value, key: &str) -> NaiveDate {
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

fn parse_fixture_transaction(tx: &Value) -> Transaction {
    Transaction::new(
        fixture_str(tx, "id"),
        NaiveDate::from_str(fixture_str(tx, "date"))
            .unwrap_or_else(|_| panic!("valid fixture transaction date")),
        fixture_transaction_type(fixture_str(tx, "tx_type")),
        Money::from_str(fixture_str(tx, "amount"))
            .unwrap_or_else(|_| panic!("valid fixture transaction amount")),
        Units::from_str(fixture_str(tx, "units"))
            .unwrap_or_else(|_| panic!("valid fixture transaction units")),
        Nav::from_str(fixture_str(tx, "nav"))
            .unwrap_or_else(|_| panic!("valid fixture transaction nav")),
        Units::from_str(fixture_str(tx, "balance"))
            .unwrap_or_else(|_| panic!("valid fixture transaction balance")),
    )
}

fn fixture_transactions(item: &Value) -> Vec<Transaction> {
    item.get("transactions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("missing fixture transactions"))
        .iter()
        .map(parse_fixture_transaction)
        .collect()
}

fn fixture_folio(folio: &Value) -> Folio {
    let txs = fixture_transactions(folio);
    Folio::new(
        fixture_str(folio, "id"),
        FolioNumber::new(fixture_str(folio, "folio_number")).unwrap(),
        fixture_str(folio, "asset_name"),
        AssetType::MutualFund,
    )
    .with_pan(Pan::new(fixture_str(folio, "pan")).unwrap())
    .with_transactions(txs)
}

// ============================================================================
// Ergonomic Test Fixture Helpers
// ============================================================================

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).expect("valid decimal literal")
}

fn money(s: &str) -> Money {
    Money::from_str(s).expect("valid money literal")
}

fn units(s: &str) -> Units {
    Units::from_str(s).expect("valid units literal")
}

fn nav(s: &str) -> Nav {
    Nav::from_str(s).expect("valid nav literal")
}

// ============================================================================
// PORTFOLIO 1: Aurora Growth Family (Multi-Folio Scheme Consolidation)
// ============================================================================
#[test]
fn test_portfolio_1_scheme_consolidation() {
    let item = mock_item("portfolio_1_scheme_consolidation");
    let raw_folios = item
        .get("folios")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("missing fixture folios"));
    let folio1_raw = &raw_folios[0];
    let folio2_raw = &raw_folios[1];
    let folio1_txs = fixture_transactions(folio1_raw);
    let folio2_txs = fixture_transactions(folio2_raw);

    let isin = Isin::new(fixture_str(item, "asset_isin")).expect("Valid ISIN");
    let folio1 = fixture_folio(folio1_raw).with_isin(isin.clone());
    let folio2 = fixture_folio(folio2_raw).with_isin(isin.clone());

    // 1. Verify individual latest units
    let units1 = get_latest_units(&folio1_txs);
    let units2 = get_latest_units(&folio2_txs);
    assert_eq!(
        units1,
        units(fixture_str(folio1_raw, "expected_units")),
        "Folio 1 must have 900 active units"
    );
    assert_eq!(
        units2,
        units(fixture_str(folio2_raw, "expected_units")),
        "Folio 2 must have 250 active units"
    );
    assert_eq!(
        units1 + units2,
        units(fixture_str(item, "expected_consolidated_units")),
        "Aggregated units must be 1150"
    );

    // 2. Verify individual metrics @ NAV 150
    let current_price = nav(fixture_str(item, "current_nav"));
    let metrics1 = get_metrics(
        &folio1_txs,
        current_price,
        Some(PerformanceOptions::new().with_units_override(units1)),
    );
    let metrics2 = get_metrics(
        &folio2_txs,
        current_price,
        Some(PerformanceOptions::new().with_units_override(units2)),
    );

    assert_eq!(
        metrics1.current_value,
        money(fixture_str(folio1_raw, "expected_current")),
        "Folio 1 valuation @ 150 = 135,000 (900 * 150)"
    );
    assert_eq!(
        metrics1.invested_amount,
        money(fixture_str(folio1_raw, "expected_invested")),
        "Folio 1 invested amount = 100,000"
    );

    assert_eq!(
        metrics2.current_value,
        money(fixture_str(folio2_raw, "expected_current")),
        "Folio 2 valuation @ 150 = 37,500 (250 * 150)"
    );
    assert_eq!(
        metrics2.invested_amount,
        money(fixture_str(folio2_raw, "expected_invested")),
        "Folio 2 invested amount = 30,000"
    );

    // 3. Verify consolidated scheme aggregation without duplicate valuation
    let consolidated = consolidate_by_scheme(&[folio1, folio2], current_price);
    assert_eq!(
        consolidated.len(),
        1,
        "Must consolidate into 1 scheme group"
    );
    let scheme = &consolidated[0];
    assert_eq!(scheme.isin.as_ref(), Some(&isin));
    assert_eq!(
        scheme.total_units,
        units(fixture_str(item, "expected_consolidated_units")),
        "Consolidated units must equal 1150"
    );
    assert_eq!(
        scheme.total_current_value,
        money(fixture_str(item, "expected_consolidated_current")),
        "Consolidated valuation must be 172,500 (1150 * 150)"
    );
    assert_eq!(
        scheme.total_invested_amount,
        money(fixture_str(item, "expected_consolidated_invested")),
        "Consolidated invested amount must be 130,000 (100,000 + 30,000)"
    );

    // 4. Verify Real Post-Tax XIRR & Drag Attribution across Portfolio 1
    use portfolio_core::performance::metrics::{
        calculate_drag_attribution, calculate_post_tax_real_xirr,
    };
    let tax = item
        .get("tax_metrics")
        .unwrap_or_else(|| panic!("missing tax_metrics fixture"));
    let cpi_inflation = dec(fixture_str(item, "cpi_inflation"));
    let options1_tax = PerformanceOptions::new()
        .with_units_override(units1)
        .with_tax_slab(dec(fixture_str(tax, "tax_slab")))
        .with_asset_type(fixture_asset_type(fixture_str(tax, "asset_kind")))
        .with_asset_name(fixture_str(tax, "asset_name"))
        .with_as_of_date(fixture_date(tax, "as_of_date"));
    let metrics1_tax = get_metrics(&folio1_txs, current_price, Some(options1_tax));
    assert!(metrics1_tax.xirr.is_some());
    assert!(metrics1_tax.post_tax_xirr.is_some());

    let real_xirr = calculate_post_tax_real_xirr(metrics1_tax.post_tax_xirr, cpi_inflation)
        .expect("calculation should succeed")
        .expect("real xirr should be some");
    assert!(real_xirr < metrics1_tax.post_tax_xirr.unwrap());

    let drag = calculate_drag_attribution(
        metrics1_tax.xirr,
        metrics1_tax.post_tax_xirr,
        Money::ZERO, // pure equity
        metrics1_tax.estimated_tax.unwrap_or(Money::ZERO),
        Money::ZERO,
        cpi_inflation,
        Some(dec(fixture_str(item, "risk_free_nominal_rate"))),
    )
    .expect("drag attribution should succeed");

    assert_eq!(drag.real_post_tax_xirr, Some(real_xirr));
    let total_drags =
        drag.debt_drag + drag.equity_drag + drag.cess_and_other_drag + drag.inflation_drag;
    let identity_delta = (metrics1_tax.xirr.unwrap() - total_drags - real_xirr).abs();
    assert!(
        identity_delta <= dec(fixture_str(item, "drag_identity_tolerance")),
        "Drags identity must hold within 10^-6"
    );
}

// ============================================================================
// PORTFOLIO 2: Zephyr Exited Fund (Fully Redeemed / Zero Holdings)
// ============================================================================
#[test]
fn test_portfolio_2_fully_redeemed_zero_holdings() {
    let item = mock_item("portfolio_2_fully_redeemed_zero_holdings");
    let transactions = fixture_transactions(item);

    // 1. Verify latest units is zero
    let latest_units = get_latest_units(&transactions);
    assert_eq!(
        latest_units,
        units(fixture_str(item, "expected_latest_units")),
        "Fully redeemed position must have 0 units"
    );

    // 2. Metrics for closed fund: currentValue and investedAmount must be cleanly zero
    let metrics = get_metrics(
        &transactions,
        nav(fixture_str(item, "current_nav")),
        Some(PerformanceOptions::new().with_units_override(latest_units)),
    );
    assert_eq!(
        metrics.current_value,
        money(fixture_str(item, "expected_current")),
        "Closed position currentValue must be 0"
    );
    assert_eq!(
        metrics.invested_amount,
        money(fixture_str(item, "expected_invested")),
        "Closed position investedAmount must be 0"
    );

    // 3. Tax calculation: Realized gain must be recognized even when active balance is zero
    let tax = calculate_portfolio_tax(
        fixture_str(item, "asset_name"),
        fixture_asset_type(fixture_str(item, "asset_kind")),
        &transactions,
        nav(fixture_str(item, "current_nav")),
        dec(fixture_str(item, "tax_slab")),
        None,
    );
    assert_eq!(
        tax.realized.total,
        money(fixture_str(item, "expected_realized_total")),
        "Realized gain must be 50,000 (150,000 - 100,000)"
    );
    assert_eq!(
        tax.unrealized.total,
        money(fixture_str(item, "expected_unrealized_total")),
        "Unrealized gain must be 0 when zero units remain"
    );
}

// ============================================================================
// PORTFOLIO 3: Titan Bluechip Retained (Partial Redemption Retained)
// ============================================================================
#[test]
fn test_portfolio_3_partial_redemption_retained() {
    let item = mock_item("portfolio_3_partial_redemption_retained");
    let transactions = fixture_transactions(item);

    // 1. Verify residual units
    let remaining_units = get_latest_units(&transactions);
    assert_eq!(
        remaining_units,
        units(fixture_str(item, "expected_latest_units")),
        "Must retain 1000 units after 50% partial redemption"
    );

    // 2. Performance metrics @ current price 180
    let current_price = nav(fixture_str(item, "current_nav"));
    let metrics = get_metrics(
        &transactions,
        current_price,
        Some(PerformanceOptions::new().with_units_override(remaining_units)),
    );

    assert_eq!(
        metrics.current_value,
        money(fixture_str(item, "expected_current")),
        "Current value must be 180,000 (1000 * 180)"
    );
    assert_eq!(
        metrics.invested_amount,
        money(fixture_str(item, "expected_invested")),
        "Invested amount for remaining 1000 units @ cost 100 must be 100,000"
    );
    assert_eq!(
        metrics.total_gain,
        money(fixture_str(item, "expected_total_gain")),
        "Total gain must be 80,000 (180,000 - 100,000)"
    );
    assert_eq!(
        metrics.absolute_return,
        dec(&fixture_number(item, "expected_ratio_num"))
            / dec(&fixture_number(item, "expected_ratio_den")),
        "Absolute return must be 0.80 (80%)"
    );
}

// ============================================================================
// PORTFOLIO 4: Olympus Hybrid (Direct Equity and Mutual Fund Intersection)
// ============================================================================
#[test]
fn test_portfolio_4_direct_equity_and_mf_intersection() {
    let item = mock_item("portfolio_4_direct_equity_and_mf_intersection");
    let direct_stock_tx = fixture_transactions(item);

    let current_units = get_latest_units(&direct_stock_tx);
    let current_price = nav(fixture_str(item, "current_nav"));
    let metrics = get_metrics(
        &direct_stock_tx,
        current_price,
        Some(
            PerformanceOptions::new()
                .with_units_override(current_units)
                .with_asset_type(fixture_asset_type(fixture_str(item, "asset_kind")))
                .with_asset_name(fixture_str(item, "asset_name")),
        ),
    );

    assert_eq!(
        current_units,
        units(fixture_str(item, "expected_latest_units")),
        "Stock units must be 100"
    );
    assert_eq!(
        metrics.current_value,
        money(fixture_str(item, "expected_current")),
        "Stock current valuation must be 185,000 (100 * 1850)"
    );
    assert_eq!(
        metrics.invested_amount,
        money(fixture_str(item, "expected_invested")),
        "Stock invested cost must be 150,000"
    );
    assert_eq!(
        metrics.total_gain,
        money(fixture_str(item, "expected_total_gain")),
        "Stock gain must be 35,000 (185,000 - 150,000)"
    );
    assert_eq!(
        metrics.absolute_return,
        dec(&fixture_number(item, "expected_ratio_num"))
            / dec(&fixture_number(item, "expected_ratio_den")),
        "Absolute return must be 35000 / 150000"
    );
    let flags = item
        .get("asset_flags")
        .unwrap_or_else(|| panic!("missing asset_flags fixture"));
    assert_eq!(
        AssetType::Stock.is_equity(),
        fixture_bool(flags, "expected_equity"),
        "Direct stock must be classified as equity"
    );
}

// ============================================================================
// PORTFOLIO 5: Sovereign Safety (Pure Debt & Liquid Funds - Zero Equity)
// ============================================================================
#[test]
fn test_portfolio_5_pure_debt_and_liquid_funds() {
    let item = mock_item("portfolio_5_pure_debt_and_liquid_funds");
    let liquid_tx = fixture_transactions(item);

    let current_units = get_latest_units(&liquid_tx);
    let metrics = get_metrics(
        &liquid_tx,
        nav(fixture_str(item, "current_nav")),
        Some(
            PerformanceOptions::new()
                .with_units_override(current_units)
                .with_asset_type(fixture_asset_type(fixture_str(item, "asset_kind")))
                .with_asset_name(fixture_str(item, "asset_name")),
        ),
    );

    assert_eq!(
        current_units,
        units(fixture_str(item, "expected_latest_units")),
        "Debt fund units must equal 500"
    );
    assert_eq!(
        metrics.current_value,
        money(fixture_str(item, "expected_current")),
        "Valuation must be 525,000 (500 * 1050)"
    );
    assert_eq!(
        metrics.total_gain,
        money(fixture_str(item, "expected_total_gain")),
        "Total gain must be 25,000"
    );
    assert_eq!(
        metrics.absolute_return,
        dec(&fixture_number(item, "expected_ratio_num"))
            / dec(&fixture_number(item, "expected_ratio_den")),
        "Absolute return must be 0.05 (5%)"
    );
    assert_eq!(
        is_equity(
            fixture_asset_type(fixture_str(item, "asset_kind")),
            fixture_str(item, "asset_name")
        ),
        fixture_bool(item, "expected_is_equity"),
        "Liquid fund must be classified as non-equity"
    );
}

// ============================================================================
// PORTFOLIO 6: Nova Multi-Asset (Alternative Assets: Gold & Real Estate)
// ============================================================================
#[test]
fn test_portfolio_6_alternative_assets_gold() {
    let item = mock_item("portfolio_6_alternative_assets_gold");
    let gold_tx = fixture_transactions(item);

    let current_units = get_latest_units(&gold_tx);
    let current_price = nav(fixture_str(item, "current_nav")); // Live Gold price per gram
    let metrics = get_metrics(
        &gold_tx,
        current_price,
        Some(
            PerformanceOptions::new()
                .with_units_override(current_units)
                .with_asset_type(fixture_asset_type(fixture_str(item, "asset_kind")))
                .with_asset_name(fixture_str(item, "asset_name")),
        ),
    );

    let asset_type = fixture_asset_type(fixture_str(item, "asset_kind"));
    let flags = item
        .get("asset_flags")
        .unwrap_or_else(|| panic!("missing asset_flags fixture"));
    assert_eq!(
        asset_type.is_alternative(),
        fixture_bool(flags, "expected_alternative"),
        "SGB must be classified as an alternative asset"
    );
    assert_eq!(
        asset_type.is_gold(),
        fixture_bool(flags, "expected_gold"),
        "SGB must be classified as gold"
    );
    assert_eq!(
        current_units,
        units(fixture_str(item, "expected_latest_units")),
        "SGB units must equal 50"
    );
    assert_eq!(
        metrics.current_value,
        money(fixture_str(item, "expected_current")),
        "SGB valuation must be 360,000 (50 * 7200)"
    );
    assert_eq!(
        metrics.total_gain,
        money(fixture_str(item, "expected_total_gain")),
        "SGB total gain must be 110,000"
    );
    assert_eq!(
        metrics.absolute_return,
        dec(&fixture_number(item, "expected_ratio_num"))
            / dec(&fixture_number(item, "expected_ratio_den")),
        "Absolute return must be 110000 / 250000 = 0.44 (44%)"
    );
}

// ============================================================================
// PORTFOLIO 7: Solaria Family Hub (Multi-Member Profile Cascading Deletion)
// ============================================================================
#[test]
fn test_portfolio_7_multi_member_cascading_deletion() {
    let item = mock_item("portfolio_7_multi_member_cascading_deletion");
    let mut registry = FamilyRegistry::new();

    let user_id = fixture_str(item, "user_id");
    let child_profile_id = fixture_str(item, "target_profile_id");
    let raw_profiles = item
        .get("profiles")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("missing fixture profiles"));

    for raw_profile in raw_profiles {
        let raw_portfolios = raw_profile
            .get("portfolios")
            .and_then(Value::as_array)
            .map_or_else(Vec::new, Clone::clone);
        let mut portfolios = Vec::new();
        for raw_portfolio in raw_portfolios {
            let folios = raw_portfolio
                .get("folios")
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |items| {
                    items
                        .iter()
                        .map(|folio| {
                            Folio::new(
                                fixture_str(folio, "id"),
                                FolioNumber::new(fixture_str(folio, "folio_number")).unwrap(),
                                fixture_str(folio, "asset_name"),
                                fixture_asset_type(fixture_str(folio, "asset_kind")),
                            )
                        })
                        .collect()
                });
            portfolios.push(
                Portfolio::new(
                    fixture_str(&raw_portfolio, "id"),
                    fixture_str(&raw_portfolio, "name"),
                )
                .with_folios(folios),
            );
        }
        let mut profile = ManagedProfile::new(
            fixture_str(raw_profile, "id"),
            fixture_str(raw_profile, "user_id"),
            fixture_str(raw_profile, "name"),
            Pan::new(fixture_str(raw_profile, "pan")).unwrap(),
            dec(fixture_str(raw_profile, "tax_slab")),
        );
        if !portfolios.is_empty() {
            profile = profile.with_portfolios(portfolios);
        }
        registry.add_profile(profile);
    }

    let expected_remaining = item
        .get("expected_remaining_for_user")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("missing expected_remaining_for_user fixture"));
    let primary_profile_id = expected_remaining[0]
        .as_str()
        .unwrap_or_else(|| panic!("valid expected primary profile id"));
    let other_profile_id = fixture_str(item, "expected_other_present");

    // Execute cascading deletion of the child profile
    let deletion_result = registry.delete_managed_profile(user_id, child_profile_id);

    assert!(
        deletion_result.is_ok(),
        "Managed profile deletion should succeed"
    );
    assert_eq!(deletion_result.unwrap().id, child_profile_id);

    // Child profile should no longer exist
    assert!(
        registry.get_profile(child_profile_id).is_none(),
        "Deleted child profile must no longer exist"
    );

    // Primary profile for the user should remain intact
    let remaining_user_profiles = registry.get_profiles_for_user(user_id);
    assert_eq!(
        remaining_user_profiles.len(),
        expected_remaining.len(),
        "Exactly 1 profile should remain for the user"
    );
    assert_eq!(remaining_user_profiles[0].id, primary_profile_id);

    // Other user's profile must be completely isolated and unaffected
    assert!(
        registry.get_profile(other_profile_id).is_some(),
        "Unrelated profile must not be deleted"
    );
}

// ============================================================================
// PORTFOLIO 8: Vintage Heritage Fund (Section 112A LTCG Grandfathering)
// ============================================================================
#[test]
fn test_portfolio_8_grandfathering_section_112a() {
    let item = mock_item("portfolio_8_grandfathering_section_112a");
    let buy_lot = BuyLot::new(
        fixture_date(item, "buy_date"),
        units(fixture_str(item, "units")),
        nav(fixture_str(item, "buy_nav")),
        money(fixture_str(item, "expected_gross")),
    );
    let grandfather_nav = nav(fixture_str(item, "fmv_nav")); // FMV as of 31-Jan-2018
    let sell_nav = nav(fixture_str(item, "sell_nav"));
    let sell_date = fixture_date(item, "sell_date"); // Post Budget 2024

    let realized_gain = calculate_gain(
        fixture_str(item, "asset_name"),
        fixture_asset_type(fixture_str(item, "asset_kind")),
        &buy_lot,
        units(fixture_str(item, "units")),
        sell_nav,
        sell_date,
        dec(fixture_str(item, "tax_slab")),
        Some(grandfather_nav),
    );

    // Section 55(2)(ac) formula:
    // Deemed Cost = max(Buy Price, min(Grandfather NAV, Sell Price))
    // Deemed Cost = max(40, min(70, 120)) = 70
    // Total deemed cost = 1000 * 70 = 70,000
    // Gross Consideration = 1000 * 120 = 120,000
    // Gain = 120,000 - 70,000 = 50,000
    assert_eq!(
        realized_gain.is_grandfathered,
        fixture_bool(item, "expected_is_grandfathered"),
        "Lot acquired before 31-Jan-2018 must be grandfathered"
    );
    assert_eq!(
        realized_gain.deemed_cost_of_acquisition,
        money(fixture_str(item, "expected_deemed_cost")),
        "Deemed cost of acquisition must be 70,000"
    );
    assert_eq!(
        realized_gain.gain,
        money(fixture_str(item, "expected_gain")),
        "Taxable capital gain must be 50,000 (120,000 - 70,000)"
    );
    assert_eq!(
        realized_gain.tax_type,
        TaxType::Ltcg,
        "Holding period > 1 year must be LTCG"
    );
}

// ============================================================================
// PORTFOLIO 9: Tax Optimizer ELSS (3-Year Lock-in Enforcement)
// ============================================================================
#[test]
fn test_portfolio_9_elss_3yr_lockin() {
    let item = mock_item("portfolio_9_elss_3yr_lockin");
    let now = fixture_date(item, "as_of_date");
    let transactions = fixture_transactions(item);

    let mock_folio = Folio::new(
        fixture_str(item, "folio_id"),
        FolioNumber::new(fixture_str(item, "folio_number")).unwrap(),
        fixture_str(item, "asset_name"),
        fixture_asset_type(fixture_str(item, "asset_kind")),
    )
    .with_transactions(transactions);

    assert!(
        is_elss(&mock_folio.asset_name),
        "Fund name must be detected as ELSS"
    );

    // 1. Selling 500 units (unlocked, purchased 4 years ago) must succeed
    let sell_500_result = simulate_sell(
        &mock_folio,
        units(fixture_str(item, "first_sell_units")),
        now,
        nav(fixture_str(item, "current_nav")),
        dec(fixture_str(item, "tax_slab")),
    );
    assert!(
        sell_500_result.is_ok(),
        "Selling 500 unlocked units (>3 years) must succeed"
    );
    let simulation = sell_500_result.unwrap();
    assert_eq!(
        simulation.estimated_value,
        money(fixture_str(item, "expected_first_estimated_value")),
        "Estimated redemption value must be 62,500 (500 * 125)"
    );

    // 2. Selling 700 units (exceeds 500 unlocked units; 400 are locked) must fail
    let sell_700_result = simulate_sell(
        &mock_folio,
        units(fixture_str(item, "second_sell_units")),
        now,
        nav(fixture_str(item, "current_nav")),
        dec(fixture_str(item, "tax_slab")),
    );
    assert!(
        matches!(
            sell_700_result,
            Err(PortfolioError::UnitsLocked { .. } | PortfolioError::InsufficientUnits { .. })
        ),
        "Selling 700 units must fail with UnitsLocked or InsufficientUnits"
    );
}

// ============================================================================
// PORTFOLIO 10: Lifecycle Manager (Folio Manual Close and Direct Deletion)
// ============================================================================
#[test]
fn test_portfolio_10_folio_lifecycle_manual_close() {
    let item = mock_item("portfolio_10_folio_lifecycle_manual_close");
    let active_transactions = fixture_transactions(item);

    // 1. Initial state: 600 active units
    let current_units = get_latest_units(&active_transactions);
    assert_eq!(
        current_units,
        units(fixture_str(item, "expected_initial_units")),
        "Initial active units must be 600"
    );

    // 2. Simulate MANUAL_CLOSE redemption transaction
    let close_raw = item
        .get("close_transaction")
        .unwrap_or_else(|| panic!("missing close_transaction fixture"));
    let close_tx = parse_fixture_transaction(
        close_raw
            .get("tx")
            .unwrap_or_else(|| panic!("missing close transaction")),
    )
    .with_external_id(fixture_str(close_raw, "external_id"));

    let mut updated_txs = active_transactions;
    updated_txs.push(close_tx);

    let new_units = get_latest_units(&updated_txs);
    assert_eq!(
        new_units,
        units(fixture_str(item, "expected_latest_units")),
        "After manual close, units must be 0"
    );

    // 3. Performance metrics after close: currentValue and investedAmount must be 0
    let metrics_after_close = get_metrics(
        &updated_txs,
        nav(fixture_str(item, "current_nav_after_close")),
        Some(PerformanceOptions::new().with_units_override(new_units)),
    );
    assert_eq!(
        metrics_after_close.current_value,
        money(fixture_str(item, "expected_current")),
        "After manual close, current valuation must be 0"
    );
    assert_eq!(
        metrics_after_close.invested_amount,
        money(fixture_str(item, "expected_invested")),
        "After manual close, invested amount must be 0"
    );
}
