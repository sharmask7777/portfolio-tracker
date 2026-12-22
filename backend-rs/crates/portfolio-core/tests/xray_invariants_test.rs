//! Production wrapper invariants for generated X-Ray/security catalogs,
//! overlap look-through, allocation normalization, and basis-point allocation.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::HashSet;
use std::str::FromStr;

use portfolio_core::xray::security_master::{
    MarketCapTier, SEBI_TOP_EQUITIES, resolve_security_classification,
};
use portfolio_core::xray::{
    AssetAllocationBreakdown, FundHolding, MarketCapBreakdown, aggregate_asset_allocation,
    aggregate_market_cap, calculate_fund_overlap, distribute_basis_points,
};
use rust_decimal::Decimal;

fn dec(value: &str) -> Decimal {
    Decimal::from_str(value).unwrap_or_else(|_| panic!("valid decimal {value}"))
}

#[test]
fn generated_security_catalog_integrity_and_unique_identifiers() {
    assert!(SEBI_TOP_EQUITIES.len() >= 100);
    let mut isins = HashSet::new();
    let mut symbols = HashSet::new();
    let mut names = HashSet::new();
    for entry in SEBI_TOP_EQUITIES {
        assert!(!entry.isin.is_empty() && !entry.symbol.is_empty());
        assert!(!entry.name.is_empty() && !entry.sector.is_empty());
        assert_ne!(entry.tier, MarketCapTier::Other);
        assert!(isins.insert(entry.isin));
        assert!(symbols.insert(entry.symbol));
        assert!(names.insert(entry.name));
    }
}

#[test]
fn resolver_precedence_and_guard_cases() {
    // ISIN takes precedence over conflicting symbol and name.
    let (sector, tier) = resolve_security_classification(
        Some("INE040A01034"),
        Some("TCS"),
        "Reliance Industries Limited",
    );
    assert_eq!(tier, MarketCapTier::Large);
    assert_eq!(sector, Some("Financial Services"));

    // Symbol takes precedence over conflicting name.
    let (sector, tier) = resolve_security_classification(None, Some("TCS"), "Infosys Limited");
    assert_eq!(tier, MarketCapTier::Large);
    assert_eq!(sector, Some("Technology"));

    // V-Guard keeps its own unresolved classification and never resolves to Visa.
    let (sector, tier) = resolve_security_classification(None, None, "V-Guard Industries Ltd.");
    assert_ne!(sector, Some("Financial Services"));
    assert_eq!(tier, MarketCapTier::Other);
}

#[test]
fn overlap_wrapper_symmetry_duplicates_and_self_sum() {
    let fund_a = vec![
        FundHolding::new("HDFC Bank Ltd.", dec("10.0")),
        FundHolding::new("HDFC Bank Limited", dec("2.5")),
        FundHolding::new("Infosys Ltd", dec("0")),
    ];
    let fund_b = vec![
        FundHolding::new("HDFC Bank Limited", dec("6.0")),
        FundHolding::new("Reliance Industries Ltd", dec("9.0")),
    ];
    let ab = calculate_fund_overlap("Fund A", &fund_a, "Fund B", &fund_b);
    let ba = calculate_fund_overlap("Fund B", &fund_b, "Fund A", &fund_a);
    assert_eq!(ab.overlap_percentage, dec("6"));
    assert_eq!(ab.overlap_percentage, ba.overlap_percentage);
    assert_eq!(ab.common_stocks.len(), 1);
    assert_eq!(ab.common_stocks[0].weight_a, dec("12.5"));
    assert_eq!(ab.common_stocks[0].weight_b, dec("6.0"));

    let self_overlap = calculate_fund_overlap("Fund A", &fund_a, "Fund A", &fund_a);
    assert_eq!(self_overlap.overlap_percentage, dec("12.5"));
}

#[test]
fn allocation_normalization_and_weighted_aggregation() {
    let normalized = MarketCapBreakdown::new(dec("35"), dec("10"), dec("5")).normalize();
    assert_eq!(normalized.large_cap, dec("70"));
    assert_eq!(normalized.mid_cap, dec("20"));
    assert_eq!(normalized.small_cap, dec("10"));

    let alloc =
        AssetAllocationBreakdown::new(dec("60"), dec("30"), dec("10"), dec("0")).normalize();
    assert_eq!(alloc.total(), dec("100"));

    let aggregated = aggregate_asset_allocation(&[
        (
            dec("100000"),
            AssetAllocationBreakdown::new(dec("100"), dec("0"), dec("0"), dec("0")),
        ),
        (
            dec("100000"),
            AssetAllocationBreakdown::new(dec("0"), dec("80"), dec("20"), dec("0")),
        ),
    ]);
    assert_eq!(aggregated.equity, dec("50"));
    assert_eq!(aggregated.debt, dec("40"));
    assert_eq!(aggregated.cash, dec("10"));

    let market_cap = aggregate_market_cap(&[
        (
            dec("100"),
            MarketCapBreakdown::new(dec("60"), dec("30"), dec("10")),
        ),
        (
            dec("100"),
            MarketCapBreakdown::new(dec("40"), dec("30"), dec("30")),
        ),
    ]);
    assert_eq!(market_cap.large_cap, dec("50"));
    assert_eq!(market_cap.mid_cap, dec("30"));
    assert_eq!(market_cap.small_cap, dec("20"));
}

#[test]
fn basis_point_distribution_sum_and_tie_break() {
    assert_eq!(
        distribute_basis_points(&[dec("1"), dec("1"), dec("1")], 10_000),
        vec![3334, 3333, 3333]
    );
    assert_eq!(
        distribute_basis_points(&[dec("1"), dec("2")], 10_000),
        vec![3333, 6667]
    );
    assert_eq!(
        distribute_basis_points(&[Decimal::ZERO, Decimal::ZERO], 10_000),
        vec![0, 0]
    );
    assert_eq!(distribute_basis_points(&[], 10_000), Vec::<i64>::new());
}
