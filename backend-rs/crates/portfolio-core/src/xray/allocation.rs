//! Market capitalization and asset allocation breakdown structures and calculators.
//!
//! Provides portfolio asset exposure and market-cap distribution modeling:
//! - **Market Cap Breakdown**: Aggregates equity exposure across Large Cap, Mid Cap, and Small Cap.
//! - **Asset Allocation Breakdown**: Aggregates exposure across broad asset classes: Equity, Debt, Cash, and Alternatives.
//! - **Portfolio-Weighted Normalization**: Combines multiple funds or holdings weighted by their respective
//!   portfolio market values:
//!
//!   $$\text{Weight}_i = \frac{\text{Value}_i}{\sum_{j} \text{Value}_j}$$
//!   $$\text{Metric}_{\text{aggregated}} = \sum_{i} \text{Weight}_i \cdot \text{Metric}_i$$

use portfolio_exact::arithmetic::Rate as ExactRate;
use portfolio_exact::xray::{WeightedFourEntry, normalize_four, weighted_four};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::tax::{decimal_to_scaled, rate_to_decimal};

/// Common decimal scale for exact X-Ray allocation components and values.
const ALLOCATION_DECIMAL_SCALE: u32 = 4;

fn to_scaled_four(values: [Decimal; 4]) -> Option<[i128; 4]> {
    let mut scaled = [0_i128; 4];
    for (index, value) in values.into_iter().enumerate() {
        scaled[index] = decimal_to_scaled(value, ALLOCATION_DECIMAL_SCALE)?;
    }
    Some(scaled)
}

fn rates_to_decimals(rates: [ExactRate; 4]) -> Option<[Decimal; 4]> {
    let mut values = [Decimal::ZERO; 4];
    for (index, rate) in rates.into_iter().enumerate() {
        values[index] = rate_to_decimal(rate)?;
    }
    Some(values)
}

fn weighted_rates_to_decimals(rates: [ExactRate; 4]) -> Option<[Decimal; 4]> {
    let scale_factor = 10_i128
        .checked_pow(ALLOCATION_DECIMAL_SCALE)
        .and_then(|value| Decimal::try_from_i128_with_scale(value, 0).ok())?;
    let raw = rates_to_decimals(rates)?;
    let mut values = [Decimal::ZERO; 4];
    for (index, value) in raw.into_iter().enumerate() {
        values[index] = value / scale_factor;
    }
    Some(values)
}

fn try_normalize_four_exact(components: [Decimal; 4]) -> Option<[Decimal; 4]> {
    let total = components
        .iter()
        .copied()
        .fold(Decimal::ZERO, |acc, value| acc + value);
    if !total.is_zero() {
        // Only delegate when the legacy per-component factor is exact in
        // decimal, preserving bit-for-bit results for non-terminating ratios.
        let factor = Decimal::from(100) / total;
        if factor.checked_mul(total) != Some(Decimal::from(100)) {
            return None;
        }
    }
    let scaled = to_scaled_four(components)?;
    let rates = normalize_four(scaled).ok()?;
    rates_to_decimals(rates)
}

/// Market capitalization breakdown across large, mid, and small cap equities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MarketCapBreakdown {
    /// Large-cap equity exposure percentage (top 100 market-cap companies).
    pub large_cap: Decimal,
    /// Mid-cap equity exposure percentage (101st to 250th market-cap companies).
    pub mid_cap: Decimal,
    /// Small-cap equity exposure percentage (251st and beyond market-cap companies).
    pub small_cap: Decimal,
}

impl MarketCapBreakdown {
    /// Constructs a new [`MarketCapBreakdown`].
    pub fn new(large_cap: Decimal, mid_cap: Decimal, small_cap: Decimal) -> Self {
        Self {
            large_cap,
            mid_cap,
            small_cap,
        }
    }

    /// Constructs a zeroed [`MarketCapBreakdown`].
    pub fn zero() -> Self {
        Self::default()
    }

