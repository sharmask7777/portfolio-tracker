//! Exact X-Ray overlap, basis-point allocation, allocation normalization, and
//! security-catalog decision kernels.
//!
//! All weights and allocations use checked `i128` arithmetic with no
//! allocation, decimal arithmetic, or I/O. Production adapters normalize
//! strings, map holdings to deterministic stock identifiers, convert decimal
//! values into fixed-scale integers, and fall back to the legacy decimal path
//! only when conversion or a checked operation is out of domain.

use crate::arithmetic::{KernelError, Rate};

/// Fixed scale for portfolio weights: `1.0%` is `10_000`.
pub const WEIGHT_SCALE: i128 = 10_000;

/// Maximum number of raw entries accepted by overlap kernels.
pub const MAX_OVERLAP_ENTRIES: usize = 64;

/// Maximum number of weight entries accepted by the basis-point allocator.
pub const MAX_BASIS_POINT_WEIGHTS: usize = 64;

/// A stock identifier paired with a non-negative scaled portfolio weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WeightEntry {
    /// Caller-assigned deterministic identifier for a normalized stock name.
    pub stock_id: u32,
    /// Portfolio weight scaled by [`WEIGHT_SCALE`].
    pub weight: i128,
}

impl WeightEntry {
    /// Empty placeholder used to initialize fixed-capacity kernel buffers.
    pub const EMPTY: Self = Self {
        stock_id: 0,
        weight: 0,
    };

    /// Constructs a weighted stock entry.
    #[must_use]
    pub const fn new(stock_id: u32, weight: i128) -> Self {
        Self { stock_id, weight }
    }
}

/// One common stock emitted by [`weighted_overlap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OverlapEntry {
    /// Deterministic identifier of the common stock.
    pub stock_id: u32,
    /// Aggregated weight in the first fund, scaled by [`WEIGHT_SCALE`].
    pub weight_a: i128,
    /// Aggregated weight in the second fund, scaled by [`WEIGHT_SCALE`].
    pub weight_b: i128,
}

impl OverlapEntry {
    /// Empty placeholder used to initialize fixed-capacity kernel buffers.
    pub const EMPTY: Self = Self {
        stock_id: 0,
        weight_a: 0,
        weight_b: 0,
    };
}

/// Summary result of [`weighted_overlap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlapSummary {
    /// Sum of `min(weight_a, weight_b)` across common stocks.
    pub overlap: i128,
    /// Number of entries written to the caller's common-stock buffer.
    pub common_count: usize,
}

/// Aggregates duplicate stock identifiers and ignores non-positive weights.
fn aggregate_entries(
    entries: &[WeightEntry],
    out: &mut [WeightEntry; MAX_OVERLAP_ENTRIES],
) -> Result<usize, KernelError> {
    if entries.len() > MAX_OVERLAP_ENTRIES {
        return Err(KernelError::OutOfDomain);
    }
    let mut count = 0_usize;
    for entry in entries {
        if entry.weight <= 0 {
            continue;
        }
        if let Some(index) = out[..count]
            .iter()
            .position(|existing| existing.stock_id == entry.stock_id)
        {
            out[index].weight = out[index]
                .weight
                .checked_add(entry.weight)
                .ok_or(KernelError::Overflow)?;
        } else {
            if count >= MAX_OVERLAP_ENTRIES {
                return Err(KernelError::OutOfDomain);
            }
            out[count] = *entry;
            count += 1;
        }
    }
    Ok(count)
}

fn common_comes_before(left: &OverlapEntry, right: &OverlapEntry) -> bool {
    let left_max = left.weight_a.max(left.weight_b);
    let right_max = right.weight_a.max(right.weight_b);
    left_max > right_max || (left_max == right_max && left.stock_id < right.stock_id)
}

fn sort_common_entries(entries: &mut [OverlapEntry]) {
    for index in 1..entries.len() {
        let mut cursor = index;
        while cursor > 0 && common_comes_before(&entries[cursor], &entries[cursor - 1]) {
            entries.swap(cursor, cursor - 1);
            cursor -= 1;
        }
    }
}

