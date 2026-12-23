//! Statutory lock-in rules, asset classification, and redemption simulation.
//!
//! Enforces Indian mutual fund statutory requirements and operational constraints:
//! - **ELSS 3-Year Lock-In**: Under Section 80C, each individual ELSS purchase or SIP installment
//!   is statutorily locked for exactly 3 years from its acquisition date.
//! - **Leap-Year Robust Arithmetic**: Handles leap-day acquisitions (Feb 29) maturing deterministically
//!   on Feb 28 in non-leap target years.
//! - **Exit Load Schedules**: Accurately computes exit load penalties from scheme metadata or standard
//!   SEBI fund-category rules (e.g. liquid fund 7-day graduated exit load, equity 1% within 1 year).
//! - **Redemption Simulation**: Validates unlocked unit availability before simulating FIFO lot depletion,
//!   calculating realized gains, exit load expenses, and estimated tax liabilities.

use std::str::FromStr;

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;

use crate::error::PortfolioError;
use crate::holdings::{Folio, Transaction, process_fifo_lots};
use crate::tax::constants::HOLDING_DAYS_EQUITY_LTCG;
use crate::tax::grandfathering::calculate_gain_with_expenses;
use crate::tax::{
    BuyLot, SellSimulation, civil_date_from_naive, decimal_to_rate, money_to_paise, nav_to_nav4,
    nav4_to_nav, paise_to_money, rate_to_decimal, units_to_units4,
};
use crate::types::{AssetType, Money, Nav, Units};
use portfolio_exact::tax::rules as exact_rules;

/// Checks if a mutual fund scheme is an ELSS (Equity Linked Savings Scheme) based on its name.
///
/// Looks for standard indicators like "elss", "tax saver", or "tax plan".
pub fn is_elss(asset_name: &str) -> bool {
    if asset_name.is_ascii() {
        return portfolio_exact::decision::is_elss_name(asset_name.as_bytes());
    }
    let lower = asset_name.to_lowercase();
    lower.contains("elss") || lower.contains("tax saver") || lower.contains("tax plan")
}

/// Checks if an asset is an ELSS mutual fund.
pub fn is_elss_scheme(asset_type: AssetType, asset_name: &str) -> bool {
    matches!(asset_type, AssetType::MutualFund) && is_elss(asset_name)
}

/// Checks if an asset is classified as equity for Indian capital gains taxation.
///
/// # Classification Rules:
/// - Direct stocks (`AssetType::Stock`) are unconditionally classified as equity.
/// - Mutual funds (`AssetType::MutualFund`) delegate to [`crate::classification::is_domestic_equity_scheme`].
pub fn is_equity(asset_type: AssetType, asset_name: &str) -> bool {
    if asset_name.is_ascii() {
        let kind = match asset_type {
            AssetType::MutualFund => portfolio_exact::decision::AssetKind::MutualFund,
            AssetType::Stock => portfolio_exact::decision::AssetKind::Stock,
            AssetType::FixedDeposit => portfolio_exact::decision::AssetKind::FixedDeposit,
            AssetType::Epf => portfolio_exact::decision::AssetKind::Epf,
            AssetType::Ppf => portfolio_exact::decision::AssetKind::Ppf,
            AssetType::Sgb => portfolio_exact::decision::AssetKind::Sgb,
            AssetType::PhysicalGold => portfolio_exact::decision::AssetKind::PhysicalGold,
        };
        return portfolio_exact::decision::is_equity_for_asset(kind, asset_name.as_bytes());
    }
    match asset_type {
        AssetType::Stock => true,
        AssetType::MutualFund => crate::classification::is_domestic_equity_scheme(asset_name),
        _ => false,
    }
}

/// Computes the exact 3-year lock-in maturity date for an ELSS lot.
///
/// # Leap-Year Transition Handling:
/// A purchase made on February 29 during a leap year matures on February 28 of the non-leap
/// target year (`year + 3`), matching standard Indian AMC and registrar statutory practice.
pub fn elss_lock_in_expiry(purchase_date: NaiveDate) -> NaiveDate {
    if let Some(exact_buy) = civil_date_from_naive(purchase_date)
        && let Ok(exact_expiry) = portfolio_exact::date::elss_lock_in_expiry(exact_buy)
        && let Some(expiry) = crate::tax::naive_date_from_civil(exact_expiry)
    {
        return expiry;
    }
    elss_lock_in_expiry_legacy(purchase_date)
}