    /// Calculates the sum of large, mid, and small cap exposure percentages.
    pub fn total(&self) -> Decimal {
        self.large_cap + self.mid_cap + self.small_cap
    }

    /// Normalizes components proportionally to sum exactly to 100%.
    ///
    /// If total exposure is zero, returns [`MarketCapBreakdown::zero`].
    pub fn normalize(&self) -> Self {
        if let Some([large_cap, mid_cap, small_cap, _]) =
            try_normalize_four_exact([self.large_cap, self.mid_cap, self.small_cap, Decimal::ZERO])
        {
            return Self {
                large_cap,
                mid_cap,
                small_cap,
            };
        }
        self.normalize_legacy()
    }

    fn normalize_legacy(&self) -> Self {
        let total = self.total();
        if total.is_zero() {
            return Self::zero();
        }
        let factor = Decimal::from(100) / total;
        Self {
            large_cap: self.large_cap * factor,
            mid_cap: self.mid_cap * factor,
            small_cap: self.small_cap * factor,
        }
    }
}

/// Asset allocation breakdown across broad asset classes (Equity, Debt, Cash, Alternatives).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct AssetAllocationBreakdown {
    /// Exposure percentage in equity instruments.
    pub equity: Decimal,
    /// Exposure percentage in fixed income and debt securities.
    pub debt: Decimal,
    /// Exposure percentage in cash, liquid equivalents, and net current assets.
    pub cash: Decimal,
    /// Exposure percentage in alternatives (Gold, Silver, REITs, InvITs, commodities).
    pub alternatives: Decimal,
}

impl AssetAllocationBreakdown {
    /// Constructs a new [`AssetAllocationBreakdown`].
    pub fn new(equity: Decimal, debt: Decimal, cash: Decimal, alternatives: Decimal) -> Self {
        Self {
            equity,
            debt,
            cash,
            alternatives,
        }
    }

    /// Constructs a zeroed [`AssetAllocationBreakdown`].
    pub fn zero() -> Self {
        Self::default()
    }

    /// Calculates the sum of all broad asset class percentage allocations.
    pub fn total(&self) -> Decimal {
        self.equity + self.debt + self.cash + self.alternatives
    }

    /// Normalizes components proportionally to sum exactly to 100%.
    ///
    /// If total exposure is zero, returns [`AssetAllocationBreakdown::zero`].
    pub fn normalize(&self) -> Self {
        if let Some([equity, debt, cash, alternatives]) =
            try_normalize_four_exact([self.equity, self.debt, self.cash, self.alternatives])
        {
            return Self {
                equity,
                debt,
                cash,
                alternatives,
            };
        }
        self.normalize_legacy()
    }

    fn normalize_legacy(&self) -> Self {
        let total = self.total();
        if total.is_zero() {
            return Self::zero();
        }
        let factor = Decimal::from(100) / total;
        Self {
            equity: self.equity * factor,
            debt: self.debt * factor,
            cash: self.cash * factor,
            alternatives: self.alternatives * factor,
        }
    }
}

/// Aggregates multiple fund market cap breakdowns weighted by portfolio value.
///
/// Each tuple is `(portfolio_value, breakdown)`.
///
/// If total value is zero or non-positive, returns [`MarketCapBreakdown::zero`].
pub fn aggregate_market_cap(funds: &[(Decimal, MarketCapBreakdown)]) -> MarketCapBreakdown {
    if let Some(exact) = try_aggregate_market_cap_exact(funds) {
        return exact;
    }
    aggregate_market_cap_legacy(funds)
}

