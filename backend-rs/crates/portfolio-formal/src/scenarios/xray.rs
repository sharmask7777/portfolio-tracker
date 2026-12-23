#![cfg(kani)]
#![allow(unreachable_pub)]
//! Kani scenario adapters and bounded properties for X-Ray overlap,
//! basis-point allocation, allocation normalization, and security-master
//! catalog resolution.
//!
//! Adapters call only `portfolio_exact::xray` kernels; no decimal, chrono,
//! serde, formatting, or allocating code is reachable from these harnesses.

use portfolio_exact::xray::{
    CatalogCandidates, OverlapEntry, WeightEntry, WeightedFourEntry, distribute_basis_points,
    normalize_four, resolve_catalog_entry, weighted_four, weighted_overlap,
};

const MAX_OVERLAP_FIXTURE_ENTRIES: usize = 16;
const MAX_HIERARCHY_WEIGHTS: usize = 8;

/// One weighted stock fixture entry for overlap harnesses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeightInput {
    /// Deterministic stock identifier.
    pub stock_id: u32,
    /// Portfolio weight scaled by `10_000`.
    pub weight: i128,
}

/// One expected common-stock row for overlap harnesses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommonInput {
    /// Deterministic stock identifier.
    pub stock_id: u32,
    /// Expected first-fund weight.
    pub weight_a: i128,
    /// Expected second-fund weight.
    pub weight_b: i128,
}

/// One catalog resolution precedence check for security-master harnesses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogResolutionCheck {
    /// Per-pass catalog match candidates.
    pub candidates: CatalogCandidates,
    /// Expected winning catalog index.
    pub expected_index: Option<usize>,
}

/// Checks one concrete weighted-overlap scenario against the exact kernel.
pub fn check_overlap_case(
    entries_a: &[WeightInput],
    entries_b: &[WeightInput],
    expected_overlap: i128,
    expected_common: &[CommonInput],
) {
    assert!(entries_a.len() <= MAX_OVERLAP_FIXTURE_ENTRIES);
    assert!(entries_b.len() <= MAX_OVERLAP_FIXTURE_ENTRIES);
    assert!(expected_common.len() <= MAX_OVERLAP_FIXTURE_ENTRIES);

    let mut a = [WeightEntry::EMPTY; MAX_OVERLAP_FIXTURE_ENTRIES];
    let mut b = [WeightEntry::EMPTY; MAX_OVERLAP_FIXTURE_ENTRIES];
    for (index, entry) in entries_a.iter().enumerate() {
        a[index] = WeightEntry::new(entry.stock_id, entry.weight);
    }
    for (index, entry) in entries_b.iter().enumerate() {
        b[index] = WeightEntry::new(entry.stock_id, entry.weight);
    }

    let mut common_out = [OverlapEntry::EMPTY; MAX_OVERLAP_FIXTURE_ENTRIES];
    match weighted_overlap(
        &a[..entries_a.len()],
        &b[..entries_b.len()],
        &mut common_out,
    ) {
        Ok(summary) => {
            assert!(summary.overlap == expected_overlap);
            assert!(summary.common_count == expected_common.len());
            for (index, expected) in expected_common.iter().enumerate() {
                let actual = common_out[index];
                assert!(actual.stock_id == expected.stock_id);
                assert!(actual.weight_a == expected.weight_a);
                assert!(actual.weight_b == expected.weight_b);
            }
        }
        Err(_) => assert!(false),
    }
}

