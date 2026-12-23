//! Section 112A Statutory Grandfathering and Capital Gains calculation.
//!
//! Implements Indian Income Tax Act capital gains taxation rules:
//! - Section 112A / Section 55(2)(ac) LTCG grandfathering using 31-Jan-2018 Fair Market Value (FMV) NAV.
//! - Pre/Post-Budget 2024 (23-Jul-2024) rates and holding period thresholds.
//! - Finance Act 2023 Section 50AA debt mutual fund taxation (post 01-Apr-2023 purchase).
//! - Pre-Finance Act 2023 debt fund indexation / LTCG holding periods.

use chrono::NaiveDate;
use portfolio_exact::tax as exact_tax;
use rust_decimal::Decimal;

pub use crate::tax::classification::TaxClassification;
pub use crate::tax::constants::*;
use crate::tax::rules::is_equity;
use crate::tax::{
    BuyLot, RealizedGain, civil_date_from_naive, decimal_to_rate, money_to_paise, nav_to_nav4,
    nav4_to_nav, paise_to_money, rate_to_decimal, units_to_units4,
};
use crate::types::{AssetType, Money, Nav, Units};

/// Maps the numeric grandfathering regime back to the legacy status string.
pub(crate) fn grandfathered_status(
    is_equity_asset: bool,
    buy_date: NaiveDate,
    sell_date: NaiveDate,
    is_grandfathered: bool,
) -> String {
    if !is_grandfathered {
        return "Non-Grandfathered".to_string();
    }
    if is_equity_asset {
        return "Grandfathered u/s 55(2)(ac)".to_string();
    }
    let is_long_term = crate::tax::classification::is_long_term_holding(false, buy_date, sell_date);
    if is_long_term && sell_date < BUDGET_2024_DATE {
        let buy_fy = financial_year_start_year(buy_date);
        let sell_fy = financial_year_start_year(sell_date);
        if let (Some(cii_buy), Some(cii_sell)) =
            (cost_inflation_index(buy_fy), cost_inflation_index(sell_fy))
            && cii_buy > 0
            && cii_sell >= cii_buy
        {
            return "Grandfathered Debt u/s 112 (CII Indexed)".to_string();
        }
    }
    "Grandfathered Debt (Pre-50AA)".to_string()
}

/// Delegates in-domain deemed-cost computation to the exact kernel.
#[allow(clippy::too_many_arguments)]
fn compute_deemed_cost_exact(
    buy_date: NaiveDate,
    sell_date: NaiveDate,
    units: Units,
    actual_nav: Nav,
    sell_nav: Nav,
    grandfather_nav: Option<Nav>,
    is_equity_asset: bool,
    is_anchor: bool,
) -> Option<(Money, bool, String, Nav, Money)> {
    let exact_buy = civil_date_from_naive(buy_date)?;
    let exact_sell = civil_date_from_naive(sell_date)?;
    let exact_units = units_to_units4(units)?;
    let exact_actual_nav = nav_to_nav4(actual_nav)?;
    let exact_sell_nav = nav_to_nav4(sell_nav)?;
    let exact_fmv = match grandfather_nav {
        Some(nav) => Some(nav_to_nav4(nav)?),
        None => None,
    };
    let result = exact_tax::compute_deemed_cost(
        exact_buy,
        exact_sell,
        exact_units,
        exact_actual_nav,
        exact_sell_nav,
        exact_fmv,
        is_equity_asset,
        is_anchor,
    )
    .ok()?;
    let deemed_cost = paise_to_money(result.deemed_cost)?;
    let fmv = nav4_to_nav(result.fmv_nav)?;
    let total_fmv = paise_to_money(result.total_fmv)?;
    let status = grandfathered_status(
        is_equity_asset,
        buy_date,
        sell_date,
        result.is_grandfathered,
    );
    Some((deemed_cost, result.is_grandfathered, status, fmv, total_fmv))
}

