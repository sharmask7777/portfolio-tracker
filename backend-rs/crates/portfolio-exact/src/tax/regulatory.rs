//! Regulatory and cross-border tax kernels covering Sovereign Gold Bond (SGB)
//! maturity exemption, RBI/FEMA LRS TCS, DTAA foreign tax credit capping, and
//! equity-category allocation threshold eligibility.
//!
//! All monetary values are exact integer paise and shares/rates use basis
//! points (`10_000` bps = 100%) with checked `i128` arithmetic.

use crate::arithmetic::{KernelError, Paise, round_div_nearest_even};

/// Returns the taxable capital gain in paise for a Sovereign Gold Bond (SGB)
/// redemption.
///
/// Under Section 47(viic) of the Income-tax Act, 1961, redemption of an SGB on
/// maturity through RBI is fully exempt (`0`). Non-positive gains (losses or
/// zero) also return `0`.
#[must_use]
pub fn sgb_redemption_taxable_gain_paise(gain: Paise, is_rbi_maturity_redemption: bool) -> Paise {
    if is_rbi_maturity_redemption || gain <= 0 {
        0
    } else {
        gain
    }
}

/// Computes RBI/FEMA Liberalised Remittance Scheme (LRS) TCS in paise for a
/// remittance exceeding `threshold` at `rate_bps` basis points.
///
/// - Rejects negative `threshold` or `rate_bps` with [`KernelError::OutOfDomain`].
/// - Returns `Ok(0)` when `remittance <= threshold`.
/// - Otherwise computes `round_div_nearest_even((remittance - threshold) * rate_bps, 10_000)`.
///
/// # Errors
///
/// Returns [`KernelError::OutOfDomain`] for negative `threshold` or `rate_bps`,
/// and [`KernelError::Overflow`] if checked `i128` arithmetic overflows.
pub fn lrs_tcs_paise(
    remittance: Paise,
    threshold: Paise,
    rate_bps: i128,
) -> Result<Paise, KernelError> {
    if threshold < 0 || rate_bps < 0 {
        return Err(KernelError::OutOfDomain);
    }
    if remittance <= threshold {
        return Ok(0);
    }
    let excess = remittance
        .checked_sub(threshold)
        .ok_or(KernelError::Overflow)?;
    let product = excess.checked_mul(rate_bps).ok_or(KernelError::Overflow)?;
    round_div_nearest_even(product, 10_000)
}

/// Returns the maximum allowable Double Taxation Avoidance Agreement (DTAA)
/// foreign tax credit in paise under Section 90/91 principles.
///
/// The credit is capped at the lower of foreign tax paid and the Indian tax
/// payable on the doubly taxed foreign income, floored at `0`.
#[must_use]
pub fn dtaa_credit_cap_paise(
    foreign_tax_paid: Paise,
    indian_tax_on_foreign_income: Paise,
) -> Paise {
    if foreign_tax_paid <= 0 || indian_tax_on_foreign_income <= 0 {
        0
    } else {
        foreign_tax_paid.min(indian_tax_on_foreign_income)
    }
}

/// Checks whether a fund's equity share in basis points meets a statutory
/// equity-category threshold (`threshold_bps >= 0`, `equity_share_bps <= 10_000`,
/// and `equity_share_bps >= threshold_bps`).
#[must_use]
pub fn equity_category_eligible(equity_share_bps: i128, threshold_bps: i128) -> bool {
    equity_share_bps >= threshold_bps && threshold_bps >= 0 && equity_share_bps <= 10_000
}