fn try_aggregate_market_cap_exact(
    funds: &[(Decimal, MarketCapBreakdown)],
) -> Option<MarketCapBreakdown> {
    let total_value: Decimal = funds.iter().map(|(val, _)| (*val).max(Decimal::ZERO)).sum();
    if total_value <= Decimal::ZERO {
        return Some(MarketCapBreakdown::zero());
    }

    let mut entries = Vec::with_capacity(funds.len());
    for (val, breakdown) in funds {
        let v = (*val).max(Decimal::ZERO);
        if v.is_zero() {
            continue;
        }
        let weight = v / total_value;
        if weight.checked_mul(total_value) != Some(v) {
            return None;
        }
        let scaled_value = decimal_to_scaled(v, ALLOCATION_DECIMAL_SCALE)?;
        let components = to_scaled_four([
            breakdown.large_cap,
            breakdown.mid_cap,
            breakdown.small_cap,
            Decimal::ZERO,
        ])?;
        entries.push(WeightedFourEntry {
            value: scaled_value,
            components,
        });
    }
    let rates = weighted_four(&entries).ok()?;
    let [large_cap, mid_cap, small_cap, _] = weighted_rates_to_decimals(rates)?;
    Some(MarketCapBreakdown {
        large_cap,
        mid_cap,
        small_cap,
    })
}

fn aggregate_market_cap_legacy(funds: &[(Decimal, MarketCapBreakdown)]) -> MarketCapBreakdown {
    let total_value: Decimal = funds.iter().map(|(val, _)| (*val).max(Decimal::ZERO)).sum();

    if total_value <= Decimal::ZERO {
        return MarketCapBreakdown::zero();
    }

    let mut large_weighted = Decimal::ZERO;
    let mut mid_weighted = Decimal::ZERO;
    let mut small_weighted = Decimal::ZERO;

    for (val, breakdown) in funds {
        let v = (*val).max(Decimal::ZERO);
        if v.is_zero() {
            continue;
        }
        let weight = v / total_value;
        large_weighted += breakdown.large_cap * weight;
        mid_weighted += breakdown.mid_cap * weight;
        small_weighted += breakdown.small_cap * weight;
    }

    MarketCapBreakdown {
        large_cap: large_weighted,
        mid_cap: mid_weighted,
        small_cap: small_weighted,
    }
}

/// Aggregates multiple fund asset allocation breakdowns weighted by portfolio value.
///
/// Each tuple is `(portfolio_value, breakdown)`.
///
/// If total value is zero or non-positive, returns [`AssetAllocationBreakdown::zero`].
pub fn aggregate_asset_allocation(
    funds: &[(Decimal, AssetAllocationBreakdown)],
) -> AssetAllocationBreakdown {
    if let Some(exact) = try_aggregate_asset_allocation_exact(funds) {
        return exact;
    }
    aggregate_asset_allocation_legacy(funds)
}

fn try_aggregate_asset_allocation_exact(
    funds: &[(Decimal, AssetAllocationBreakdown)],
) -> Option<AssetAllocationBreakdown> {
    let total_value: Decimal = funds.iter().map(|(val, _)| (*val).max(Decimal::ZERO)).sum();
    if total_value <= Decimal::ZERO {
        return Some(AssetAllocationBreakdown::zero());
    }

    let mut entries = Vec::with_capacity(funds.len());
    for (val, breakdown) in funds {
        let v = (*val).max(Decimal::ZERO);
        if v.is_zero() {
            continue;
        }
        let weight = v / total_value;
        if weight.checked_mul(total_value) != Some(v) {
            return None;
        }
        let scaled_value = decimal_to_scaled(v, ALLOCATION_DECIMAL_SCALE)?;
        let components = to_scaled_four([
            breakdown.equity,
            breakdown.debt,
            breakdown.cash,
            breakdown.alternatives,
        ])?;
        entries.push(WeightedFourEntry {
            value: scaled_value,
            components,
        });
    }
    let rates = weighted_four(&entries).ok()?;
    let [equity, debt, cash, alternatives] = weighted_rates_to_decimals(rates)?;
    Some(AssetAllocationBreakdown {
        equity,
        debt,
        cash,
        alternatives,
    })
}