/// Computes weighted fund overlap and common-stock ordering.
///
/// Overlap is `sum(min(weight_a, weight_b))` over normalized stock identifiers.
/// Duplicate identifiers are aggregated using checked arithmetic and
/// non-positive weights are ignored, matching the legacy production semantics.
/// Common stocks are written to `common_out` ordered by
/// `max(weight_a, weight_b)` descending and `stock_id` ascending.
///
/// # Errors
///
/// - [`KernelError::OutOfDomain`] when input or output capacities exceed the
///   fixed kernel buffers.
/// - [`KernelError::Overflow`] when checked aggregation or overlap summation
///   overflows `i128`.
pub fn weighted_overlap(
    entries_a: &[WeightEntry],
    entries_b: &[WeightEntry],
    common_out: &mut [OverlapEntry],
) -> Result<OverlapSummary, KernelError> {
    let mut aggregated_a = [WeightEntry::EMPTY; MAX_OVERLAP_ENTRIES];
    let mut aggregated_b = [WeightEntry::EMPTY; MAX_OVERLAP_ENTRIES];
    let count_a = aggregate_entries(entries_a, &mut aggregated_a)?;
    let count_b = aggregate_entries(entries_b, &mut aggregated_b)?;

    let mut overlap = 0_i128;
    let mut written = 0_usize;
    for left in &aggregated_a[..count_a] {
        let matched = aggregated_b[..count_b]
            .iter()
            .find(|right| right.stock_id == left.stock_id)
            .copied();
        if let Some(right) = matched {
            overlap = overlap
                .checked_add(left.weight.min(right.weight))
                .ok_or(KernelError::Overflow)?;
            if written >= common_out.len() {
                return Err(KernelError::OutOfDomain);
            }
            common_out[written] = OverlapEntry {
                stock_id: left.stock_id,
                weight_a: left.weight,
                weight_b: right.weight,
            };
            written += 1;
        }
    }

    sort_common_entries(&mut common_out[..written]);
    Ok(OverlapSummary {
        overlap,
        common_count: written,
    })
}

/// Per-pass catalog match indices in production resolver precedence order.
///
/// The wrapper performs string normalization and computes the first matching
/// catalog index for each pass. This helper only selects the winning index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CatalogCandidates {
    /// First catalog index matching the ISIN.
    pub isin: Option<usize>,
    /// First catalog index matching the ticker symbol.
    pub symbol: Option<usize>,
    /// First catalog index matching the exact company name.
    pub exact_name: Option<usize>,
    /// First catalog index matching the normalized company name.
    pub normalized_name: Option<usize>,
    /// First catalog index matching a symbol token in the input.
    pub symbol_word: Option<usize>,
    /// First catalog index matching canonical name tokens.
    pub name_token: Option<usize>,
}

/// Selects the catalog entry index using resolver precedence:
/// ISIN, symbol, exact name, normalized name, symbol word, then name tokens.
#[must_use]
pub const fn resolve_catalog_entry(candidates: CatalogCandidates) -> Option<usize> {
    if let Some(index) = candidates.isin {
        return Some(index);
    }
    if let Some(index) = candidates.symbol {
        return Some(index);
    }
    if let Some(index) = candidates.exact_name {
        return Some(index);
    }
    if let Some(index) = candidates.normalized_name {
        return Some(index);
    }
    if let Some(index) = candidates.symbol_word {
        return Some(index);
    }
    candidates.name_token
}

/// Distributes `total_bps` across integer `weights` using the Hare-Niemeyer
/// largest-remainder method.
///
/// Floors are computed with exact integer division. Remaining basis points are
/// assigned one at a time to the largest remainder, breaking ties by ascending
/// weight index. The output sum matches `total_bps` whenever positive weights
/// and a positive total are supplied, mirroring the production allocator.
///
/// # Errors
///
/// - [`KernelError::OutOfDomain`] when `weights.len()` exceeds
///   [`MAX_BASIS_POINT_WEIGHTS`], `out` is shorter than `weights`, or a floor
///   exceeds `i64`.
/// - [`KernelError::Overflow`] when checked sum, multiplication, or allocation
///   arithmetic overflows.
pub fn distribute_basis_points(
    weights: &[i128],
    total_bps: i64,
    out: &mut [i64],
) -> Result<(), KernelError> {
    if out.len() < weights.len() || weights.len() > MAX_BASIS_POINT_WEIGHTS {
        return Err(KernelError::OutOfDomain);
    }
    for slot in out.iter_mut().take(weights.len()) {
        *slot = 0;
    }
    if weights.is_empty() || total_bps <= 0 {
        return Ok(());
    }

    let mut sum = 0_i128;
    for &weight in weights {
        sum = sum.checked_add(weight).ok_or(KernelError::Overflow)?;
    }
    if sum <= 0 {
        return Ok(());
    }

    let total = i128::from(total_bps);
    let mut remainders = [0_i128; MAX_BASIS_POINT_WEIGHTS];
    let mut used = [false; MAX_BASIS_POINT_WEIGHTS];
    let mut allocated = 0_i64;

    for (index, &weight) in weights.iter().enumerate() {
        let numerator = weight.checked_mul(total).ok_or(KernelError::Overflow)?;
        let floor_raw = numerator.div_euclid(sum);
        let floor_val = if floor_raw < 0 { 0 } else { floor_raw };
        let floor_i64 = i64::try_from(floor_val).map_err(|_| KernelError::OutOfDomain)?;
        let floor_times_sum = floor_val.checked_mul(sum).ok_or(KernelError::Overflow)?;
        remainders[index] = numerator
            .checked_sub(floor_times_sum)
            .ok_or(KernelError::Overflow)?;
        out[index] = floor_i64;
        allocated = allocated
            .checked_add(floor_i64)
            .ok_or(KernelError::Overflow)?;
    }

    let mut remaining = total_bps
        .checked_sub(allocated)
        .ok_or(KernelError::Overflow)?;
    while remaining > 0 {
        let mut best: Option<usize> = None;
        for index in 0..weights.len() {
            if used[index] {
                continue;
            }
            match best {
                None => best = Some(index),
                Some(current) => {
                    if remainders[index] > remainders[current] {
                        best = Some(index);
                    }
                }
            }
        }
        let Some(index) = best else {
            break;
        };
        used[index] = true;
        out[index] = out[index].checked_add(1).ok_or(KernelError::Overflow)?;
        remaining = remaining.checked_sub(1).ok_or(KernelError::Overflow)?;
    }
    Ok(())
}