/// Checks a concrete hierarchy basis-point distribution projection.
pub fn check_hierarchy_case(
    active_weights: &[i128],
    expected_root_bps: &[i64],
    sector_weights: &[i128],
    expected_sector_bps: &[i64],
) {
    assert!(active_weights.len() <= MAX_HIERARCHY_WEIGHTS);
    assert!(sector_weights.len() <= MAX_HIERARCHY_WEIGHTS);
    assert!(expected_root_bps.len() == active_weights.len());
    assert!(expected_sector_bps.len() == sector_weights.len());

    let mut root_out = [0_i64; MAX_HIERARCHY_WEIGHTS];
    match distribute_basis_points(
        active_weights,
        10_000,
        &mut root_out[..active_weights.len()],
    ) {
        Ok(()) => {
            let mut root_sum = 0_i64;
            for (index, expected) in expected_root_bps.iter().enumerate() {
                assert!(root_out[index] == *expected);
                root_sum += root_out[index];
            }
            assert!(root_sum == 10_000);
        }
        Err(_) => assert!(false),
    }

    let mut sector_out = [0_i64; MAX_HIERARCHY_WEIGHTS];
    match distribute_basis_points(
        sector_weights,
        10_000,
        &mut sector_out[..sector_weights.len()],
    ) {
        Ok(()) => {
            let mut sector_sum = 0_i64;
            for (index, expected) in expected_sector_bps.iter().enumerate() {
                assert!(sector_out[index] == *expected);
                sector_sum += sector_out[index];
            }
            assert!(sector_sum == 10_000);
        }
        Err(_) => assert!(false),
    }
}

/// Checks concrete catalog precedence decision indices.
pub fn check_catalog_resolution_case(checks: &[CatalogResolutionCheck]) {
    for check in checks {
        assert!(resolve_catalog_entry(check.candidates) == check.expected_index);
    }
}

/// Representative resolver-precedence checks for catalog integrity scenarios.
pub fn check_catalog_integrity_case() {
    let all = CatalogCandidates {
        isin: Some(0),
        symbol: Some(1),
        exact_name: Some(2),
        normalized_name: Some(3),
        symbol_word: Some(4),
        name_token: Some(5),
    };
    assert!(resolve_catalog_entry(all) == Some(0));
    assert!(resolve_catalog_entry(CatalogCandidates { isin: None, ..all }) == Some(1));
    assert!(
        resolve_catalog_entry(CatalogCandidates {
            isin: None,
            symbol: None,
            ..all
        }) == Some(2)
    );
    assert!(
        resolve_catalog_entry(CatalogCandidates {
            isin: None,
            symbol: None,
            exact_name: None,
            ..all
        }) == Some(3)
    );
    assert!(
        resolve_catalog_entry(CatalogCandidates {
            isin: None,
            symbol: None,
            exact_name: None,
            normalized_name: None,
            ..all
        }) == Some(4)
    );
    assert!(
        resolve_catalog_entry(CatalogCandidates {
            isin: None,
            symbol: None,
            exact_name: None,
            normalized_name: None,
            symbol_word: None,
            ..all
        }) == Some(5)
    );
    assert!(resolve_catalog_entry(CatalogCandidates::default()) == None);
}

#[kani::proof]
#[kani::unwind(4)]
fn property_xray_overlap_bounds_symmetry_self() {
    let a: i32 = kani::any();
    let b: i32 = kani::any();
    kani::assume(a >= 0 && a <= 1_000_000);
    kani::assume(b >= 0 && b <= 1_000_000);
    let entries_a = [WeightEntry::new(0, i128::from(a))];
    let entries_b = [WeightEntry::new(0, i128::from(b))];
    let mut common = [OverlapEntry::EMPTY; 1];
    let summary = match weighted_overlap(&entries_a, &entries_b, &mut common) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let ai = i128::from(a);
    let bi = i128::from(b);
    let expected_overlap = if ai < bi { ai } else { bi };
    assert!(summary.overlap == expected_overlap);
    assert!(summary.overlap >= 0);
    assert!(summary.overlap <= ai);
    assert!(summary.overlap <= bi);
    assert!(summary.common_count == if expected_overlap > 0 { 1 } else { 0 });

    // Empty universes are vacuously zero.
    let mut empty_common = [OverlapEntry::EMPTY; 1];
    let empty = match weighted_overlap(&[], &[], &mut empty_common) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(empty.overlap == 0 && empty.common_count == 0);

    // Concrete symmetry and self-overlap checks matching the Lean theorems.
    let concrete_a = [WeightEntry::new(0, 10_000)];
    let concrete_b = [WeightEntry::new(0, 25_000)];
    let mut concrete_ab = [OverlapEntry::EMPTY; 1];
    let mut concrete_ba = [OverlapEntry::EMPTY; 1];
    let mut concrete_self = [OverlapEntry::EMPTY; 1];
    let ab = match weighted_overlap(&concrete_a, &concrete_b, &mut concrete_ab) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let ba = match weighted_overlap(&concrete_b, &concrete_a, &mut concrete_ba) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let self_overlap = match weighted_overlap(&concrete_a, &concrete_a, &mut concrete_self) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(ab.overlap == 10_000);
    assert!(ab.overlap == ba.overlap);
    assert!(self_overlap.overlap == 10_000);
}