/// Legacy ELSS lock-in expiry fallback for dates outside the exact domain.
fn elss_lock_in_expiry_legacy(purchase_date: NaiveDate) -> NaiveDate {
    let target_year = purchase_date.year() + 3;
    let month = purchase_date.month();
    let day = purchase_date.day();

    NaiveDate::from_ymd_opt(target_year, month, day).unwrap_or_else(|| {
        // Feb 29 in leap year -> Feb 28 in target non-leap year
        NaiveDate::from_ymd_opt(target_year, month, 28).unwrap_or(purchase_date)
    })
}

/// Returns `true` if an ELSS purchase lot is still within its 3-year statutory lock-in period as of `as_of`.
pub fn is_lot_locked(purchase_date: NaiveDate, as_of: NaiveDate) -> bool {
    if let (Some(exact_buy), Some(exact_as_of)) = (
        civil_date_from_naive(purchase_date),
        civil_date_from_naive(as_of),
    ) && let Ok(locked) = exact_rules::is_lot_locked(exact_buy, exact_as_of)
    {
        return locked;
    }
    as_of < elss_lock_in_expiry_legacy(purchase_date)
}

/// Computes locked units for ELSS funds subject to the 3-year statutory lock-in requirement.
///
/// For non-ELSS assets, returns `Units::ZERO`.
/// For ELSS assets, evaluates all active remaining FIFO lots against `as_of`.
pub fn get_locked_units(asset_name: &str, transactions: &[Transaction], as_of: NaiveDate) -> Units {
    if !is_elss(asset_name) {
        return Units::ZERO;
    }

    let (active_lots, _) = process_fifo_lots(transactions);
    let mut locked_units = Units::ZERO;

    for lot in active_lots {
        if is_lot_locked(lot.purchase_date, as_of) {
            locked_units += lot.remaining_units;
        }
    }

    locked_units
}

/// Parses tiered or conditional exit load percentage from fund metadata text.
pub fn parse_exit_load_from_metadata(metadata: &str, holding_days: i64) -> Option<Decimal> {
    let lower = metadata.trim().to_lowercase();
    if lower.is_empty() {
        return None;
    }

    if lower == "nil" || lower == "no exit load" || lower == "nil." || lower == "none" {
        return Some(Decimal::ZERO);
    }

    for prefix in [
        "nil after",
        "nil beyond",
        "no exit load after",
        "no exit load beyond",
    ] {
        if let Some(idx) = lower.find(prefix) {
            let rest = &lower[idx + prefix.len()..];
            let num_str: String = rest
                .chars()
                .skip_while(|c| c.is_whitespace())
                .take_while(char::is_ascii_digit)
                .collect();
            if let Ok(days) = num_str.parse::<i64>()
                && holding_days > days
            {
                return Some(Decimal::ZERO);
            }
        }
    }

    let mut tiers: Vec<(Decimal, i64)> = Vec::new();
    let parts: Vec<&str> = lower.split('%').collect();
    if parts.len() > 1 {
        for i in 0..parts.len() - 1 {
            let left = parts[i];
            let right = parts[i + 1];

            let percent_str: String = left
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();

            if let Some(days_pos) = right.find("day") {
                let before_days = &right[..days_pos];
                let days_str: String = before_days
                    .chars()
                    .rev()
                    .skip_while(|c| c.is_whitespace())
                    .take_while(char::is_ascii_digit)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();

                if let (Ok(p), Ok(d)) = (Decimal::from_str(&percent_str), days_str.parse::<i64>())
                    && p <= Decimal::from(100)
                    && d > 0
                {
                    tiers.push((p / Decimal::from(100), d));
                }
            }
        }
    }

    if !tiers.is_empty() {
        tiers.sort_by_key(|t| t.1);
        for (rate, limit_days) in tiers {
            if holding_days <= limit_days {
                return Some(rate);
            }
        }
        return Some(Decimal::ZERO);
    }

    None
}

