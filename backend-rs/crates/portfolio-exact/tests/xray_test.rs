//! Exact-kernel tests for X-Ray overlap, basis-point allocation, allocation
//! normalization, and catalog resolution precedence.

use portfolio_exact::arithmetic::Rate;
use portfolio_exact::xray::{
    CatalogCandidates, OverlapEntry, WEIGHT_SCALE, WeightEntry, WeightedFourEntry,
    distribute_basis_points, normalize_four, resolve_catalog_entry, weighted_four,
    weighted_overlap,
};

fn rate_equals(rate: Rate, numerator: i128, denominator: i128) -> bool {
    rate.denominator > 0
        && rate.numerator.checked_mul(denominator) == Some(numerator * rate.denominator)
}

#[test]
fn test_weighted_overlap_symmetry_bounds_and_self_overlap() {
    let entries_a = [
        WeightEntry::new(0, 10 * WEIGHT_SCALE),
        WeightEntry::new(1, 85_000),
        WeightEntry::new(2, 70_000),
    ];
    let entries_b = [
        WeightEntry::new(0, 60_000),
        WeightEntry::new(1, 90_000),
        WeightEntry::new(3, 80_000),
    ];
    let mut common_ab = [OverlapEntry::EMPTY; 4];
    let mut common_ba = [OverlapEntry::EMPTY; 4];
    let summary_ab =
        weighted_overlap(&entries_a, &entries_b, &mut common_ab).expect("in-domain overlap A/B");
    let summary_ba =
        weighted_overlap(&entries_b, &entries_a, &mut common_ba).expect("in-domain overlap B/A");

    assert_eq!(summary_ab.overlap, 145_000);
    assert_eq!(summary_ab.overlap, summary_ba.overlap);
    assert_eq!(summary_ab.common_count, 2);
    assert_eq!(summary_ab.common_count, summary_ba.common_count);
    assert!(summary_ab.overlap >= 0);
    assert!(summary_ab.overlap <= 100 * WEIGHT_SCALE);

    // Ordering: max weight descending, then stock id ascending.
    assert_eq!(common_ab[0].stock_id, 0);
    assert_eq!(common_ab[0].weight_a, 100_000);
    assert_eq!(common_ab[0].weight_b, 60_000);
    assert_eq!(common_ab[1].stock_id, 1);
    assert_eq!(common_ab[1].weight_a, 85_000);
    assert_eq!(common_ab[1].weight_b, 90_000);

    // Symmetry swaps the per-fund weights while preserving id ordering.
    assert_eq!(common_ba[0].stock_id, 0);
    assert_eq!(common_ba[0].weight_a, 60_000);
    assert_eq!(common_ba[0].weight_b, 100_000);
    assert_eq!(common_ba[1].stock_id, 1);
    assert_eq!(common_ba[1].weight_a, 90_000);
    assert_eq!(common_ba[1].weight_b, 85_000);

    let mut self_common = [OverlapEntry::EMPTY; 4];
    let self_summary =
        weighted_overlap(&entries_a, &entries_a, &mut self_common).expect("self overlap");
    assert_eq!(self_summary.overlap, 100_000 + 85_000 + 70_000);
    assert_eq!(self_summary.common_count, 3);
    assert_eq!(self_common[0].weight_a, self_common[0].weight_b);
}

#[test]
fn test_weighted_overlap_aggregates_duplicate_ids_and_skips_nonpositive() {
    let entries_a = [
        WeightEntry::new(1, 10_000),
        WeightEntry::new(1, 20_000),
        WeightEntry::new(2, 0),
        WeightEntry::new(3, -5_000),
    ];
    let entries_b = [
        WeightEntry::new(1, 15_000),
        WeightEntry::new(2, 5_000),
        WeightEntry::new(3, 9_000),
    ];
    let mut common = [OverlapEntry::EMPTY; 4];
    let summary = weighted_overlap(&entries_a, &entries_b, &mut common).expect("duplicates");
    assert_eq!(summary.overlap, 15_000);
    assert_eq!(summary.common_count, 1);
    assert_eq!(common[0].stock_id, 1);
    assert_eq!(common[0].weight_a, 30_000);
    assert_eq!(common[0].weight_b, 15_000);
}

#[test]
fn test_weighted_overlap_empty_and_nonpositive_weights() {
    let mut common = [OverlapEntry::EMPTY; 2];
    let summary =
        weighted_overlap(&[], &[WeightEntry::new(1, 5_000)], &mut common).expect("empty A");
    assert_eq!(summary.overlap, 0);
    assert_eq!(summary.common_count, 0);

    let nonpositive = [WeightEntry::new(1, 0), WeightEntry::new(2, -100)];
    let summary =
        weighted_overlap(&nonpositive, &nonpositive, &mut common).expect("nonpositive weights");
    assert_eq!(summary.overlap, 0);
    assert_eq!(summary.common_count, 0);

    let mut too_small: [OverlapEntry; 0] = [];
    let entries_a = [WeightEntry::new(1, 5_000)];
    assert!(weighted_overlap(&entries_a, &entries_a, &mut too_small).is_err());
}

#[test]
fn test_weighted_overlap_ordering_ties_by_stock_id() {
    let entries_a = [WeightEntry::new(5, 40_000), WeightEntry::new(2, 40_000)];
    let entries_b = [WeightEntry::new(5, 20_000), WeightEntry::new(2, 30_000)];
    let mut common = [OverlapEntry::EMPTY; 2];
    let summary = weighted_overlap(&entries_a, &entries_b, &mut common).expect("tie ordering");
    assert_eq!(summary.common_count, 2);
    assert_eq!(common[0].stock_id, 2);
    assert_eq!(common[1].stock_id, 5);
}

