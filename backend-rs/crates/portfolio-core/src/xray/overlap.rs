//! Mutual fund portfolio overlap and stock intersection engine.
//!
//! Provides institutional portfolio look-through analytics calculating the commonality
//! between two mutual funds or investment portfolios:
//!
//! # Mathematical Formulation:
//! For two funds $A$ and $B$ holding constituent stocks with weights $w_A(c)$ and $w_B(c)$:
//!
//! $$\text{Overlap}(A, B) = \sum_{c \in A \cap B} \min(w_A(c), w_B(c))$$
//!
//! # Invariant Properties:
//! 1. **Symmetry**: $\text{Overlap}(A, B) = \text{Overlap}(B, A)$.
//! 2. **Identity / Self-Overlap**: $\text{Overlap}(A, A) = \sum_{c \in A} w_A(c)$ ($100\%$ for a fully invested fund).
//! 3. **Boundedness**: $0.0 \le \text{Overlap}(A, B) \le 100.0$ for all valid weight distributions.
//! 4. **Deterministic Ordering**: Common stocks are sorted by $\max(w_A(c), w_B(c))$ descending,
//!    with alphabetical tie-breaking on normalized company names.

use std::collections::BTreeMap;

use portfolio_exact::xray::{OverlapEntry, WeightEntry, weighted_overlap};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::tax::decimal_to_scaled;

/// Underlying constituent holding of a fund or portfolio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FundHolding {
    /// Company or security name (e.g. "HDFC Bank Ltd.").
    pub name: String,
    /// Percentage portfolio weight (e.g. `10.0` for 10.0%).
    pub weight: Decimal,
}

impl FundHolding {
    /// Constructs a new [`FundHolding`].
    pub fn new(name: impl Into<String>, weight: Decimal) -> Self {
        Self {
            name: name.into(),
            weight,
        }
    }
}

/// A common stock held across two mutual funds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommonStock {
    /// Display name of the common holding.
    pub name: String,
    /// Percentage weight of this holding in Fund A.
    #[serde(with = "rust_decimal::serde::float")]
    pub weight_a: Decimal,
    /// Percentage weight of this holding in Fund B.
    #[serde(with = "rust_decimal::serde::float")]
    pub weight_b: Decimal,
}

/// Detailed overlap analysis between two funds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FundOverlap {
    /// Name of the first fund.
    pub fund_a: String,
    /// Name of the second fund.
    pub fund_b: String,
    /// Total percentage overlap: $\sum_{c} \min(w_A(c), w_B(c))$.
    #[serde(with = "rust_decimal::serde::float")]
    pub overlap_percentage: Decimal,
    /// Common stocks held by both funds, ordered by maximum weight descending.
    pub common_stocks: Vec<CommonStock>,
}

/// Deterministic canonical stock name normalizer.
///
/// Strips punctuation, converts to uppercase, and removes corporate suffixes
/// (e.g. "LTD", "LIMITED", "CORP", "INC", "PVT", "EQUITY", "COMPANY", "CO", etc.)
/// so that holdings from different AMCs/funds deduplicate and intersect cleanly.
pub fn normalize_stock_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                ' '
            }
        })
        .collect();

    const STOP_WORDS: &[&str] = &[
        "LIMITED",
        "LTD",
        "CORP",
        "CORPORATION",
        "INC",
        "PVT",
        "EQUITY",
        "HOLDING",
        "HOLDINGS",
        "COMPANY",
        "CO",
    ];

    let tokens: Vec<&str> = clean
        .split_whitespace()
        .filter(|t| !STOP_WORDS.contains(t))
        .collect();

    if tokens.is_empty() {
        clean.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        tokens.join(" ")
    }
}

/// Calculates the weighted intersection and overlap between two mutual funds.
///
/// Overlap formula:
/// `overlap = sum_{c in A cap B} min(weight_A(c), weight_B(c))`
///
/// Properties:
/// - Strictly symmetric: `overlap(A, B).overlap_percentage == overlap(B, A).overlap_percentage`
/// - Self-overlap: `overlap(A, A).overlap_percentage == sum(weights_A)`
/// - Bounded: `0 <= overlap_percentage <= 100` (for funds with valid weights)
/// - Common stocks are sorted by maximum weight descending.
pub fn calculate_fund_overlap(
    name_a: &str,
    holdings_a: &[FundHolding],
    name_b: &str,
    holdings_b: &[FundHolding],
) -> FundOverlap {
    if let Some(exact) = try_calculate_fund_overlap_exact(name_a, holdings_a, name_b, holdings_b) {
        return exact;
    }
    calculate_fund_overlap_legacy(name_a, holdings_a, name_b, holdings_b)
}