/// Resolves the exact exit-load category from production scheme-name rules.
fn resolve_exit_load_category(
    asset_name: &str,
    asset_type: AssetType,
) -> exact_rules::ExitLoadCategory {
    let lower = asset_name.to_lowercase();
    if is_elss(asset_name) {
        exact_rules::ExitLoadCategory::Exempt
    } else if lower.contains("overnight") {
        exact_rules::ExitLoadCategory::Overnight
    } else if lower.contains("liquid") {
        exact_rules::ExitLoadCategory::Liquid
    } else if lower.contains("arbitrage") {
        exact_rules::ExitLoadCategory::Arbitrage
    } else if lower.contains("parag parikh") && lower.contains("flexi") {
        exact_rules::ExitLoadCategory::ParagParikhFlexi
    } else if is_equity(asset_type, asset_name) {
        exact_rules::ExitLoadCategory::Equity
    } else {
        exact_rules::ExitLoadCategory::Debt
    }
}

/// Resolves the exact rational exit-load rate for a lot.
fn resolve_exit_load_rate(
    asset_name: &str,
    asset_type: AssetType,
    diff_days: i64,
    metadata: Option<&str>,
) -> Option<portfolio_exact::arithmetic::Rate> {
    if asset_type == AssetType::Stock || asset_type != AssetType::MutualFund {
        return Some(portfolio_exact::arithmetic::Rate {
            numerator: 0,
            denominator: 1,
        });
    }
    if let Some(meta) = metadata
        && let Some(rate_decimal) = parse_exit_load_from_metadata(meta, diff_days)
    {
        return decimal_to_rate(rate_decimal);
    }
    let category = resolve_exit_load_category(asset_name, asset_type);
    Some(exact_rules::exit_load_rate(category, diff_days))
}

/// Calculates the estimated exit load for a redemption lot.
///
/// Delegates in-domain numeric calculation to the exact exit-load kernel;
/// retains the legacy decimal implementation only as an out-of-domain fallback.
pub fn get_exit_load(
    asset_name: &str,
    asset_type: AssetType,
    buy_date: NaiveDate,
    sell_date: NaiveDate,
    value: Money,
    metadata: Option<&str>,
) -> Money {
    if let Some(result) =
        get_exit_load_exact(asset_name, asset_type, buy_date, sell_date, value, metadata)
    {
        return result;
    }
    get_exit_load_legacy(asset_name, asset_type, buy_date, sell_date, value, metadata)
}

/// Computes exit load using the exact date/rate/apply kernels when in domain.
fn get_exit_load_exact(
    asset_name: &str,
    asset_type: AssetType,
    buy_date: NaiveDate,
    sell_date: NaiveDate,
    value: Money,
    metadata: Option<&str>,
) -> Option<Money> {
    if asset_type == AssetType::Stock || asset_type != AssetType::MutualFund {
        return Some(Money::ZERO);
    }
    let exact_buy = civil_date_from_naive(buy_date)?;
    let exact_sell = civil_date_from_naive(sell_date)?;
    let diff_days = (sell_date - buy_date).num_days().max(0);
    let value_paise = money_to_paise(value)?;
    let load = if let Some(meta) = metadata {
        if let Some(rate_decimal) = parse_exit_load_from_metadata(meta, diff_days) {
            let rate = decimal_to_rate(rate_decimal)?;
            exact_rules::exit_load_amount(
                value_paise,
                exact_rules::ExitLoadCategory::Exempt,
                exact_buy,
                exact_sell,
                Some(rate),
            )
            .ok()?
        } else {
            let category = resolve_exit_load_category(asset_name, asset_type);
            exact_rules::exit_load_amount(value_paise, category, exact_buy, exact_sell, None)
                .ok()?
        }
    } else {
        let category = resolve_exit_load_category(asset_name, asset_type);
        exact_rules::exit_load_amount(value_paise, category, exact_buy, exact_sell, None).ok()?
    };
    paise_to_money(load)
}