/// Basis-point distribution sums exactly to the target. Bounds are capped at
/// 100 per weight: the kernel divides by the symbolic weight total, and CBMC
/// cannot finish a 128-bit division with a symbolic divisor beyond this range;
/// Lean `distributeBasisPoints_sum` carries the universal claim.
#[kani::proof]
#[kani::unwind(6)]
fn property_xray_basis_point_sum() {
    let w0: i32 = kani::any();
    let w1: i32 = kani::any();
    kani::assume(w0 >= 0 && w0 <= 100);
    kani::assume(w1 >= 0 && w1 <= 100);
    kani::assume(i64::from(w0) + i64::from(w1) > 0);
    let weights = [i128::from(w0), i128::from(w1)];
    let mut out = [0_i64; 2];
    match distribute_basis_points(&weights, 10_000, &mut out) {
        Ok(()) => {
            assert!(out[0] >= 0 && out[1] >= 0);
            assert!(out[0] + out[1] == 10_000);
        }
        Err(_) => assert!(false),
    }
}

#[kani::proof]
fn property_xray_normalize_four() {
    // Symbolic components are out of Kani's budget: `normalize_four` reduces
    // each rate through `reduced_rate`'s Euclidean gcd loop, which CBMC cannot
    // unroll symbolically in reasonable time. The universal ratio theorem is
    // proved in Lean (`normalizeAllocation_ratio_sum`); Kani checks concrete
    // cases plus the symbolic basis-point property below.
    let cases: [[i128; 4]; 4] = [[60, 30, 10, 0], [35, 10, 5, 0], [1, 1, 1, 1], [0, 0, 0, 0]];
    for components in cases {
        let total = components[0] + components[1] + components[2] + components[3];
        let rates = match normalize_four(components) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
        for (index, rate) in rates.iter().enumerate() {
            assert!(rate.denominator > 0);
            assert!(rate.numerator >= 0);
            if total == 0 {
                assert!(rate.numerator == 0 && rate.denominator == 1);
            } else {
                assert!(rate.numerator * total == rate.denominator * components[index] * 100);
            }
        }
    }
}

/// Cross-multiplied rational equality with a positive actual denominator.
fn rate_matches(
    actual_num: i128,
    actual_den: i128,
    expected_num: i128,
    expected_den: i128,
) -> bool {
    actual_den > 0 && actual_num * expected_den == expected_num * actual_den
}

/// Checks the self-overlap assertion of one weighted-overlap scenario.
pub fn check_overlap_self_case(entries: &[WeightInput], expected_self: i128) {
    assert!(entries.len() <= MAX_OVERLAP_FIXTURE_ENTRIES);
    let mut input = [WeightEntry::EMPTY; MAX_OVERLAP_FIXTURE_ENTRIES];
    for (index, entry) in entries.iter().enumerate() {
        input[index] = WeightEntry::new(entry.stock_id, entry.weight);
    }
    let mut common = [OverlapEntry::EMPTY; MAX_OVERLAP_FIXTURE_ENTRIES];
    match weighted_overlap(
        &input[..entries.len()],
        &input[..entries.len()],
        &mut common,
    ) {
        Ok(summary) => assert!(summary.overlap == expected_self),
        Err(_) => assert!(false),
    }
}

/// Checks one concrete four-way allocation normalization against `normalize_four`.
pub fn check_allocation_case(components: [i128; 4], expected_numerators: &[i128; 4]) {
    let rates = match normalize_four(components) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    for (index, rate) in rates.iter().enumerate() {
        assert!(rate_matches(
            rate.numerator,
            rate.denominator,
            expected_numerators[index],
            100
        ));
    }
}

