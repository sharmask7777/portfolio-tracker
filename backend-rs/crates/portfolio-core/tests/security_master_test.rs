//! Tests for the Security Master catalog and market cap classification engine.
//!
//! Validates:
//! 1. Resolution of Large Cap equities (e.g., HDFC Bank, TCS, Reliance).
//! 2. Resolution of Mid Cap equities (e.g., Indian Hotels, Cummins India, Federal Bank).
//! 3. Resolution of Small Cap equities (e.g., Sonata Software, CEAT, Karur Vysya Bank).
//! 4. Unmapped / foreign / unclassified equities fallback cleanly to MarketCapTier::Other.
//! 5. Lookup by ISIN, symbol, and normalized company name.

#![allow(clippy::unwrap_used, clippy::panic)]

use portfolio_core::xray::security_master::{
    MarketCapTier, SEBI_TOP_EQUITIES, classify_stock_market_cap, classify_stock_sector,
    resolve_security_classification,
};

const XRAY_SCENARIO_JSON: &str = include_str!("../../../formal/scenarios/xray.json");

fn xray_scenarios() -> &'static serde_json::Value {
    use std::sync::OnceLock;
    static SCENARIOS: OnceLock<serde_json::Value> = OnceLock::new();
    SCENARIOS.get_or_init(|| {
        serde_json::from_str(XRAY_SCENARIO_JSON)
            .unwrap_or_else(|_| panic!("valid X-Ray scenario fixture JSON"))
    })
}

fn security_fixture_item(id: &str) -> &'static serde_json::Value {
    xray_scenarios()
        .get("security_cases")
        .and_then(serde_json::Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(serde_json::Value::as_str) == Some(id))
        })
        .unwrap_or_else(|| panic!("missing security fixture {id}"))
}

fn fixture_str<'a>(item: &'a serde_json::Value, key: &str) -> &'a str {
    item.get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("missing string field {key}"))
}

fn fixture_opt_str<'a>(item: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    item.get(key).and_then(serde_json::Value::as_str)
}

fn fixture_tier(item: &serde_json::Value) -> MarketCapTier {
    match fixture_str(item, "expected_tier") {
        "large" => MarketCapTier::Large,
        "mid" => MarketCapTier::Mid,
        "small" => MarketCapTier::Small,
        "other" => MarketCapTier::Other,
        other => panic!("unsupported fixture tier {other}"),
    }
}

fn fixture_checks(item: &serde_json::Value) -> &[serde_json::Value] {
    item.get("checks")
        .and_then(serde_json::Value::as_array)
        .map_or_else(|| panic!("missing fixture checks array"), Vec::as_slice)
}

fn check_resolution(item: &serde_json::Value) -> &[serde_json::Value] {
    let checks = fixture_checks(item);
    for check in checks {
        let (sector, tier) = resolve_security_classification(
            fixture_opt_str(check, "isin"),
            fixture_opt_str(check, "symbol"),
            fixture_str(check, "name"),
        );
        assert_eq!(sector, fixture_opt_str(check, "expected_sector"));
        assert_eq!(tier, fixture_tier(check));
        if let Some(expected_tier_text) = fixture_opt_str(check, "expected_tier_as_str") {
            assert_eq!(tier.as_str(), expected_tier_text);
        }
    }
    checks
}

#[test]
fn test_large_cap_resolution() {
    let item = security_fixture_item("large_cap_resolution");
    let checks = fixture_checks(item);
    assert_eq!(checks.len(), 3);
    check_resolution(item);
}

#[test]
fn test_mid_cap_resolution() {
    let item = security_fixture_item("mid_cap_resolution");
    let checks = fixture_checks(item);
    assert_eq!(checks.len(), 3);
    check_resolution(item);
}

#[test]
fn test_small_cap_resolution() {
    let item = security_fixture_item("small_cap_resolution");
    let checks = fixture_checks(item);
    assert_eq!(checks.len(), 3);
    check_resolution(item);
}

#[test]
fn test_unmapped_equity_fallback_to_other() {
    let item = security_fixture_item("unmapped_equity_fallback_to_other");
    let checks = fixture_checks(item);
    assert_eq!(checks.len(), 3);
    for check in checks {
        let operation = fixture_str(check, "operation");
        let isin = fixture_opt_str(check, "isin");
        let symbol = fixture_opt_str(check, "symbol");
        let name = fixture_str(check, "name");
        match operation {
            "resolve" => {
                let (sector, tier) = resolve_security_classification(isin, symbol, name);
                assert_eq!(tier, fixture_tier(check));
                assert_eq!(sector, fixture_opt_str(check, "expected_sector"));
                if let Some(expected_tier_text) = fixture_opt_str(check, "expected_tier_as_str") {
                    assert_eq!(tier.as_str(), expected_tier_text);
                }
            }
            "market_cap" => {
                assert_eq!(
                    classify_stock_market_cap(isin, symbol, name),
                    fixture_tier(check)
                );
            }
            "sector" => {
                assert_eq!(
                    classify_stock_sector(isin, symbol, name),
                    fixture_str(check, "expected_sector")
                );
            }
            other => panic!("unsupported fallback fixture operation {other}"),
        }
    }
}

#[test]
fn test_sebi_top_equities_dataset_integrity() {
    let item = security_fixture_item("sebi_top_equities_dataset_integrity");
    let min_count = item
        .get("min_count")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or_else(|| panic!("missing min_count"));
    assert!(
        SEBI_TOP_EQUITIES.len() >= min_count,
        "Static catalog must contain at least {min_count} top equities"
    );

    let mut isins = std::collections::HashSet::new();
    let mut symbols = std::collections::HashSet::new();
    let mut names = std::collections::HashSet::new();
    for eq in SEBI_TOP_EQUITIES {
        assert!(
            !eq.isin.is_empty(),
            "ISIN must not be empty for {}",
            eq.name
        );
        assert!(
            !eq.symbol.is_empty(),
            "Symbol must not be empty for {}",
            eq.name
        );
        assert!(
            !eq.name.is_empty(),
            "Name must not be empty for {}",
            eq.symbol
        );
        assert!(
            !eq.sector.is_empty(),
            "Sector must not be empty for {}",
            eq.name
        );
        assert!(
            isins.insert(eq.isin),
            "Duplicate ISIN found in SEBI_TOP_EQUITIES: {}",
            eq.isin
        );
        assert!(
            symbols.insert(eq.symbol),
            "Duplicate symbol found in SEBI_TOP_EQUITIES: {}",
            eq.symbol
        );
        assert!(
            names.insert(eq.name),
            "Duplicate name found in SEBI_TOP_EQUITIES: {}",
            eq.name
        );
    }
}

#[test]
fn test_v_guard_does_not_match_visa() {
    let item = security_fixture_item("v_guard_does_not_match_visa");
    let (sector, _tier) = portfolio_core::xray::resolve_security_classification(
        None,
        None,
        fixture_str(item, "name"),
    );
    assert_ne!(
        sector,
        Some(fixture_str(item, "forbidden_sector")),
        "V-Guard Industries must not falsely match Visa Inc. (symbol 'V')"
    );
}