/// Legacy decimal exit-load implementation retained as an out-of-domain
/// fallback.
fn get_exit_load_legacy(
    asset_name: &str,
    asset_type: AssetType,
    buy_date: NaiveDate,
    sell_date: NaiveDate,
    value: Money,
    metadata: Option<&str>,
) -> Money {
    if asset_type == AssetType::Stock || asset_type != AssetType::MutualFund {
        return Money::ZERO;
    }

    let diff_days = (sell_date - buy_date).num_days().max(0);

    // Priority 1 - Fund-Specific Metadata
    if let Some(rate) = metadata.and_then(|meta| parse_exit_load_from_metadata(meta, diff_days)) {
        return Money::new(value.to_decimal() * rate);
    }

    // ELSS: 0% exit load (statutory 3-year lock-in applies instead)
    if is_elss(asset_name) {
        return Money::ZERO;
    }

    let lower = asset_name.to_lowercase();

    // Overnight funds: 0% exit load
    if lower.contains("overnight") {
        return Money::ZERO;
    }

    // Liquid funds: graduated 7-day exit load schedule
    if lower.contains("liquid") {
        let rate = match diff_days {
            0 | 1 => Some(Decimal::from_parts(70, 0, 0, false, 6)), // 0.000070
            2 => Some(Decimal::from_parts(65, 0, 0, false, 6)),     // 0.000065
            3 => Some(Decimal::from_parts(60, 0, 0, false, 6)),     // 0.000060
            4 => Some(Decimal::from_parts(55, 0, 0, false, 6)),     // 0.000055
            5 => Some(Decimal::from_parts(50, 0, 0, false, 6)),     // 0.000050
            6 => Some(Decimal::from_parts(45, 0, 0, false, 6)),     // 0.000045
            _ => None,
        };
        if let Some(r) = rate {
            return Money::new(value.to_decimal() * r);
        }
        return Money::ZERO;
    }

    // Arbitrage funds: 0.25% < 30 days
    if lower.contains("arbitrage") {
        if diff_days < 30 {
            return Money::new(value.to_decimal() * Decimal::from_parts(25, 0, 0, false, 4));
        }
        return Money::ZERO;
    }

    // Parag Parikh Flexi Cap: 2% < 365d, 1% < 730d, 0% thereafter
    if lower.contains("parag parikh") && lower.contains("flexi") {
        if diff_days < 365 {
            return Money::new(value.to_decimal() * Decimal::from_parts(2, 0, 0, false, 2));
        }
        if diff_days < 730 {
            return Money::new(value.to_decimal() * Decimal::from_parts(1, 0, 0, false, 2));
        }
        return Money::ZERO;
    }

    // Overnight funds: 0%
    if lower.contains("overnight") {
        return Money::ZERO;
    }

    // Standard Equity rule: 1% if sold within 1 year (365 days)
    if is_equity(asset_type, asset_name) {
        if diff_days < HOLDING_DAYS_EQUITY_LTCG {
            return Money::new(value.to_decimal() * Decimal::from_parts(1, 0, 0, false, 2));
        }
        return Money::ZERO;
    }

    // Default Debt rule: 0.5% if sold within 90 days
    if diff_days < 90 {
        return Money::new(value.to_decimal() * Decimal::from_parts(5, 0, 0, false, 3));
    }

    Money::ZERO
}

fn holding_type_from_exact(kind: portfolio_exact::tax::HoldingKind) -> crate::tax::HoldingType {
    match kind {
        portfolio_exact::tax::HoldingKind::ShortTerm => crate::tax::HoldingType::ShortTerm,
        portfolio_exact::tax::HoldingKind::LongTerm => crate::tax::HoldingType::LongTerm,
    }
}

fn tax_type_from_exact(kind: portfolio_exact::tax::TaxKind) -> crate::tax::TaxType {
    match kind {
        portfolio_exact::tax::TaxKind::Stcg => crate::tax::TaxType::Stcg,
        portfolio_exact::tax::TaxKind::Ltcg => crate::tax::TaxType::Ltcg,
        portfolio_exact::tax::TaxKind::Slab => crate::tax::TaxType::Slab,
    }
}