/// Attempts the exact fixed-scale kernel path for overlap analysis.
///
/// Returns `None` when any decimal weight is outside the exact fixed-scale
/// domain, intermediate arithmetic overflows, or the kernel capacity is
/// exceeded, in which case the wrapper falls back to the legacy decimal path.
fn try_calculate_fund_overlap_exact(
    name_a: &str,
    holdings_a: &[FundHolding],
    name_b: &str,
    holdings_b: &[FundHolding],
) -> Option<FundOverlap> {
    const WEIGHT_DECIMAL_SCALE: u32 = 4;

    if holdings_a.is_empty() || holdings_b.is_empty() {
        return Some(FundOverlap {
            fund_a: name_a.to_string(),
            fund_b: name_b.to_string(),
            overlap_percentage: Decimal::ZERO,
            common_stocks: Vec::new(),
        });
    }

    let mut first_display_by_key: BTreeMap<String, String> = BTreeMap::new();
    for holding in holdings_a.iter().chain(holdings_b.iter()) {
        if holding.weight <= Decimal::ZERO {
            continue;
        }
        let key = normalize_stock_name(&holding.name);
        if key.is_empty() {
            continue;
        }
        first_display_by_key
            .entry(key)
            .or_insert_with(|| holding.name.clone());
    }

    // Assign stock IDs in display-name order so kernel tie-breaking by ID
    // matches the legacy alphabetical display-name tie-break.
    let mut ordered: Vec<(String, String)> = first_display_by_key
        .into_iter()
        .map(|(key, display)| (display, key))
        .collect();
    ordered.sort();
    let mut id_by_key: BTreeMap<String, u32> = BTreeMap::new();
    let mut display_by_id: Vec<String> = Vec::with_capacity(ordered.len());
    for (index, (display, key)) in ordered.into_iter().enumerate() {
        let id = u32::try_from(index).ok()?;
        id_by_key.insert(key, id);
        display_by_id.push(display);
    }

    let entries_a = build_weight_entries(holdings_a, &id_by_key, WEIGHT_DECIMAL_SCALE)?;
    let entries_b = build_weight_entries(holdings_b, &id_by_key, WEIGHT_DECIMAL_SCALE)?;
    let capacity = entries_a.len().min(entries_b.len());
    let mut common_out = vec![OverlapEntry::EMPTY; capacity];
    let summary = weighted_overlap(&entries_a, &entries_b, &mut common_out).ok()?;
    let overlap_percentage =
        Decimal::try_from_i128_with_scale(summary.overlap, WEIGHT_DECIMAL_SCALE)
            .ok()?
            .normalize();

    let mut common_stocks = Vec::with_capacity(summary.common_count);
    for entry in common_out.iter().take(summary.common_count) {
        let display = display_by_id.get(entry.stock_id as usize)?.clone();
        let weight_a = Decimal::try_from_i128_with_scale(entry.weight_a, WEIGHT_DECIMAL_SCALE)
            .ok()?
            .normalize();
        let weight_b = Decimal::try_from_i128_with_scale(entry.weight_b, WEIGHT_DECIMAL_SCALE)
            .ok()?
            .normalize();
        common_stocks.push(CommonStock {
            name: display,
            weight_a,
            weight_b,
        });
    }

    Some(FundOverlap {
        fund_a: name_a.to_string(),
        fund_b: name_b.to_string(),
        overlap_percentage,
        common_stocks,
    })
}

fn build_weight_entries(
    holdings: &[FundHolding],
    id_by_key: &BTreeMap<String, u32>,
    decimal_scale: u32,
) -> Option<Vec<WeightEntry>> {
    let mut entries = Vec::with_capacity(holdings.len());
    for holding in holdings {
        if holding.weight <= Decimal::ZERO {
            continue;
        }
        let key = normalize_stock_name(&holding.name);
        if key.is_empty() {
            continue;
        }
        let stock_id = *id_by_key.get(&key)?;
        let weight = decimal_to_scaled(holding.weight, decimal_scale)?;
        entries.push(WeightEntry::new(stock_id, weight));
    }
    Some(entries)
}