/// Computes deemed cost of acquisition under Section 55(2)(ac) of the Income Tax Act, 1961.
///
/// # Statutory Context & Grandfathering Formula:
/// Introduced by Finance Act 2018 when LTCG tax on listed equity and equity mutual funds was
/// reintroduced under Section 112A. Any gains accrued up to January 31, 2018 are grandfathered (tax-exempt).
///
/// For an equity asset acquired on or before January 31, 2018 and held long-term (> 12 months):
/// ```text
/// deemed_unit_nav = max(actual_purchase_nav, min(fmv_as_of_jan31_2018, sell_nav))
/// deemed_cost = units * deemed_unit_nav
/// ```
///
/// # Statutory Scenarios & Loss Limitation:
/// 1. **Sell Price > FMV > Buy Price**:
///    `min(fmv, sell) = fmv`, so `deemed_unit_nav = fmv`.
///    Capital gain is calculated only on appreciation occurring after Jan 31, 2018 (`sell - fmv`).
///    All historical gains accrued up to Jan 31, 2018 are completely tax-exempt.
///
/// 2. **Buy Price < Sell Price < FMV (Loss Limitation Rule)**:
///    `min(fmv, sell) = sell`, so `deemed_unit_nav = max(buy, sell) = sell`.
///    Taxable gain is `sell - sell = 0`.
///    The statute explicitly prevents taxpayers from creating artificial capital losses against the
///    Jan 31, 2018 FMV when the position is actually sold at a net economic profit over original cost.
///
/// 3. **Sell Price < Buy Price < FMV (Genuine Economic Loss)**:
///    `min(fmv, sell) = sell`, so `deemed_unit_nav = max(buy, sell) = buy`.
///    Capital loss is `sell - buy`.
///    The genuine out-of-pocket economic loss is fully preserved and eligible for capital loss set-off.
///
/// # Arguments
/// * `buy_date` - Calendar date when units were acquired.
/// * `sell_date` - Calendar date when units were redeemed or sold.
/// * `units` - Number of units being redeemed.
/// * `actual_nav` - Original purchase price per unit.
/// * `sell_nav` - Redemption price per unit.
/// * `grandfather_nav` - Highest NAV recorded on January 31, 2018 (FMV).
/// * `is_equity_asset` - Whether the security is classified as an equity instrument.
/// * `is_anchor` - Whether the lot is a synthetic anchor lot (bypasses grandfathering).
///
/// # Returns
/// A tuple containing:
/// `(deemed_cost, is_grandfathered, status_description, fmv_nav, total_fmv_amount)`
#[allow(clippy::too_many_arguments)]
pub fn compute_deemed_cost(
    buy_date: NaiveDate,
    sell_date: NaiveDate,
    units: Units,
    actual_nav: Nav,
    sell_nav: Nav,
    grandfather_nav: Option<Nav>,
    is_equity_asset: bool,
    is_anchor: bool,
) -> (Money, bool, String, Nav, Money) {
    if let Some(result) = compute_deemed_cost_exact(
        buy_date,
        sell_date,
        units,
        actual_nav,
        sell_nav,
        grandfather_nav,
        is_equity_asset,
        is_anchor,
    ) {
        return result;
    }
    compute_deemed_cost_legacy(
        buy_date,
        sell_date,
        units,
        actual_nav,
        sell_nav,
        grandfather_nav,
        is_equity_asset,
        is_anchor,
    )
}

/// Legacy decimal implementation retained as an out-of-domain fallback.
#[allow(clippy::too_many_arguments)]
fn compute_deemed_cost_legacy(
    buy_date: NaiveDate,
    sell_date: NaiveDate,
    units: Units,
    actual_nav: Nav,
    sell_nav: Nav,
    grandfather_nav: Option<Nav>,
    is_equity_asset: bool,
    is_anchor: bool,
) -> (Money, bool, String, Nav, Money) {
    let cost_of_acquisition = actual_nav * units;
    let is_long_term =
        crate::tax::classification::is_long_term_holding(is_equity_asset, buy_date, sell_date);

    if is_equity_asset && buy_date <= GRANDFATHER_DATE && is_long_term && !is_anchor {
        let is_grandfathered = true;
        let status = "Grandfathered u/s 55(2)(ac)".to_string();

        if let Some(fmv) = grandfather_nav {
            // Statutory formula: Deemed Unit Cost = max(Buy Price, min(Grandfather NAV, Sell Price))
            let deemed_unit_nav = actual_nav.max(fmv.min(sell_nav));
            let deemed_cost = deemed_unit_nav * units;
            let total_fmv = fmv * units;
            (deemed_cost, is_grandfathered, status, fmv, total_fmv)
        } else {
            (
                cost_of_acquisition,
                is_grandfathered,
                status,
                Nav::ZERO,
                Money::ZERO,
            )
        }
    } else if !is_equity_asset && buy_date < DEBT_NEW_REGIME_DATE && !is_anchor {
        if is_long_term && sell_date < BUDGET_2024_DATE {
            let buy_fy = financial_year_start_year(buy_date);
            let sell_fy = financial_year_start_year(sell_date);
            if let (Some(cii_buy), Some(cii_sell)) =
                (cost_inflation_index(buy_fy), cost_inflation_index(sell_fy))
                && cii_buy > 0
                && cii_sell >= cii_buy
            {
                let indexed_cost = Money::new(
                    (cost_of_acquisition.to_decimal() * Decimal::from(cii_sell))
                        / Decimal::from(cii_buy),
                )
                .max(cost_of_acquisition);
                return (
                    indexed_cost,
                    true,
                    "Grandfathered Debt u/s 112 (CII Indexed)".to_string(),
                    Nav::ZERO,
                    Money::ZERO,
                );
            }
        }
        (
            cost_of_acquisition,
            true,
            "Grandfathered Debt (Pre-50AA)".to_string(),
            Nav::ZERO,
            Money::ZERO,
        )
    } else {
        (
            cost_of_acquisition,
            false,
            "Non-Grandfathered".to_string(),
            Nav::ZERO,
            Money::ZERO,
        )
    }
}