/// Computes a single simulated-redemption lot using the exact kernels when
/// all inputs are in domain.
#[allow(clippy::too_many_arguments)]
fn simulate_lot_exact(
    asset_name: &str,
    asset_type: AssetType,
    lot: &crate::holdings::TaxLot,
    units_from_lot: Units,
    sell_date: NaiveDate,
    current_price: Nav,
    tax_slab: Decimal,
    grandfather_nav: Option<Nav>,
    exit_load_metadata: Option<&str>,
) -> Option<(crate::tax::RealizedGain, Money)> {
    let is_eq = is_equity(asset_type, asset_name);
    let exact_buy = civil_date_from_naive(lot.purchase_date)?;
    let exact_sell = civil_date_from_naive(sell_date)?;
    let exact_units = units_to_units4(units_from_lot)?;
    let exact_buy_nav = nav_to_nav4(lot.purchase_nav)?;
    let exact_sell_nav = nav_to_nav4(current_price)?;
    let slab = decimal_to_rate(tax_slab)?;
    let diff_days = (sell_date - lot.purchase_date).num_days().max(0);
    let rate = resolve_exit_load_rate(asset_name, asset_type, diff_days, exit_load_metadata)?;
    let exact_fmv = match grandfather_nav {
        Some(nav) => Some(nav_to_nav4(nav)?),
        None => None,
    };
    let numeric = exact_rules::simulate_sell_numeric(exact_rules::SellSimulationInput {
        is_equity: is_eq,
        buy_date: exact_buy,
        sell_date: exact_sell,
        units: exact_units,
        buy_nav: exact_buy_nav,
        sell_nav: exact_sell_nav,
        tax_slab: slab,
        grandfather_nav: exact_fmv,
        exit_load_rate: rate,
    })
    .ok()?;

    let asset_class = if is_eq {
        "Equity"
    } else if asset_type == AssetType::FixedDeposit {
        "Fixed Deposit"
    } else {
        "Debt"
    };
    let exit_load = paise_to_money(numeric.exit_load)?;
    let record = crate::tax::RealizedGain {
        asset_name: asset_name.to_string(),
        folio_number: None,
        isin: None,
        pan: None,
        asset_class: asset_class.to_string(),
        section: crate::tax::section_from_exact(numeric.tax_class.section_kind),
        buy_date: lot.purchase_date,
        sell_date,
        holding_period_days: numeric.tax_class.holding_days,
        holding_type: holding_type_from_exact(numeric.tax_class.holding_kind),
        units: units_from_lot,
        buy_nav: lot.purchase_nav,
        sell_nav: current_price,
        gross_consideration: paise_to_money(numeric.gross_consideration)?,
        cost_of_acquisition: lot.purchase_nav * units_from_lot,
        fmv_as_of_jan31_2018: nav4_to_nav(numeric.fmv_nav)?,
        total_fmv_jan31_2018: paise_to_money(numeric.total_fmv)?,
        deemed_cost_of_acquisition: paise_to_money(numeric.deemed_cost_of_acquisition)?,
        transfer_expenses: exit_load,
        gain: paise_to_money(numeric.gain)?,
        tax_type: tax_type_from_exact(numeric.tax_class.tax_kind),
        tax_rate: rate_to_decimal(numeric.tax_rate)?,
        tax_before_cess: paise_to_money(numeric.tax_before_cess)?,
        cess: paise_to_money(numeric.cess)?,
        estimated_tax: paise_to_money(numeric.estimated_tax)?,
        is_grandfathered: numeric.is_grandfathered,
        grandfathered_status: crate::tax::grandfathering::grandfathered_status(
            is_eq,
            lot.purchase_date,
            sell_date,
            numeric.is_grandfathered,
        ),
        advance_tax_quarter: Some(crate::tax::AdvanceTaxQuarter::from_date(sell_date)),
    };
    Some((record, exit_load))
}