/// Legacy decimal overlap implementation retained as out-of-domain fallback.
fn calculate_fund_overlap_legacy(
    name_a: &str,
    holdings_a: &[FundHolding],
    name_b: &str,
    holdings_b: &[FundHolding],
) -> FundOverlap {
    if holdings_a.is_empty() || holdings_b.is_empty() {
        return FundOverlap {
            fund_a: name_a.to_string(),
            fund_b: name_b.to_string(),
            overlap_percentage: Decimal::ZERO,
            common_stocks: Vec::new(),
        };
    }

    // Aggregate holdings by normalized key for Fund A
    let mut map_a: BTreeMap<String, (String, Decimal)> = BTreeMap::new();
    for h in holdings_a {
        if h.weight <= Decimal::ZERO {
            continue;
        }
        let key = normalize_stock_name(&h.name);
        if key.is_empty() {
            continue;
        }
        map_a
            .entry(key)
            .and_modify(|(_, w)| *w += h.weight)
            .or_insert_with(|| (h.name.clone(), h.weight));
    }

    // Aggregate holdings by normalized key for Fund B
    let mut map_b: BTreeMap<String, (String, Decimal)> = BTreeMap::new();
    for h in holdings_b {
        if h.weight <= Decimal::ZERO {
            continue;
        }
        let key = normalize_stock_name(&h.name);
        if key.is_empty() {
            continue;
        }
        map_b
            .entry(key)
            .and_modify(|(_, w)| *w += h.weight)
            .or_insert_with(|| (h.name.clone(), h.weight));
    }

    let mut overlap_percentage = Decimal::ZERO;
    let mut common_stocks = Vec::new();

    // Iterate through map_a in deterministic order
    for (key, (disp_a, weight_a)) in &map_a {
        if let Some((_, weight_b)) = map_b.get(key) {
            let common_weight = (*weight_a).min(*weight_b);
            overlap_percentage += common_weight;

            common_stocks.push(CommonStock {
                name: disp_a.clone(),
                weight_a: *weight_a,
                weight_b: *weight_b,
            });
        }
    }

    // Sort common stocks by maximum weight descending, breaking ties by name
    common_stocks.sort_by(|x, y| {
        let max_x = x.weight_a.max(x.weight_b);
        let max_y = y.weight_a.max(y.weight_b);
        max_y.cmp(&max_x).then_with(|| x.name.cmp(&y.name))
    });

    FundOverlap {
        fund_a: name_a.to_string(),
        fund_b: name_b.to_string(),
        overlap_percentage,
        common_stocks,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    #[test]
    fn test_normalize_stock_name() {
        assert_eq!(normalize_stock_name("HDFC Bank Ltd."), "HDFC BANK");
        assert_eq!(normalize_stock_name("HDFC Bank Limited"), "HDFC BANK");
        assert_eq!(normalize_stock_name("hdfc bank"), "HDFC BANK");
        assert_eq!(
            normalize_stock_name("Reliance Industries Limited"),
            "RELIANCE INDUSTRIES"
        );
        assert_eq!(
            normalize_stock_name("Reliance Industries Ltd."),
            "RELIANCE INDUSTRIES"
        );
        assert_eq!(
            normalize_stock_name("Tata Consultancy Services Corp."),
            "TATA CONSULTANCY SERVICES"
        );
        assert_eq!(normalize_stock_name("Infosys Ltd"), "INFOSYS");
        assert_eq!(
            normalize_stock_name("Larsen & Toubro Ltd."),
            "LARSEN TOUBRO"
        );
        assert_eq!(normalize_stock_name("ITC Limited"), "ITC");
        assert_eq!(normalize_stock_name("Ltd"), "LTD");
    }

    #[test]
    fn test_calculate_fund_overlap_symmetry_and_values() {
        let fund_a_holdings = vec![
            FundHolding::new("HDFC Bank Ltd.", dec("10.0")),
            FundHolding::new("Reliance Industries Ltd", dec("8.5")),
            FundHolding::new("Infosys Ltd", dec("7.0")),
            FundHolding::new("TCS Ltd", dec("5.0")),
        ];

        let fund_b_holdings = vec![
            FundHolding::new("HDFC Bank Limited", dec("6.0")), // min(10.0, 6.0) = 6.0
            FundHolding::new("Reliance Industries", dec("9.0")), // min(8.5, 9.0) = 8.5
            FundHolding::new("ICICI Bank Ltd", dec("8.0")),    // No match
            FundHolding::new("Infosys Limited", dec("7.0")),   // min(7.0, 7.0) = 7.0
        ];

        let overlap_ab =
            calculate_fund_overlap("Fund A", &fund_a_holdings, "Fund B", &fund_b_holdings);
        let overlap_ba =
            calculate_fund_overlap("Fund B", &fund_b_holdings, "Fund A", &fund_a_holdings);

        // Expected overlap: 6.0 + 8.5 + 7.0 = 21.5
        assert_eq!(overlap_ab.overlap_percentage, dec("21.5"));
        assert_eq!(overlap_ba.overlap_percentage, dec("21.5"));
        assert_eq!(overlap_ab.common_stocks.len(), 3);
        assert_eq!(overlap_ba.common_stocks.len(), 3);

        // Sorting: max(weightA, weightB)
        // Reliance: max(8.5, 9.0) = 9.0
        // Infosys: max(7.0, 7.0) = 7.0
        // HDFC: max(10.0, 6.0) = 10.0
        // Order: HDFC (10.0), Reliance (9.0), Infosys (7.0)
        assert_eq!(overlap_ab.common_stocks[0].name, "HDFC Bank Ltd.");
        assert_eq!(overlap_ab.common_stocks[1].name, "Reliance Industries Ltd");
        assert_eq!(overlap_ab.common_stocks[2].name, "Infosys Ltd");
    }

    #[test]
    fn test_self_overlap_equals_sum_of_weights() {
        let holdings = vec![
            FundHolding::new("Stock 1", dec("25.0")),
            FundHolding::new("Stock 2", dec("35.0")),
            FundHolding::new("Stock 3", dec("40.0")),
        ];

        let overlap = calculate_fund_overlap("Alpha", &holdings, "Alpha", &holdings);
        assert_eq!(overlap.overlap_percentage, dec("100.0"));
    }

    #[test]
    fn legacy_overlap_fallback_and_skip_branches() {
        let only_symbols = vec![FundHolding::new("***", dec("10"))];
        let empty = calculate_fund_overlap("A", &only_symbols, "B", &only_symbols);
        assert_eq!(empty.overlap_percentage, Decimal::ZERO);

        let high_scale_a = vec![
            FundHolding::new("HDFC Bank Ltd", dec("10.12345")),
            FundHolding::new("Zero Weight", dec("0")),
            FundHolding::new("***", dec("5")),
        ];
        let high_scale_b = vec![
            FundHolding::new("HDFC Bank Limited", dec("8.54321")),
            FundHolding::new("Reliance Ltd", dec("4.11111")),
        ];
        let overlap = calculate_fund_overlap("A", &high_scale_a, "B", &high_scale_b);
        assert_eq!(overlap.overlap_percentage, dec("8.54321"));
        assert_eq!(overlap.common_stocks.len(), 1);

        let empty_legacy = calculate_fund_overlap_legacy("A", &[], "B", &high_scale_b);
        assert_eq!(empty_legacy.overlap_percentage, Decimal::ZERO);

        let legacy = calculate_fund_overlap_legacy(
            "A",
            &[
                FundHolding::new("HDFC Bank", dec("0")),
                FundHolding::new("***", dec("5")),
                FundHolding::new("HDFC Bank Ltd", dec("10")),
                FundHolding::new("HDFC Bank Limited", dec("2")),
            ],
            "B",
            &[
                FundHolding::new("HDFC Bank", dec("0")),
                FundHolding::new("***", dec("1")),
                FundHolding::new("HDFC Bank Ltd", dec("5")),
            ],
        );
        assert_eq!(legacy.common_stocks.len(), 1);
        assert_eq!(legacy.overlap_percentage, dec("5"));
    }
}

#[cfg(test)]
mod conformance_proptests_overlap {
    use super::*;
    use proptest::prelude::*;

    const NAMES: &[&str] = &[
        "HDFC Bank Ltd.",
        "HDFC Bank Limited",
        "Infosys Ltd",
        "Reliance Industries Ltd",
        "V-Guard Industries Ltd.",
    ];

    fn money(value: i64) -> Decimal {
        Decimal::from_i128_with_scale(i128::from(value), 2)
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

        /// Exact overlap agrees with the legacy decimal path whenever in domain.
        #[test]
        fn proptest_conformance_fund_overlap(
            a0 in 0_i64..10_000,
            a1 in 0_i64..10_000,
            b0 in 0_i64..10_000,
            b1 in 0_i64..10_000,
            name_a0 in 0_u8..5,
            name_a1 in 0_u8..5,
            name_b0 in 0_u8..5,
            name_b1 in 0_u8..5,
        ) {
            let holdings_a = vec![
                FundHolding::new(NAMES[usize::from(name_a0)], money(a0)),
                FundHolding::new(NAMES[usize::from(name_a1)], money(a1)),
            ];
            let holdings_b = vec![
                FundHolding::new(NAMES[usize::from(name_b0)], money(b0)),
                FundHolding::new(NAMES[usize::from(name_b1)], money(b1)),
            ];
            let exact = try_calculate_fund_overlap_exact("Fund A", &holdings_a, "Fund B", &holdings_b);
            prop_assume!(exact.is_some());
            prop_assert_eq!(
                exact.unwrap(),
                calculate_fund_overlap_legacy("Fund A", &holdings_a, "Fund B", &holdings_b)
            );
        }
    }
}
