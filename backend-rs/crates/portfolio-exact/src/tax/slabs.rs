//! FY 2024-25 Indian new-regime progressive income-tax slab, Section 87A
//! rebate/marginal-relief, surcharge cap, and Health & Education Cess kernels.
//!
//! All values use exact integer paise (`100` paise = ₹1) and checked `i128`
//! arithmetic with banker's rounding (`round_div_nearest_even`), avoiding
//! floating-point, `rust_decimal`, formatting, or allocation paths.

use crate::arithmetic::{
    KernelError, Paise, apply_rate, checked_add_paise, round_div_nearest_even,
};
use crate::statutory_generated::CESS_RATE;

/// Computes FY 2024-25 new-regime (Section 115BAC(1A)) progressive slab tax in
/// paise before rebate, surcharge, and cess.
///
/// Brackets (Finance (No. 2) Act, 2024):
/// - `₹0` to `₹3,00,000`: 0%
/// - `₹3,00,000` to `₹7,00,000`: 5%
/// - `₹7,00,000` to `₹10,00,000`: 10%
/// - `₹10,00,000` to `₹12,00,000`: 15%
/// - `₹12,00,000` to `₹15,00,000`: 20%
/// - Above `₹15,00,000`: 30%
///
/// Non-positive income yields `Ok(0)`.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] if checked `i128` multiplication,
/// summation, or rounding overflows.
pub fn compute_new_regime_slab_tax_paise(taxable_income: Paise) -> Result<Paise, KernelError> {
    const SLAB_3L: Paise = 30_000_000;
    const SLAB_7L: Paise = 70_000_000;
    const SLAB_10L: Paise = 100_000_000;
    const SLAB_12L: Paise = 120_000_000;
    const SLAB_15L: Paise = 150_000_000;

    if taxable_income <= SLAB_3L {
        return Ok(0);
    }

    let b1 = (taxable_income - SLAB_3L).min(SLAB_7L - SLAB_3L);
    let b2 = if taxable_income > SLAB_7L {
        (taxable_income - SLAB_7L).min(SLAB_10L - SLAB_7L)
    } else {
        0
    };
    let b3 = if taxable_income > SLAB_10L {
        (taxable_income - SLAB_10L).min(SLAB_12L - SLAB_10L)
    } else {
        0
    };
    let b4 = if taxable_income > SLAB_12L {
        (taxable_income - SLAB_12L).min(SLAB_15L - SLAB_12L)
    } else {
        0
    };
    let b5 = if taxable_income > SLAB_15L {
        taxable_income - SLAB_15L
    } else {
        0
    };

    let weighted = b1
        .checked_mul(5)
        .ok_or(KernelError::Overflow)?
        .checked_add(b2.checked_mul(10).ok_or(KernelError::Overflow)?)
        .ok_or(KernelError::Overflow)?
        .checked_add(b3.checked_mul(15).ok_or(KernelError::Overflow)?)
        .ok_or(KernelError::Overflow)?
        .checked_add(b4.checked_mul(20).ok_or(KernelError::Overflow)?)
        .ok_or(KernelError::Overflow)?
        .checked_add(b5.checked_mul(30).ok_or(KernelError::Overflow)?)
        .ok_or(KernelError::Overflow)?;

    round_div_nearest_even(weighted, 100)
}

/// Applies the Section 87A rebate and marginal relief for the FY 2024-25 new
/// regime in paise.
///
/// - When `base_tax <= 0` or `taxable_income <= ₹7,00,000`, returns `0`.
/// - When `taxable_income > ₹7,00,000`, caps tax at the excess income over
///   `₹7,00,000` (`min(base_tax, taxable_income - ₹7,00,000)`).
#[must_use]
pub fn apply_section_87a_rebate_paise(taxable_income: Paise, base_tax: Paise) -> Paise {
    const REBATE_LIMIT: Paise = 70_000_000;

    if base_tax <= 0 || taxable_income <= REBATE_LIMIT {
        return 0;
    }
    let excess_over_limit = taxable_income - REBATE_LIMIT;
    base_tax.min(excess_over_limit)
}

/// Returns the statutory surcharge rate in basis points (`10_000` bps = 100%)
/// for the given `total_income` in paise.
///
/// Tiers:
/// - `<= ₹50,00,000`: `0` bps (0%)
/// - `<= ₹1,00,00,000`: `1_000` bps (10%)
/// - `<= ₹2,00,00,000`: `1_500` bps (15%)
/// - `<= ₹5,00,00,000`: `2_500` bps (25%)
/// - `> ₹5,00,00,000`: `3_700` bps (37%)
///
/// When `is_equity_cg` is `true`, the surcharge rate is capped at `1_500` bps
/// (15%) per the Finance (No. 2) Act, 2019 equity capital-gains cap.
#[must_use]
pub fn compute_surcharge_rate_bps(total_income: Paise, is_equity_cg: bool) -> i128 {
    const TIER_50L: Paise = 500_000_000;
    const TIER_1CR: Paise = 1_000_000_000;
    const TIER_2CR: Paise = 2_000_000_000;
    const TIER_5CR: Paise = 5_000_000_000;
    const EQUITY_CG_CAP_BPS: i128 = 1_500;

    let raw_bps = if total_income <= TIER_50L {
        0
    } else if total_income <= TIER_1CR {
        1_000
    } else if total_income <= TIER_2CR {
        1_500
    } else if total_income <= TIER_5CR {
        2_500
    } else {
        3_700
    };

    if is_equity_cg {
        raw_bps.min(EQUITY_CG_CAP_BPS)
    } else {
        raw_bps
    }
}

/// Applies the statutory surcharge rate and 4% Health & Education Cess
/// ([`CESS_RATE`]) to `base_tax` in paise using banker's rounding.
///
/// Non-positive `base_tax` yields `Ok(0)`.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] if checked `i128` arithmetic overflows.
pub fn apply_surcharge_and_cess_paise(
    base_tax: Paise,
    total_income: Paise,
    is_equity_cg: bool,
) -> Result<Paise, KernelError> {
    if base_tax <= 0 {
        return Ok(0);
    }

    let surcharge_bps = compute_surcharge_rate_bps(total_income, is_equity_cg);
    let surcharge = round_div_nearest_even(
        base_tax
            .checked_mul(surcharge_bps)
            .ok_or(KernelError::Overflow)?,
        10_000,
    )?;
    let tax_with_surcharge = checked_add_paise(base_tax, surcharge)?;
    let cess = apply_rate(tax_with_surcharge, CESS_RATE)?;
    checked_add_paise(tax_with_surcharge, cess)
}