/// Simulates a redemption across a raw transaction slice, enforcing lock-in, exit load, and FIFO lot depletion.
///
/// # Validation Checks:
/// 1. Verifies `units_to_sell <= total_active_units`. Returns [`PortfolioError::InsufficientUnits`] otherwise.
/// 2. For ELSS funds, checks `units_to_sell <= available_unlocked_units`. Returns [`PortfolioError::UnitsLocked`] otherwise.
/// 3. Depletes matched lots in FIFO order, computing per-lot exit loads and realized capital gains.
#[allow(clippy::too_many_arguments)]
pub fn simulate_sell_transactions_with_metadata(
    asset_name: &str,
    asset_type: AssetType,
    transactions: &[Transaction],
    units_to_sell: Units,
    sell_date: NaiveDate,
    current_price: Nav,
    tax_slab: Decimal,
    grandfather_nav: Option<Nav>,
    exit_load_metadata: Option<&str>,
) -> Result<SellSimulation, PortfolioError> {
    if units_to_sell <= Units::ZERO {
        return Err(PortfolioError::InvalidTransaction {
            reason: "units_to_sell must be greater than zero".to_string(),
        });
    }

    let (active_lots, _) = process_fifo_lots(transactions);
    let total_units: Units = active_lots.iter().map(|l| l.remaining_units).sum();

    if units_to_sell > total_units {
        return Err(PortfolioError::InsufficientUnits {
            available: total_units,
            requested: units_to_sell,
        });
    }

    if is_elss(asset_name) {
        let locked_units = get_locked_units(asset_name, transactions, sell_date);
        let available_units = total_units - locked_units;

        if units_to_sell > available_units {
            return Err(PortfolioError::UnitsLocked {
                available: available_units,
                locked: locked_units,
            });
        }
    }

    let mut remaining_to_sell = units_to_sell;
    let mut matched_lots = Vec::new();
    let mut total_gain = Money::ZERO;
    let mut taxable_gain = Money::ZERO;
    let mut estimated_tax = Money::ZERO;
    let mut total_exit_load = Money::ZERO;

    for lot in &active_lots {
        if remaining_to_sell <= Units::ZERO {
            break;
        }

        let units_from_lot = remaining_to_sell.min(lot.remaining_units);
        let lot_value = units_from_lot * current_price;
        let (gain_record, lot_exit_load) = if let Some(exact_result) = simulate_lot_exact(
            asset_name,
            asset_type,
            lot,
            units_from_lot,
            sell_date,
            current_price,
            tax_slab,
            grandfather_nav,
            exit_load_metadata,
        ) {
            exact_result
        } else {
            let buy_lot = BuyLot::new(
                lot.purchase_date,
                units_from_lot,
                lot.purchase_nav,
                units_from_lot * lot.purchase_nav,
            );
            let lot_exit_load = get_exit_load(
                asset_name,
                asset_type,
                lot.purchase_date,
                sell_date,
                lot_value,
                exit_load_metadata,
            );
            let gain_record = calculate_gain_with_expenses(
                asset_name,
                asset_type,
                &buy_lot,
                units_from_lot,
                current_price,
                sell_date,
                tax_slab,
                grandfather_nav,
                lot_exit_load,
            );
            (gain_record, lot_exit_load)
        };
        total_exit_load += lot_exit_load;

        total_gain += gain_record.gain;
        if gain_record.gain.is_positive() {
            taxable_gain += gain_record.gain;
        }
        estimated_tax += gain_record.estimated_tax;
        matched_lots.push(gain_record);

        remaining_to_sell -= units_from_lot;
    }

    let estimated_value = units_to_sell * current_price;

    Ok(SellSimulation {
        asset_name: asset_name.to_string(),
        units_to_sell,
        estimated_value,
        total_gain,
        taxable_gain,
        estimated_tax,
        exit_load: total_exit_load,
        matched_lots,
    })
}

/// Backward-compatible wrapper defaulting exit load metadata to None.
#[allow(clippy::too_many_arguments)]
pub fn simulate_sell_transactions(
    asset_name: &str,
    asset_type: AssetType,
    transactions: &[Transaction],
    units_to_sell: Units,
    sell_date: NaiveDate,
    current_price: Nav,
    tax_slab: Decimal,
    grandfather_nav: Option<Nav>,
) -> Result<SellSimulation, PortfolioError> {
    simulate_sell_transactions_with_metadata(
        asset_name,
        asset_type,
        transactions,
        units_to_sell,
        sell_date,
        current_price,
        tax_slab,
        grandfather_nav,
        None,
    )
}

/// Simulates selling units from a folio, enforcing ELSS lock-in checks and FIFO lot matching.
pub fn simulate_sell(
    folio: &Folio,
    units_to_sell: Units,
    sell_date: NaiveDate,
    current_price: Nav,
    tax_slab: Decimal,
) -> Result<SellSimulation, PortfolioError> {
    simulate_sell_transactions(
        &folio.asset_name,
        folio.asset_type,
        &folio.transactions,
        units_to_sell,
        sell_date,
        current_price,
        tax_slab,
        None,
    )
}