/// Calculates capital gain for a specific buy lot redemption under Section 112A / Section 55(2)(ac).
///
/// Convenience wrapper over [`calculate_gain_with_expenses`] with zero transfer expenses.
#[allow(clippy::too_many_arguments)]
pub fn calculate_gain(
    asset_name: &str,
    asset_type: AssetType,
    lot: &BuyLot,
    units_sold: Units,
    sell_nav: Nav,
    sell_date: NaiveDate,
    tax_slab: Decimal,
    grandfather_nav: Option<Nav>,
) -> RealizedGain {
    calculate_gain_with_expenses(
        asset_name,
        asset_type,
        lot,
        units_sold,
        sell_nav,
        sell_date,
        tax_slab,
        grandfather_nav,
        Money::ZERO,
    )
}

/// Delegates in-domain gain/tax/cess numerics to the exact kernels.
#[allow(clippy::too_many_arguments)]
fn calculate_gain_with_exact_kernel(
    asset_name: &str,
    asset_type: AssetType,
    lot: &BuyLot,
    units_sold: Units,
    sell_nav: Nav,
    sell_date: NaiveDate,
    tax_slab: Decimal,
    grandfather_nav: Option<Nav>,
    transfer_expenses: Money,
) -> Option<RealizedGain> {
    let buy_date = lot.date;
    let is_eq = is_equity(asset_type, asset_name);
    let asset_class = if is_eq {
        "Equity".to_string()
    } else if asset_type == AssetType::FixedDeposit {
        "Fixed Deposit".to_string()
    } else {
        "Debt".to_string()
    };
    let exact_buy = civil_date_from_naive(buy_date)?;
    let exact_sell = civil_date_from_naive(sell_date)?;
    let exact_units = units_to_units4(units_sold)?;
    let actual_buy_nav = if lot.is_bonus { Nav::ZERO } else { lot.nav };
    let exact_actual_nav = nav_to_nav4(actual_buy_nav)?;
    let exact_sell_nav = nav_to_nav4(sell_nav)?;
    let slab = decimal_to_rate(tax_slab)?;
    let exact_fmv = match grandfather_nav {
        Some(nav) => Some(nav_to_nav4(nav)?),
        None => None,
    };
    let exact_expenses = money_to_paise(transfer_expenses)?;

    let classification = TaxClassification::classify(is_eq, buy_date, sell_date, tax_slab);
    let exact_deemed = exact_tax::compute_deemed_cost(
        exact_buy,
        exact_sell,
        exact_units,
        exact_actual_nav,
        exact_sell_nav,
        exact_fmv,
        is_eq,
        lot.is_anchor,
    )
    .ok()?;
    let exact_gain = exact_tax::calculate_gain_with_expenses(
        is_eq,
        exact_buy,
        exact_sell,
        exact_units,
        exact_actual_nav,
        exact_sell_nav,
        slab,
        exact_fmv,
        exact_expenses,
        lot.is_anchor,
    )
    .ok()?;

    let gross_consideration = paise_to_money(exact_gain.gross_consideration)?;
    let deemed_cost_of_acquisition = paise_to_money(exact_gain.deemed_cost_of_acquisition)?;
    let fmv_as_of_jan31_2018 = nav4_to_nav(exact_deemed.fmv_nav)?;
    let total_fmv_jan31_2018 = paise_to_money(exact_deemed.total_fmv)?;
    let gain = paise_to_money(exact_gain.gain)?;
    let tax_before_cess = paise_to_money(exact_gain.tax_before_cess)?;
    let cess = paise_to_money(exact_gain.cess)?;
    let estimated_tax = paise_to_money(exact_gain.estimated_tax)?;
    let tax_rate = rate_to_decimal(exact_gain.tax_rate)?;
    let grandfathered_status =
        grandfathered_status(is_eq, buy_date, sell_date, exact_gain.is_grandfathered);

    Some(RealizedGain {
        asset_name: asset_name.to_string(),
        folio_number: None,
        isin: lot.isin.clone(),
        pan: None,
        asset_class,
        section: classification.section,
        buy_date,
        sell_date,
        holding_period_days: classification.holding_days,
        holding_type: classification.holding_type,
        units: units_sold,
        buy_nav: actual_buy_nav,
        sell_nav,
        gross_consideration,
        cost_of_acquisition: actual_buy_nav * units_sold,
        fmv_as_of_jan31_2018,
        total_fmv_jan31_2018,
        deemed_cost_of_acquisition,
        transfer_expenses,
        gain,
        tax_type: classification.tax_type,
        tax_rate,
        tax_before_cess,
        cess,
        estimated_tax,
        is_grandfathered: exact_gain.is_grandfathered,
        grandfathered_status,
        advance_tax_quarter: Some(crate::tax::AdvanceTaxQuarter::from_date(sell_date)),
    })
}

