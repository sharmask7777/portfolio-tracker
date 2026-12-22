//! Statutory tax classification and Section 55(2)(ac) grandfathering kernels.
//!
//! All monetary and rate values use the exact fixed-width scales from
//! [`crate::arithmetic`], so production adapters and Kani harnesses execute the
//! same checked integer logic without touching decimal or formatting code.

pub mod classification;
pub mod grandfathering;

pub use classification::{
    HoldingKind, TaxClass, TaxKind, TaxSectionKind, classify, is_long_term_holding,
};
pub use grandfathering::{
    DeemedCost, GainResult, calculate_gain_with_expenses, compute_deemed_cost,
};

use crate::arithmetic::{KernelError, Rate};
use crate::date::CivilDate;

/// Statutory Section 55(2)(ac) grandfathering cutoff date (31-Jan-2018).
pub const GRANDFATHER_DATE: CivilDate = CivilDate::new(2018, 1, 31);
/// Budget 2024 statutory rate cutoff date (23-Jul-2024).
pub const BUDGET_2024_DATE: CivilDate = CivilDate::new(2024, 7, 23);
/// Finance Act 2023 Section 50AA debt-regime purchase cutoff (01-Apr-2023).
pub const DEBT_NEW_REGIME_DATE: CivilDate = CivilDate::new(2023, 4, 1);

/// Section 111A equity STCG rate pre-Budget 2024 (15%, reduced to 3/20).
pub const RATE_EQUITY_STCG_PRE_BUDGET: Rate = Rate {
    numerator: 3,
    denominator: 20,
};
/// Section 111A equity STCG rate post-Budget 2024 (20%, reduced to 1/5).
pub const RATE_EQUITY_STCG_POST_BUDGET: Rate = Rate {
    numerator: 1,
    denominator: 5,
};
/// Section 112A equity LTCG rate pre-Budget 2024 (10%, reduced to 1/10).
pub const RATE_EQUITY_LTCG_PRE_BUDGET: Rate = Rate {
    numerator: 1,
    denominator: 10,
};
/// Section 112A equity LTCG rate post-Budget 2024 (12.5%, reduced to 1/8).
pub const RATE_EQUITY_LTCG_POST_BUDGET: Rate = Rate {
    numerator: 1,
    denominator: 8,
};
/// Section 112 debt LTCG rate pre-Budget 2024 (20%, reduced to 1/5).
pub const RATE_DEBT_LTCG_PRE_BUDGET: Rate = Rate {
    numerator: 1,
    denominator: 5,
};
/// Section 112 debt LTCG rate post-Budget 2024 (12.5%, reduced to 1/8).
pub const RATE_DEBT_LTCG_POST_BUDGET: Rate = Rate {
    numerator: 1,
    denominator: 8,
};
/// Statutory 4% health and education cess rate (reduced to 1/25).
pub const CESS_RATE: Rate = Rate {
    numerator: 1,
    denominator: 25,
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
