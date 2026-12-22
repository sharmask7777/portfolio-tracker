//! Section 70 capital-loss set-off kernel with Section 50AA slab bucketing.
//!
//! All values are exact paise amounts. Checked arithmetic rejects overflow and
//! `i128::MIN` negation rather than panicking.

use crate::arithmetic::{KernelError, Paise};

fn checked_abs(value: Paise) -> Result<Paise, KernelError> {
    if value < 0 {
        value.checked_neg().ok_or(KernelError::Overflow)
    } else {
        Ok(value)
    }
}

fn checked_add(left: Paise, right: Paise) -> Result<Paise, KernelError> {
    left.checked_add(right).ok_or(KernelError::Overflow)
}

fn checked_sub(left: Paise, right: Paise) -> Result<Paise, KernelError> {
    left.checked_sub(right).ok_or(KernelError::Overflow)
}

/// Applies Section 70 capital-loss set-off rules including Section 50AA
/// deemed short-term capital gains and losses.
///
/// Rules mirrored from the production decimal implementation:
/// 1. LTCL can only set off LTCG.
/// 2. STCL is aggregated from negative STCG and Section 50AA slab amounts,
///    then offsets positive slab gains first, then STCG, then remaining LTCG.
///
/// Returns `(taxable_stcg, taxable_ltcg, taxable_slab)`.
///
/// # Errors
///
/// Returns [`KernelError::Overflow`] if negation or aggregation overflows
/// `i128`.
pub fn apply_capital_loss_set_off_with_slab(
    realized_stcg: Paise,
    realized_ltcg: Paise,
    realized_slab: Paise,
) -> Result<(Paise, Paise, Paise), KernelError> {
    let mut total_stcl: Paise = 0;
    let mut stcg: Paise = 0;
    let mut slab_gain: Paise = 0;

    if realized_stcg < 0 {
        total_stcl = checked_add(total_stcl, checked_abs(realized_stcg)?)?;
    } else {
        stcg = realized_stcg;
    }

    if realized_slab < 0 {
        total_stcl = checked_add(total_stcl, checked_abs(realized_slab)?)?;
    } else {
        slab_gain = realized_slab;
    }

    let ltcl = if realized_ltcg < 0 {
        checked_abs(realized_ltcg)?
    } else {
        0
    };
    let mut ltcg = if realized_ltcg > 0 { realized_ltcg } else { 0 };

    // 1. LTCL can ONLY set off LTCG.
    let set_off_lt = ltcg.min(ltcl);
    ltcg = checked_sub(ltcg, set_off_lt)?;

    // 2. STCL waterfall: slab gain first, then STCG, then LTCG.
    let mut remaining_stcl = total_stcl;
    let set_off_slab = slab_gain.min(remaining_stcl);
    slab_gain = checked_sub(slab_gain, set_off_slab)?;
    remaining_stcl = checked_sub(remaining_stcl, set_off_slab)?;

    let set_off_st = stcg.min(remaining_stcl);
    stcg = checked_sub(stcg, set_off_st)?;
    remaining_stcl = checked_sub(remaining_stcl, set_off_st)?;

    let set_off_st_lt = ltcg.min(remaining_stcl);
    ltcg = checked_sub(ltcg, set_off_st_lt)?;

    Ok((stcg, ltcg, slab_gain))
}