#[test]
fn test_distribute_basis_points_exact_sum_and_tie_breaking() {
    let mut out = [0_i64; 3];
    distribute_basis_points(&[10_000, 10_000, 10_000], 10_000, &mut out).expect("equal weights");
    assert_eq!(out, [3_334, 3_333, 3_333]);
    assert_eq!(out.iter().sum::<i64>(), 10_000);

    let mut pair = [0_i64; 2];
    distribute_basis_points(&[10_000, 20_000], 10_000, &mut pair).expect("remainder order");
    assert_eq!(pair, [3_333, 6_667]);
    assert_eq!(pair.iter().sum::<i64>(), 10_000);

    let mut zeros = [7_i64; 2];
    distribute_basis_points(&[0, 0], 10_000, &mut zeros).expect("zero weights");
    assert_eq!(zeros, [0, 0]);

    let mut zero_total = [7_i64; 3];
    distribute_basis_points(&[1, 2, 3], 0, &mut zero_total).expect("zero total");
    assert_eq!(zero_total, [0, 0, 0]);

    let mut empty: [i64; 0] = [];
    distribute_basis_points(&[], 10_000, &mut empty).expect("empty weights");

    let mut too_small = [0_i64; 1];
    assert!(distribute_basis_points(&[1, 2], 10_000, &mut too_small).is_err());
    let mut valid = [0_i64; 2];
    let mut weights = Vec::with_capacity(300);
    weights.extend(std::iter::repeat_n(1_i128, 300));
    assert!(distribute_basis_points(&weights, 10_000, &mut valid).is_err());
}

#[test]
fn test_normalize_four_ratios_and_zero_sum() {
    let normalized = normalize_four([60, 30, 10, 0]).expect("normalize allocation");
    assert!(rate_equals(normalized[0], 60, 1));
    assert!(rate_equals(normalized[1], 30, 1));
    assert!(rate_equals(normalized[2], 10, 1));
    assert!(rate_equals(normalized[3], 0, 1));

    let normalized = normalize_four([35, 10, 5, 0]).expect("normalize 50 total");
    assert!(rate_equals(normalized[0], 70, 1));
    assert!(rate_equals(normalized[1], 20, 1));
    assert!(rate_equals(normalized[2], 10, 1));
    assert!(rate_equals(normalized[3], 0, 1));

    let normalized = normalize_four([1, 1, 1, 1]).expect("equal quarters");
    for rate in normalized {
        assert!(rate_equals(rate, 25, 1));
    }

    let zero = normalize_four([0, 0, 0, 0]).expect("zero allocation");
    for rate in zero {
        assert_eq!(
            rate,
            Rate {
                numerator: 0,
                denominator: 1
            }
        );
    }
}

#[test]
fn test_weighted_four_aggregation() {
    let entries = [
        WeightedFourEntry {
            value: 100_000,
            components: [100, 0, 0, 0],
        },
        WeightedFourEntry {
            value: 100_000,
            components: [0, 80, 20, 0],
        },
    ];
    let weighted = weighted_four(&entries).expect("weighted four");
    assert!(rate_equals(weighted[0], 50, 1));
    assert!(rate_equals(weighted[1], 40, 1));
    assert!(rate_equals(weighted[2], 10, 1));
    assert!(rate_equals(weighted[3], 0, 1));

    let zero = weighted_four(&[]).expect("empty weighted");
    for rate in zero {
        assert_eq!(
            rate,
            Rate {
                numerator: 0,
                denominator: 1
            }
        );
    }

    let ignored = weighted_four(&[
        WeightedFourEntry {
            value: 0,
            components: [10, 20, 30, 40],
        },
        WeightedFourEntry {
            value: -5,
            components: [10, 20, 30, 40],
        },
    ])
    .expect("nonpositive values");
    for rate in ignored {
        assert_eq!(
            rate,
            Rate {
                numerator: 0,
                denominator: 1
            }
        );
    }
}

#[test]
fn test_resolve_catalog_entry_precedence_and_fallback() {
    let all = CatalogCandidates {
        isin: Some(10),
        symbol: Some(20),
        exact_name: Some(30),
        normalized_name: Some(40),
        symbol_word: Some(50),
        name_token: Some(60),
    };
    assert_eq!(resolve_catalog_entry(all), Some(10));
    assert_eq!(
        resolve_catalog_entry(CatalogCandidates { isin: None, ..all }),
        Some(20)
    );
    assert_eq!(
        resolve_catalog_entry(CatalogCandidates {
            isin: None,
            symbol: None,
            ..all
        }),
        Some(30)
    );
    assert_eq!(
        resolve_catalog_entry(CatalogCandidates {
            isin: None,
            symbol: None,
            exact_name: None,
            ..all
        }),
        Some(40)
    );
    assert_eq!(
        resolve_catalog_entry(CatalogCandidates {
            isin: None,
            symbol: None,
            exact_name: None,
            normalized_name: None,
            ..all
        }),
        Some(50)
    );
    assert_eq!(
        resolve_catalog_entry(CatalogCandidates {
            isin: None,
            symbol: None,
            exact_name: None,
            normalized_name: None,
            symbol_word: None,
            ..all
        }),
        Some(60)
    );
    assert_eq!(resolve_catalog_entry(CatalogCandidates::default()), None);
}