fn aggregate_asset_allocation_legacy(
    funds: &[(Decimal, AssetAllocationBreakdown)],
) -> AssetAllocationBreakdown {
    let total_value: Decimal = funds.iter().map(|(val, _)| (*val).max(Decimal::ZERO)).sum();

    if total_value <= Decimal::ZERO {
        return AssetAllocationBreakdown::zero();
    }

    let mut equity_weighted = Decimal::ZERO;
    let mut debt_weighted = Decimal::ZERO;
    let mut cash_weighted = Decimal::ZERO;
    let mut alt_weighted = Decimal::ZERO;

    for (val, breakdown) in funds {
        let v = (*val).max(Decimal::ZERO);
        if v.is_zero() {
            continue;
        }
        let weight = v / total_value;
        equity_weighted += breakdown.equity * weight;
        debt_weighted += breakdown.debt * weight;
        cash_weighted += breakdown.cash * weight;
        alt_weighted += breakdown.alternatives * weight;
    }

    AssetAllocationBreakdown {
        equity: equity_weighted,
        debt: debt_weighted,
        cash: cash_weighted,
        alternatives: alt_weighted,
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
    fn test_market_cap_breakdown_totals_and_normalization() {
        let mc = MarketCapBreakdown::new(dec("70"), dec("20"), dec("10"));
        assert_eq!(mc.total(), dec("100"));

        let unnormalized = MarketCapBreakdown::new(dec("35"), dec("10"), dec("5"));
        let norm = unnormalized.normalize();
        assert_eq!(norm.total(), dec("100"));
        assert_eq!(norm.large_cap, dec("70"));
        assert_eq!(norm.mid_cap, dec("20"));
        assert_eq!(norm.small_cap, dec("10"));
    }

    #[test]
    fn test_asset_allocation_breakdown_aggregation() {
        let fund1 = (
            dec("100000"),
            AssetAllocationBreakdown::new(dec("100"), dec("0"), dec("0"), dec("0")),
        );
        let fund2 = (
            dec("100000"),
            AssetAllocationBreakdown::new(dec("0"), dec("80"), dec("20"), dec("0")),
        );

        let aggregated = aggregate_asset_allocation(&[fund1, fund2]);
        assert_eq!(aggregated.equity, dec("50"));
        assert_eq!(aggregated.debt, dec("40"));
        assert_eq!(aggregated.cash, dec("10"));
        assert_eq!(aggregated.alternatives, dec("0"));
        assert_eq!(aggregated.total(), dec("100"));
    }

    #[test]
    fn test_serde_defaults_for_missing_fields() {
        let json_mc = r#"{"largeCap": "75"}"#;
        let mc: MarketCapBreakdown = serde_json::from_str(json_mc).unwrap();
        assert_eq!(mc.large_cap, dec("75"));
        assert_eq!(mc.mid_cap, dec("0"));
        assert_eq!(mc.small_cap, dec("0"));

        let json_aa = r#"{"equity": "60", "debt": "40"}"#;
        let aa: AssetAllocationBreakdown = serde_json::from_str(json_aa).unwrap();
        assert_eq!(aa.equity, dec("60"));
        assert_eq!(aa.debt, dec("40"));
        assert_eq!(aa.cash, dec("0"));
        assert_eq!(aa.alternatives, dec("0"));
    }

    #[test]
    fn test_zero_and_empty_aggregations() {
        assert_eq!(MarketCapBreakdown::zero().total(), Decimal::ZERO);
        assert_eq!(
            MarketCapBreakdown::zero().normalize().total(),
            Decimal::ZERO
        );
        assert_eq!(AssetAllocationBreakdown::zero().total(), Decimal::ZERO);
        assert_eq!(
            AssetAllocationBreakdown::zero().normalize().total(),
            Decimal::ZERO
        );

        let empty_mc = aggregate_market_cap(&[]);
        assert_eq!(empty_mc, MarketCapBreakdown::zero());

        let zero_mc = aggregate_market_cap(&[(
            dec("-100"),
            MarketCapBreakdown::new(dec("50"), dec("30"), dec("20")),
        )]);
        assert_eq!(zero_mc, MarketCapBreakdown::zero());

        let normal_mc = aggregate_market_cap(&[
            (
                dec("100"),
                MarketCapBreakdown::new(dec("60"), dec("30"), dec("10")),
            ),
            (
                dec("0"),
                MarketCapBreakdown::new(dec("10"), dec("10"), dec("80")),
            ),
            (
                dec("100"),
                MarketCapBreakdown::new(dec("40"), dec("30"), dec("30")),
            ),
        ]);
        assert_eq!(normal_mc.large_cap, dec("50"));
        assert_eq!(normal_mc.mid_cap, dec("30"));
        assert_eq!(normal_mc.small_cap, dec("20"));

        let empty_aa = aggregate_asset_allocation(&[]);
        assert_eq!(empty_aa, AssetAllocationBreakdown::zero());

        let zero_aa = aggregate_asset_allocation(&[(
            dec("0"),
            AssetAllocationBreakdown::new(dec("50"), dec("30"), dec("10"), dec("10")),
        )]);
        assert_eq!(zero_aa, AssetAllocationBreakdown::zero());

        let aa_with_zero_lot = aggregate_asset_allocation(&[
            (
                dec("100"),
                AssetAllocationBreakdown::new(dec("80"), dec("10"), dec("5"), dec("5")),
            ),
            (
                dec("0"),
                AssetAllocationBreakdown::new(dec("10"), dec("10"), dec("10"), dec("70")),
            ),
            (
                dec("100"),
                AssetAllocationBreakdown::new(dec("60"), dec("20"), dec("15"), dec("5")),
            ),
        ]);
        assert_eq!(aa_with_zero_lot.equity, dec("70"));
        assert_eq!(aa_with_zero_lot.debt, dec("15"));
        assert_eq!(aa_with_zero_lot.cash, dec("10"));
        assert_eq!(aa_with_zero_lot.alternatives, dec("5"));
    }

    #[test]
    fn legacy_normalization_and_aggregation_fallbacks() {
        let mc = MarketCapBreakdown::new(dec("1"), dec("1"), dec("1"));
        let normalized = mc.normalize();
        assert!(normalized.large_cap > dec("33"));
        assert_eq!(
            MarketCapBreakdown::zero().normalize(),
            MarketCapBreakdown::zero()
        );

        let aa = AssetAllocationBreakdown::new(dec("1"), dec("1"), dec("1"), dec("1"));
        let normalized_aa = aa.normalize();
        assert!(normalized_aa.equity > dec("24"));
        assert_eq!(
            AssetAllocationBreakdown::zero().normalize(),
            AssetAllocationBreakdown::zero()
        );

        let funds = vec![
            (
                dec("1"),
                MarketCapBreakdown::new(dec("1"), dec("2"), dec("3")),
            ),
            (
                dec("2"),
                MarketCapBreakdown::new(dec("4"), dec("5"), dec("6")),
            ),
        ];
        assert!(aggregate_market_cap(&funds).total() > Decimal::ZERO);
        assert_eq!(
            aggregate_market_cap_legacy(&[(
                dec("0"),
                MarketCapBreakdown::new(dec("1"), dec("1"), dec("1"))
            )]),
            MarketCapBreakdown::zero()
        );
        let legacy_mc = aggregate_market_cap_legacy(&[
            (
                dec("100"),
                MarketCapBreakdown::new(dec("60"), dec("30"), dec("10")),
            ),
            (
                dec("0"),
                MarketCapBreakdown::new(dec("1"), dec("1"), dec("1")),
            ),
        ]);
        assert_eq!(legacy_mc.large_cap, dec("60"));

        let aa_funds = vec![
            (
                dec("1"),
                AssetAllocationBreakdown::new(dec("1"), dec("2"), dec("3"), dec("4")),
            ),
            (
                dec("2"),
                AssetAllocationBreakdown::new(dec("5"), dec("6"), dec("7"), dec("8")),
            ),
        ];
        assert!(aggregate_asset_allocation(&aa_funds).total() > Decimal::ZERO);
        assert_eq!(
            aggregate_asset_allocation_legacy(&[(
                dec("0"),
                AssetAllocationBreakdown::new(dec("1"), dec("1"), dec("1"), dec("1"))
            )]),
            AssetAllocationBreakdown::zero()
        );
        let legacy_aa = aggregate_asset_allocation_legacy(&[
            (
                dec("100"),
                AssetAllocationBreakdown::new(dec("60"), dec("20"), dec("15"), dec("5")),
            ),
            (
                dec("0"),
                AssetAllocationBreakdown::new(dec("1"), dec("1"), dec("1"), dec("1")),
            ),
        ]);
        assert_eq!(legacy_aa.equity, dec("60"));
    }
}

#[cfg(test)]
mod conformance_proptests {
    use super::*;
    use proptest::prelude::*;

    fn money(value: i64) -> Decimal {
        Decimal::from_i128_with_scale(i128::from(value), 2)
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

        /// Exact market-cap aggregation agrees with the legacy path in domain.
        #[test]
        fn proptest_conformance_market_cap(
            base_value in 1_i64..100_000,
            exponent in 1_u32..10,
            large in 0_i64..10_000,
            mid in 0_i64..10_000,
            small in 0_i64..10_000,
        ) {
            // value_a + value_b is a power-of-two multiple of value_a, so both
            // Decimal weights are exact and the exact path is in domain.
            let value_a = base_value;
            let value_b = base_value * ((1_i64 << exponent) - 1);
            let funds = [
                (money(value_a), MarketCapBreakdown::new(money(large), money(mid), money(small))),
                (money(value_b), MarketCapBreakdown::new(money(small), money(large), money(mid))),
            ];
            let exact = try_aggregate_market_cap_exact(&funds);
            prop_assume!(exact.is_some());
            prop_assert_eq!(exact.unwrap(), aggregate_market_cap_legacy(&funds));
        }

        /// Exact asset-allocation aggregation agrees with the legacy path in domain.
        #[test]
        fn proptest_conformance_asset_allocation(
            base_value in 1_i64..100_000,
            exponent in 1_u32..10,
            equity in 0_i64..10_000,
            debt in 0_i64..10_000,
            cash in 0_i64..10_000,
            alternatives in 0_i64..10_000,
        ) {
            let value_a = base_value;
            let value_b = base_value * ((1_i64 << exponent) - 1);
            let funds = [
                (money(value_a), AssetAllocationBreakdown::new(money(equity), money(debt), money(cash), money(alternatives))),
                (money(value_b), AssetAllocationBreakdown::new(money(cash), money(equity), money(debt), money(alternatives))),
            ];
            let exact = try_aggregate_asset_allocation_exact(&funds);
            prop_assume!(exact.is_some());
            prop_assert_eq!(exact.unwrap(), aggregate_asset_allocation_legacy(&funds));
        }
    }
}

#[cfg(test)]
mod conformance_proptests_normalize {
    use super::*;
    use proptest::prelude::*;

    fn money(value: i64) -> Decimal {
        Decimal::from_i128_with_scale(i128::from(value), 2)
    }

    const TOTALS: &[i64] = &[10, 20, 25, 40, 50, 80, 100, 125, 200, 250, 500, 1_000];

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

        /// Exact four-way normalization agrees with the legacy market-cap path.
        /// Totals come from a table whose `100 / total` is an exact decimal, so
        /// the exact path is always in domain.
        #[test]
        fn proptest_conformance_normalize_four(
            total_index in 0_usize..TOTALS.len(),
            large in 0_i64..1_000,
            mid in 0_i64..1_000,
        ) {
            let total = TOTALS[total_index];
            let large = large % (total + 1);
            let mid = mid % (total - large + 1);
            let small = total - large - mid;
            let breakdown = MarketCapBreakdown::new(money(large), money(mid), money(small));
            let exact = try_normalize_four_exact([
                breakdown.large_cap,
                breakdown.mid_cap,
                breakdown.small_cap,
                Decimal::ZERO,
            ]);
            prop_assume!(exact.is_some());
            let legacy = breakdown.normalize_legacy();
            prop_assert_eq!(
                exact.unwrap(),
                [legacy.large_cap, legacy.mid_cap, legacy.small_cap, Decimal::ZERO]
            );
        }
    }
}