fn gcd_nonnegative(mut left: i128, mut right: i128) -> i128 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left
}

fn reduced_rate(numerator: i128, denominator: i128) -> Result<Rate, KernelError> {
    if denominator == 0 {
        return Err(KernelError::DivisionByZero);
    }
    let (signed_numerator, positive_denominator) = if denominator < 0 {
        (
            numerator.checked_neg().ok_or(KernelError::Overflow)?,
            denominator.checked_neg().ok_or(KernelError::Overflow)?,
        )
    } else {
        (numerator, denominator)
    };
    if signed_numerator == 0 {
        return Ok(Rate {
            numerator: 0,
            denominator: 1,
        });
    }
    let magnitude = signed_numerator
        .checked_abs()
        .ok_or(KernelError::Overflow)?;
    let divisor = gcd_nonnegative(magnitude, positive_denominator);
    Ok(Rate {
        numerator: signed_numerator / divisor,
        denominator: positive_denominator / divisor,
    })
}

/// Normalizes four allocation components proportionally to sum to 100%.
///
/// Returns exact reduced rationals for each `component * 100 / total`.
/// A zero total yields the zero allocation `[0/1, 0/1, 0/1, 0/1]`.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] when checked summation or scaling
/// overflows `i128`.
pub fn normalize_four(components: [i128; 4]) -> Result<[Rate; 4], KernelError> {
    let mut total = 0_i128;
    for component in components {
        total = total.checked_add(component).ok_or(KernelError::Overflow)?;
    }
    let zero = Rate {
        numerator: 0,
        denominator: 1,
    };
    if total == 0 {
        return Ok([zero; 4]);
    }
    let mut normalized = [zero; 4];
    for (index, component) in components.into_iter().enumerate() {
        let numerator = component.checked_mul(100).ok_or(KernelError::Overflow)?;
        normalized[index] = reduced_rate(numerator, total)?;
    }
    Ok(normalized)
}

/// One value-weighted allocation entry for [`weighted_four`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeightedFourEntry {
    /// Non-negative portfolio value weight; non-positive values are ignored.
    pub value: i128,
    /// Four allocation components scaled by a shared factor.
    pub components: [i128; 4],
}

/// Computes value-weighted four-way allocation components as exact rationals.
///
/// Each output rate is `sum(value * component) / sum(value)` over positive
/// entry values, reduced to lowest terms. A zero total value yields zeros.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] when checked arithmetic overflows `i128`.
pub fn weighted_four(entries: &[WeightedFourEntry]) -> Result<[Rate; 4], KernelError> {
    let zero = Rate {
        numerator: 0,
        denominator: 1,
    };
    let mut total_value = 0_i128;
    let mut numerators = [0_i128; 4];
    for entry in entries {
        if entry.value <= 0 {
            continue;
        }
        total_value = total_value
            .checked_add(entry.value)
            .ok_or(KernelError::Overflow)?;
        for (index, component) in entry.components.into_iter().enumerate() {
            let contribution = entry
                .value
                .checked_mul(component)
                .ok_or(KernelError::Overflow)?;
            numerators[index] = numerators[index]
                .checked_add(contribution)
                .ok_or(KernelError::Overflow)?;
        }
    }
    if total_value <= 0 {
        return Ok([zero; 4]);
    }
    let mut weighted = [zero; 4];
    for (index, numerator) in numerators.into_iter().enumerate() {
        weighted[index] = reduced_rate(numerator, total_value)?;
    }
    Ok(weighted)
}
