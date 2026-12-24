//! Statutory tax classification and Section 55(2)(ac) grandfathering kernels.
//!
//! All monetary and rate values use the exact fixed-width scales from
//! [`crate::arithmetic`], so production adapters and Kani harnesses execute the
//! same checked integer logic without touching decimal or formatting code.

pub mod advance;
pub mod classification;
pub mod grandfathering;
pub mod itr;
pub mod loss_setoff;
pub mod regulatory;
pub mod rules;
pub mod slabs;

pub use advance::{
    AnnualTotals, GainPoint, QuarterTotals, SectionPoint, SectionTotals, aggregate_section_totals,
    annual_aggregate, table_f_quarter_totals,
};
pub use classification::{
    HoldingKind, TaxClass, TaxKind, TaxSectionKind, classify, is_long_term_holding,
};
pub use grandfathering::{
    DeemedCost, GainResult, calculate_gain_with_expenses, compute_deemed_cost,
};
pub use itr::{
    ItrInvariantErrorKind, ItrInvariantInput, ItrViolation, TableFQuarterNumeric,
    check_itr_invariants, check_table_f_quarter, section_112a_exemption_limit,
};
pub use loss_setoff::apply_capital_loss_set_off_with_slab;
pub use regulatory::{
    dtaa_credit_cap_paise, equity_category_eligible, lrs_tcs_paise,
    sgb_redemption_taxable_gain_paise,
};
pub use rules::{
    ExitLoadCategory, SellSimulationInput, SellSimulationNumeric, elss_lock_in_expiry_date,
    elss_lock_in_expiry_kernel, exit_load_amount, exit_load_rate, harvest_cap, harvestable_gain,
    is_lot_locked, simulate_sell_numeric,
};
pub use slabs::{
    apply_section_87a_rebate_paise, apply_surcharge_and_cess_paise,
    compute_new_regime_slab_tax_paise, compute_surcharge_rate_bps,
};

use crate::arithmetic::{KernelError, Rate};

/// Statutory dates and rate constants, re-exported from the single generated
/// source (`backend-rs/formal/data/statutory_constants.json`).
pub use crate::statutory_generated::{
    BUDGET_2024_DATE, CESS_RATE, DEBT_NEW_REGIME_DATE, GRANDFATHER_DATE,
    RATE_DEBT_LTCG_POST_BUDGET, RATE_DEBT_LTCG_PRE_BUDGET, RATE_DEFAULT_SLAB,
    RATE_EQUITY_LTCG_POST_BUDGET, RATE_EQUITY_LTCG_PRE_BUDGET, RATE_EQUITY_STCG_POST_BUDGET,
    RATE_EQUITY_STCG_PRE_BUDGET,
};

/// Validates that a rate has a strictly positive denominator.
pub(crate) fn validate_rate(rate: Rate) -> Result<(), KernelError> {
    if rate.denominator == 0 {
        return Err(KernelError::DivisionByZero);
    }
    if rate.denominator < 0 {
        return Err(KernelError::OutOfDomain);
    }
    Ok(())
}