#[cfg(test)]
mod legacy_coverage_tests {
    use super::*;
    use chrono::Duration;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("valid date")
    }

    #[test]
    fn legacy_rules_and_exit_load_paths() {
        assert!(is_elss("ELSS Tax Saver \u{00e9}"));
        assert!(!is_elss("Liquid Fund \u{00e9}"));

        for (asset_type, _expected) in [
            (AssetType::FixedDeposit, false),
            (AssetType::Epf, false),
            (AssetType::Ppf, false),
            (AssetType::Sgb, false),
            (AssetType::PhysicalGold, false),
        ] {
            let _ = is_equity(asset_type, "Some Asset");
        }
        assert!(is_equity(AssetType::Stock, "Stock \u{00e9}"));
        assert!(is_equity(
            AssetType::MutualFund,
            "HDFC Equity Fund \u{00e9}"
        ));
        assert!(!is_equity(AssetType::Epf, "EPF \u{00e9}"));

        assert_eq!(
            elss_lock_in_expiry_legacy(date(2020, 2, 29)),
            date(2023, 2, 28)
        );
        assert_eq!(
            elss_lock_in_expiry_legacy(date(2020, 5, 10)),
            date(2023, 5, 10)
        );
        assert_eq!(
            get_locked_units("Debt Fund", &[], date(2024, 1, 1)),
            Units::ZERO
        );

        assert_eq!(
            parse_exit_load_from_metadata("1% within 365 days", 100),
            Some(Decimal::from_str("0.01").unwrap())
        );
        assert_eq!(
            parse_exit_load_from_metadata("1% within 365 days", 400),
            Some(Decimal::ZERO)
        );
        assert_eq!(
            parse_exit_load_from_metadata("0.5% within 90 days, 0.2% within 180 days", 100),
            Some(Decimal::from_str("0.002").unwrap())
        );

        assert_eq!(
            resolve_exit_load_rate("Stock", AssetType::Stock, 10, None),
            Some(portfolio_exact::arithmetic::Rate {
                numerator: 0,
                denominator: 1
            })
        );
        assert_eq!(
            resolve_exit_load_rate(
                "Liquid Fund",
                AssetType::MutualFund,
                2,
                Some("0.5% within 7 days")
            ),
            Some(portfolio_exact::arithmetic::Rate {
                numerator: 1,
                denominator: 200
            })
        );
    }

    #[test]
    fn legacy_exit_load_schedule_branches() {
        let value = Money::from_str("10000").unwrap();
        let buy = date(2023, 1, 1);
        let at = |days: i64| buy + Duration::days(days);
        assert_eq!(
            get_exit_load_legacy("Stock", AssetType::Stock, buy, at(10), value, None),
            Money::ZERO
        );
        assert_eq!(
            get_exit_load_legacy("EPF", AssetType::Epf, buy, at(10), value, None),
            Money::ZERO
        );
        assert_eq!(
            get_exit_load_legacy(
                "Debt Fund",
                AssetType::MutualFund,
                buy,
                at(10),
                value,
                Some("1% within 365 days")
            ),
            Money::from_str("100").unwrap()
        );
        assert_eq!(
            get_exit_load_legacy("ELSS Fund", AssetType::MutualFund, buy, at(10), value, None),
            Money::ZERO
        );
        assert_eq!(
            get_exit_load_legacy(
                "Overnight Fund",
                AssetType::MutualFund,
                buy,
                at(0),
                value,
                None
            ),
            Money::ZERO
        );
        for days in [0_i64, 1, 2, 3, 4, 5, 6, 10] {
            let _ = get_exit_load_legacy(
                "Liquid Fund",
                AssetType::MutualFund,
                buy,
                at(days),
                value,
                None,
            );
        }
        let _ = get_exit_load_legacy(
            "Arbitrage Fund",
            AssetType::MutualFund,
            buy,
            at(10),
            value,
            None,
        );
        let _ = get_exit_load_legacy(
            "Arbitrage Fund",
            AssetType::MutualFund,
            buy,
            at(40),
            value,
            None,
        );
        for days in [100_i64, 400, 800] {
            let _ = get_exit_load_legacy(
                "Parag Parikh Flexi Cap",
                AssetType::MutualFund,
                buy,
                at(days),
                value,
                None,
            );
        }
        for days in [100_i64, 500] {
            let _ = get_exit_load_legacy(
                "HDFC Equity Fund",
                AssetType::MutualFund,
                buy,
                at(days),
                value,
                None,
            );
        }
        for days in [30_i64, 100] {
            let _ = get_exit_load_legacy(
                "Debt Fund",
                AssetType::MutualFund,
                buy,
                at(days),
                value,
                None,
            );
        }

        let _ = get_exit_load(
            "HDFC Equity Fund",
            AssetType::MutualFund,
            buy,
            at(100),
            value,
            Some("unparseable metadata"),
        );

        assert_eq!(
            tax_type_from_exact(portfolio_exact::tax::TaxKind::Slab),
            crate::tax::TaxType::Slab
        );

        let units = Units::from_str("100").unwrap();
        let lot = crate::holdings::TaxLot::new(
            date(2020, 1, 1),
            units,
            Nav::from_str("100").unwrap(),
            Money::from_str("10000").unwrap(),
        );
        let fixed_deposit = simulate_lot_exact(
            "Fixed Deposit",
            AssetType::FixedDeposit,
            &lot,
            units,
            date(2023, 6, 1),
            Nav::from_str("110").unwrap(),
            Decimal::from_str("0.30").unwrap(),
            Some(Nav::from_str("105").unwrap()),
            None,
        )
        .expect("exact simulation");
        assert_eq!(fixed_deposit.0.asset_class, "Fixed Deposit");

        let debt = simulate_lot_exact(
            "Debt Fund",
            AssetType::MutualFund,
            &lot,
            units,
            date(2021, 6, 1),
            Nav::from_str("110").unwrap(),
            Decimal::from_str("0.30").unwrap(),
            None,
            None,
        )
        .expect("exact debt simulation");
        assert_eq!(debt.0.asset_class, "Debt");
    }
}