/// Calculates capital gain with optional transfer expenses / exit load.
///
/// # Statutory Computation Steps:
/// 1. Classifies the transaction under [`TaxClassification::classify`].
/// 2. Derives deemed cost of acquisition via [`compute_deemed_cost`].
/// 3. Computes net capital gain:
///    `gain = gross_consideration - deemed_cost_of_acquisition - transfer_expenses`
/// 4. If `gain > 0`, applies statutory tax rate:
///    `tax_before_cess = gain * tax_rate`
/// 5. Computes statutory 4% Health and Education Cess:
///    `cess = tax_before_cess * 0.04`
///    `estimated_tax = tax_before_cess + cess`
///
/// # Arguments
/// * `asset_name` - Descriptive name of the asset/fund.
/// * `asset_type` - Mutual fund, stock, fixed deposit, etc.
/// * `lot` - Matched acquisition [`BuyLot`].
/// * `units_sold` - Number of units being redeemed.
/// * `sell_nav` - Per-unit realization price.
/// * `sell_date` - Date of realization.
/// * `tax_slab` - Applicable slab rate for short-term debt gains.
/// * `grandfather_nav` - Optional FMV NAV as of 31-Jan-2018.
/// * `transfer_expenses` - Exit load or brokerage expenses deducted from proceeds.
#[allow(clippy::too_many_arguments)]
pub fn calculate_gain_with_expenses(
    asset_name: &str,
    asset_type: AssetType,
    lot: &BuyLot,
    units_sold: Units,
    sell_nav: Nav,
    sell_date: NaiveDate,
    tax_slab: Decimal,
    grandfather_nav: Option<Nav>,
    transfer_expenses: Money,
) -> RealizedGain {
    if let Some(result) = calculate_gain_with_exact_kernel(
        asset_name,
        asset_type,
        lot,
        units_sold,
        sell_nav,
        sell_date,
        tax_slab,
        grandfather_nav,
        transfer_expenses,
    ) {
        return result;
    }
    calculate_gain_with_expenses_legacy(
        asset_name,
        asset_type,
        lot,
        units_sold,
        sell_nav,
        sell_date,
        tax_slab,
        grandfather_nav,
        transfer_expenses,
    )
}

