#![cfg(kani)]
//! Kani scenario adapters for statutory tax classification and grandfathering.
//!
//! Each adapter builds exact kernel inputs from literals and asserts the
//! Lean-certified expected fixture values. No decimal, chrono, serde, or
//! formatting code is reachable from these harnesses.

use portfolio_exact::arithmetic::{Nav4, Paise, Rate, Units4};
use portfolio_exact::date::CivilDate;
use portfolio_exact::tax::{
    HoldingKind, TaxKind, TaxSectionKind, calculate_gain_with_expenses, classify,
    compute_deemed_cost,
};

/// Checks one golden grandfathering scenario against the exact kernels.
#[allow(clippy::too_many_arguments)]
pub fn check_grandfathering_case(
    buy_date: CivilDate,
    sell_date: CivilDate,
    units: Units4,
    buy_nav: Nav4,
    sell_nav: Nav4,
    fmv_nav: Nav4,
    transfer_expenses: Paise,
    is_bonus: bool,
    expected_is_grandfathered: bool,
    expected_deemed_cost: Paise,
    expected_gain: Paise,
    expected_tax_kind: TaxKind,
    expected_section_kind: TaxSectionKind,
    expected_tax_rate: Rate,
) {
    let actual_nav = if is_bonus { 0 } else { buy_nav };
    let tax_slab = Rate {
        numerator: 3,
        denominator: 10,
    };
    let gain = calculate_gain_with_expenses(
        true,
        buy_date,
        sell_date,
        units,
        actual_nav,
        sell_nav,
        tax_slab,
        Some(fmv_nav),
        transfer_expenses,
        false,
    );
    match gain {
        Ok(result) => {
            assert!(result.is_grandfathered == expected_is_grandfathered);
            assert!(result.deemed_cost_of_acquisition == expected_deemed_cost);
            assert!(result.gain == expected_gain);
            assert!(result.tax_class.tax_kind == expected_tax_kind);
            assert!(result.tax_class.section_kind == expected_section_kind);
            assert!(result.tax_rate == expected_tax_rate);
        }
        Err(_) => assert!(false),
    }
}

/// Checks one golden classification scenario against the exact kernel.
#[allow(clippy::too_many_arguments)]
pub fn check_classification_case(
    is_equity: bool,
    buy_date: CivilDate,
    sell_date: CivilDate,
    tax_slab: Rate,
    expected_holding_kind: HoldingKind,
    expected_tax_kind: TaxKind,
    expected_section_kind: TaxSectionKind,
    expected_tax_rate: Rate,
    expected_holding_days: i64,
) {
    match classify(is_equity, buy_date, sell_date, tax_slab) {
        Ok(result) => {
            assert!(result.holding_kind == expected_holding_kind);
            assert!(result.tax_kind == expected_tax_kind);
            assert!(result.section_kind == expected_section_kind);
            assert!(result.rate == expected_tax_rate);
            assert!(result.holding_days == expected_holding_days);
        }
        Err(_) => assert!(false),
    }
}

/// Checks one deemed-cost branch scenario against the exact kernel.
#[allow(clippy::too_many_arguments)]
pub fn check_deemed_cost_case(
    buy_date: CivilDate,
    sell_date: CivilDate,
    units: Units4,
    actual_nav: Nav4,
    sell_nav: Nav4,
    grandfather_nav: Option<Nav4>,
    is_equity_asset: bool,
    is_anchor: bool,
    expected_is_grandfathered: bool,
    expected_deemed_cost: Paise,
    expected_fmv_nav: Nav4,
    expected_total_fmv: Paise,
) {
    match compute_deemed_cost(
        buy_date,
        sell_date,
        units,
        actual_nav,
        sell_nav,
        grandfather_nav,
        is_equity_asset,
        is_anchor,
    ) {
        Ok(result) => {
            assert!(result.is_grandfathered == expected_is_grandfathered);
            assert!(result.deemed_cost == expected_deemed_cost);
            assert!(result.fmv_nav == expected_fmv_nav);
            assert!(result.total_fmv == expected_total_fmv);
        }
        Err(_) => assert!(false),
    }
}