/// Checks one value-weighted aggregation against `weighted_four`.
pub fn check_aggregate_case(
    asset_funds: &[(i128, [i128; 4])],
    expected_asset: &[i128; 4],
    market_funds: &[(i128, [i128; 4])],
    expected_market: &[i128; 4],
) {
    let check = |funds: &[(i128, [i128; 4])], expected: &[i128; 4]| {
        let mut entries = [WeightedFourEntry {
            value: 0,
            components: [0; 4],
        }; MAX_HIERARCHY_WEIGHTS];
        assert!(funds.len() <= MAX_HIERARCHY_WEIGHTS);
        for (index, (value, components)) in funds.iter().enumerate() {
            entries[index] = WeightedFourEntry {
                value: *value,
                components: *components,
            };
        }
        let rates = match weighted_four(&entries[..funds.len()]) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
        for (index, rate) in rates.iter().enumerate() {
            assert!(rate_matches(
                rate.numerator,
                rate.denominator,
                expected[index],
                1
            ));
        }
    };
    check(asset_funds, expected_asset);
    check(market_funds, expected_market);
}

/// Checks one basis-point distribution against `distribute_basis_points`.
pub fn check_basis_points_case(weights: &[i128], total: i64, expected: &[i64]) {
    assert!(weights.len() <= MAX_HIERARCHY_WEIGHTS);
    assert!(expected.len() == weights.len());
    let mut out = [0_i64; MAX_HIERARCHY_WEIGHTS];
    match distribute_basis_points(weights, total, &mut out[..weights.len()]) {
        Ok(()) => {
            for (index, value) in expected.iter().enumerate() {
                assert!(out[index] == *value);
            }
        }
        Err(_) => assert!(false),
    }
}

/// Bounded property: every prefix of the generated catalog has non-empty
/// identifiers and unique ISINs and symbols.
#[kani::proof]
#[kani::unwind(18)]
fn property_catalog_integrity_bounded() {
    let catalog = portfolio_core::xray::security_master::SEBI_TOP_EQUITIES;
    let prefix: usize = kani::any();
    kani::assume(prefix >= 1 && prefix <= 16 && prefix <= catalog.len());
    let mut index = 0;
    while index < prefix {
        assert!(!catalog[index].isin.is_empty());
        assert!(!catalog[index].symbol.is_empty());
        let mut other = index + 1;
        while other < prefix {
            assert!(catalog[index].isin != catalog[other].isin);
            assert!(catalog[index].symbol != catalog[other].symbol);
            other += 1;
        }
        index += 1;
    }
}

/// Symbolic property: the catalog resolver honours ISIN > symbol > exact name
/// > normalized name > symbol word > name token, and returns `None` only when
/// every candidate is absent.
#[kani::proof]
fn property_catalog_resolution_precedence() {
    let isin: Option<u8> = kani::any();
    let symbol: Option<u8> = kani::any();
    let exact_name: Option<u8> = kani::any();
    let normalized_name: Option<u8> = kani::any();
    let symbol_word: Option<u8> = kani::any();
    let name_token: Option<u8> = kani::any();
    let candidates = CatalogCandidates {
        isin: isin.map(usize::from),
        symbol: symbol.map(usize::from),
        exact_name: exact_name.map(usize::from),
        normalized_name: normalized_name.map(usize::from),
        symbol_word: symbol_word.map(usize::from),
        name_token: name_token.map(usize::from),
    };
    let result = resolve_catalog_entry(candidates);
    if let Some(index) = isin {
        assert!(result == Some(usize::from(index)));
    } else if let Some(index) = symbol {
        assert!(result == Some(usize::from(index)));
    } else if let Some(index) = exact_name {
        assert!(result == Some(usize::from(index)));
    } else if let Some(index) = normalized_name {
        assert!(result == Some(usize::from(index)));
    } else if let Some(index) = symbol_word {
        assert!(result == Some(usize::from(index)));
    } else if let Some(index) = name_token {
        assert!(result == Some(usize::from(index)));
    } else {
        assert!(result == None);
    }
}