/// Legacy decimal implementation retained as an out-of-domain fallback.
#[allow(clippy::too_many_arguments)]
fn calculate_gain_with_expenses_legacy(
    asset_name: &str,
    asset_type: AssetType,
    lot: &BuyLot,
    units_sold: Units,
    sell_nav: Nav,
    sell_date: NaiveDate,
    tax_slab: Decimal,
    grandfather_nav: Option<Nav>,
    transfer_expenses: Money,
) -> RealizedGain {
    let buy_date = lot.date;
    let is_eq = is_equity(asset_type, asset_name);
    let asset_class = if is_eq {
        "Equity".to_string()
    } else if asset_type == AssetType::FixedDeposit {
        "Fixed Deposit".to_string()
    } else {
        "Debt".to_string()
    };

    let classification = TaxClassification::classify(is_eq, buy_date, sell_date, tax_slab);
    let holding_type = classification.holding_type;
    let tax_type = classification.tax_type;
    let section = classification.section;
    let tax_rate = classification.tax_rate;
    let holding_period_days = classification.holding_days;

    let actual_buy_nav = if lot.is_bonus { Nav::ZERO } else { lot.nav };
    let cost_of_acquisition = actual_buy_nav * units_sold;
    let gross_consideration = sell_nav * units_sold;

    let (
        deemed_cost_of_acquisition,
        is_grandfathered,
        grandfathered_status,
        fmv_as_of_jan31_2018,
        total_fmv_jan31_2018,
    ) = compute_deemed_cost(
        buy_date,
        sell_date,
        units_sold,
        actual_buy_nav,
        sell_nav,
        grandfather_nav,
        is_eq,
        lot.is_anchor,
    );

    let gain = gross_consideration - deemed_cost_of_acquisition - transfer_expenses;

    let tax_before_cess = if gain.is_positive() {
        Money::new(gain.to_decimal() * tax_rate)
    } else {
        Money::ZERO
    };

    let cess = Money::new(tax_before_cess.to_decimal() * CESS_RATE);
    let estimated_tax = tax_before_cess + cess;

    RealizedGain {
        asset_name: asset_name.to_string(),
        folio_number: None,
        isin: lot.isin.clone(),
        pan: None,
        asset_class,
        section,
        buy_date,
        sell_date,
        holding_period_days,
        holding_type,
        units: units_sold,
        buy_nav: actual_buy_nav,
        sell_nav,
        gross_consideration,
        cost_of_acquisition,
        fmv_as_of_jan31_2018,
        total_fmv_jan31_2018,
        deemed_cost_of_acquisition,
        transfer_expenses,
        gain,
        tax_type,
        tax_rate,
        tax_before_cess,
        cess,
        estimated_tax,
        is_grandfathered,
        grandfathered_status,
        advance_tax_quarter: Some(crate::tax::AdvanceTaxQuarter::from_date(sell_date)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn test_compute_deemed_cost_sec112_debt_cii_indexation() {
        let buy_date = NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
        let sell_date = NaiveDate::from_ymd_opt(2024, 6, 1).unwrap();
        let units = Units::from_str("100").unwrap();
        let actual_nav = Nav::from_str("100").unwrap();
        let sell_nav = Nav::from_str("150").unwrap();

        let (deemed_cost, is_gf, status, _, _) = compute_deemed_cost(
            buy_date, sell_date, units, actual_nav, sell_nav, None, false, false,
        );
        assert!(is_gf);
        assert!(status.contains("CII Indexed"));
        assert!(deemed_cost > Money::from_str("10000").unwrap());
    }

    #[test]
    fn legacy_deemed_cost_and_gain_fallback_branches() {
        let date = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let units = Units::from_str("100").unwrap();
        let actual_nav = Nav::from_str("100").unwrap();
        let sell_nav = Nav::from_str("150").unwrap();
        let fmv = Nav::from_str("120").unwrap();

        let equity_gf = compute_deemed_cost_legacy(
            date(2017, 1, 1),
            date(2020, 1, 1),
            units,
            actual_nav,
            sell_nav,
            Some(fmv),
            true,
            false,
        );
        assert!(equity_gf.1);

        let equity_gf_no_fmv = compute_deemed_cost_legacy(
            date(2017, 1, 1),
            date(2020, 1, 1),
            units,
            actual_nav,
            sell_nav,
            None,
            true,
            false,
        );
        assert!(equity_gf_no_fmv.1);

        let debt_indexed = compute_deemed_cost_legacy(
            date(2020, 1, 1),
            date(2024, 1, 1),
            units,
            actual_nav,
            sell_nav,
            None,
            false,
            false,
        );
        assert!(debt_indexed.2.contains("CII Indexed"));

        let debt_pre_50aa_post_budget = compute_deemed_cost_legacy(
            date(2020, 1, 1),
            date(2024, 8, 1),
            units,
            actual_nav,
            sell_nav,
            None,
            false,
            false,
        );
        assert!(debt_pre_50aa_post_budget.2.contains("Pre-50AA"));

        let debt_post_50aa = compute_deemed_cost_legacy(
            date(2023, 5, 1),
            date(2024, 8, 1),
            units,
            actual_nav,
            sell_nav,
            None,
            false,
            false,
        );
        assert!(!debt_post_50aa.1);

        let lot = BuyLot::new(
            date(2020, 1, 1),
            units,
            actual_nav,
            Money::from_str("10000").unwrap(),
        );
        let equity_gain = calculate_gain_with_expenses_legacy(
            "HDFC Equity Fund",
            AssetType::MutualFund,
            &lot,
            units,
            sell_nav,
            date(2024, 8, 1),
            Decimal::from_str("0.30").unwrap(),
            Some(fmv),
            Money::from_str("10").unwrap(),
        );
        assert_eq!(equity_gain.asset_class, "Equity");
        assert!(equity_gain.gain.is_positive());

        let fd_lot = BuyLot::new(
            date(2023, 1, 1),
            units,
            actual_nav,
            Money::from_str("10000").unwrap(),
        );
        let fd_gain = calculate_gain_with_expenses_legacy(
            "Fixed Deposit",
            AssetType::FixedDeposit,
            &fd_lot,
            units,
            Nav::from_str("90").unwrap(),
            date(2023, 6, 1),
            Decimal::from_str("0.30").unwrap(),
            None,
            Money::ZERO,
        );
        assert_eq!(fd_gain.asset_class, "Fixed Deposit");
        assert!(fd_gain.gain.is_negative());

        let debt_lot = BuyLot::new(
            date(2023, 5, 1),
            units,
            actual_nav,
            Money::from_str("10000").unwrap(),
        );
        let bonus_lot = debt_lot.with_bonus(true);
        let debt_gain = calculate_gain_with_expenses_legacy(
            "Debt Fund",
            AssetType::MutualFund,
            &bonus_lot,
            units,
            sell_nav,
            date(2024, 8, 1),
            Decimal::from_str("0.30").unwrap(),
            None,
            Money::ZERO,
        );
        assert_eq!(debt_gain.asset_class, "Debt");
        assert_eq!(debt_gain.buy_nav, Nav::ZERO);
    }
}

#[cfg(test)]
mod conformance_proptests {
    use super::*;
    use chrono::Duration;
    use proptest::prelude::*;

    fn units_from(value: i64) -> Units {
        Units::new(Decimal::from_i128_with_scale(i128::from(value), 4))
    }

    fn nav_from(value: i64) -> Nav {
        Nav::new(Decimal::from_i128_with_scale(i128::from(value), 4))
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

        /// The exact kernel and the legacy decimal path must agree whenever the
        /// exact path is in domain.
        #[test]
        fn proptest_conformance_deemed_cost(
            buy_days in 0_i64..9_000,
            sell_days in 0_i64..9_000,
            units in 1_i64..100_000,
            actual_nav in 1_i64..100_000,
            sell_nav in 1_i64..100_000,
            fmv in proptest::option::of(1_i64..100_000),
            is_equity in any::<bool>(),
            is_anchor in any::<bool>(),
        ) {
            let base = NaiveDate::from_ymd_opt(2005, 1, 1).unwrap();
            let buy_date = base + Duration::days(buy_days);
            let sell_date = base + Duration::days(sell_days);
            let units = units_from(units);
            let actual_nav = nav_from(actual_nav);
            let sell_nav = nav_from(sell_nav);
            let fmv = fmv.map(nav_from);
            let exact = compute_deemed_cost_exact(
                buy_date, sell_date, units, actual_nav, sell_nav, fmv, is_equity, is_anchor,
            );
            prop_assume!(exact.is_some());
            let exact = exact.unwrap();
            let legacy = compute_deemed_cost_legacy(
                buy_date, sell_date, units, actual_nav, sell_nav, fmv, is_equity, is_anchor,
            );
            prop_assert_eq!(exact.0, legacy.0, "deemed cost");
            prop_assert_eq!(exact.1, legacy.1, "grandfathered flag");
            prop_assert_eq!(exact.2, legacy.2, "status");
            prop_assert_eq!(exact.3, legacy.3, "fmv");
            prop_assert_eq!(exact.4, legacy.4, "total fmv");
        }
    }
}