#[cfg(test)]
mod conformance_proptests {
    use super::*;
    use chrono::Duration;
    use proptest::prelude::*;

    const ASSET_NAMES: &[&str] = &[
        "Parag Parikh Flexi Cap Fund",
        "HDFC Liquid Fund",
        "Axis Arbitrage Fund",
        "SBI Equity Fund",
        "Unknown Debt Fund",
    ];

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

        /// Exact exit load agrees with the legacy path whenever the exact path
        /// is in domain. Metadata parsing stays covered by the existing branch
        /// tests, so `metadata` is fixed to `None` here.
        #[test]
        fn proptest_conformance_exit_load(
            buy_days in 0_i64..2_000,
            sell_days in 0_i64..2_000,
            value in 1_i64..10_000_000,
            name_index in 0_usize..ASSET_NAMES.len(),
        ) {
            let base = NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
            let buy = base + Duration::days(buy_days);
            let sell = base + Duration::days(sell_days);
            let value = Money::new(Decimal::from_i128_with_scale(i128::from(value), 2));
            let name = ASSET_NAMES[name_index];
            let exact = get_exit_load_exact(name, AssetType::MutualFund, buy, sell, value, None);
            prop_assume!(exact.is_some());
            let legacy = get_exit_load_legacy(name, AssetType::MutualFund, buy, sell, value, None);
            prop_assert_eq!(exact.unwrap(), legacy);
        }
    }
}

#[cfg(test)]
mod conformance_proptests_elss {
    use super::*;
    use chrono::Duration;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

        /// The exact ELSS expiry agrees with the legacy chrono path for every
        /// purchase date, including leap days.
        #[test]
        fn proptest_conformance_elss_expiry(days in 0_i64..11_000) {
            let base = NaiveDate::from_ymd_opt(2001, 1, 1).unwrap();
            let purchase = base + Duration::days(days);
            prop_assert_eq!(elss_lock_in_expiry(purchase), elss_lock_in_expiry_legacy(purchase));
        }
    }
}
