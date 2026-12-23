#![cfg(kani)]
#![allow(unreachable_pub)]
//! Cross-domain Kani scenario adapters for mock portfolios, differential parity,
//! and remaining defensive scenarios.
//!
//! Every adapter composes production `portfolio_exact` kernels (FIFO replay,
//! statutory tax classification, loss set-off, performance guardrails, ELSS
//! rules, X-Ray allocation, and allocation-free decision kernels). No decimal,
//! chrono, serde, formatting, or allocating code is reachable.

use portfolio_exact::arithmetic::{
    KernelError, Nav4, Paise, Rate, Units4, apply_rate, nav_times_units,
};
use portfolio_exact::date::{CivilDate, days_between};
use portfolio_exact::decision::{
    AssetKind, CasTxType, find_owned_profile_index, has_regular_plan_drag,
    has_scheme_proliferation, has_single_stock_concentration, is_domestic_equity_name,
    is_elss_name, is_equity_for_asset, normalize_cas_tx_type, profile_owned_by,
};
use portfolio_exact::fifo::{
    FifoSummary, KernelDepletion, KernelLot, KernelTransaction, replay_lots_in_place,
    resolve_balance_latest_units, suppress_fractional_dust,
};
use portfolio_exact::performance::{
    CashFlowDirection, XirrGuardDecision, absolute_return_ratio, external_cash_flow,
    post_tax_value, xirr_guard,
};
use portfolio_exact::tax::rules::is_lot_locked;
use portfolio_exact::tax::{
    BUDGET_2024_DATE, CESS_RATE, HoldingKind, RATE_DEBT_LTCG_POST_BUDGET,
    RATE_DEBT_LTCG_PRE_BUDGET, RATE_EQUITY_LTCG_POST_BUDGET, RATE_EQUITY_LTCG_PRE_BUDGET,
    RATE_EQUITY_STCG_POST_BUDGET, RATE_EQUITY_STCG_PRE_BUDGET, TaxKind, TaxSectionKind,
    apply_capital_loss_set_off_with_slab, calculate_gain_with_expenses, classify,
    compute_deemed_cost,
};
use portfolio_exact::xray::normalize_four;

const MAX_TRANSACTIONS: usize = 16;
const MAX_DEPLETIONS: usize = 32;

fn ratio_matches(actual: Rate, expected_num: i128, expected_den: i128) -> bool {
    actual.numerator == expected_num && actual.denominator == expected_den
        || actual
            .numerator
            .checked_mul(expected_den)
            .zip(expected_num.checked_mul(actual.denominator))
            .is_some_and(|(left, right)| left == right)
}

fn replay_summary(transactions: &[KernelTransaction]) -> Option<FifoSummary> {
    if transactions.len() > MAX_TRANSACTIONS {
        return None;
    }
    let mut lots = [KernelLot::EMPTY; MAX_TRANSACTIONS];
    let mut depletions = [KernelDepletion::EMPTY; MAX_DEPLETIONS];
    replay_lots_in_place(transactions, &mut lots, &mut depletions).ok()
}

fn latest_units(transactions: &[KernelTransaction], summary: FifoSummary) -> Option<Units4> {
    match resolve_balance_latest_units(transactions) {
        Ok(Some(value)) => Some(value),
        Ok(None) => Some(suppress_fractional_dust(summary.remaining_units)),
        Err(_) => None,
    }
}

fn sum_active_lot_cost(lots: &[KernelLot], lot_count: usize) -> Option<Paise> {
    let mut total = 0_i128;
    for lot in &lots[..lot_count] {
        if lot.remaining_units == 0 {
            continue;
        }
        let cost = nav_times_units(lot.remaining_units, lot.purchase_nav).ok()?;
        total = total.checked_add(cost)?;
    }
    Some(total)
}

struct MetricsSummary {
    latest: Units4,
    invested: Paise,
    current: Paise,
    gain: Paise,
    lot_count: usize,
}

fn compute_metrics(
    transactions: &[KernelTransaction],
    current_nav: Nav4,
) -> Option<MetricsSummary> {
    if transactions.len() > MAX_TRANSACTIONS {
        return None;
    }
    let mut lots = [KernelLot::EMPTY; MAX_TRANSACTIONS];
    let mut depletions = [KernelDepletion::EMPTY; MAX_DEPLETIONS];
    let summary = replay_lots_in_place(transactions, &mut lots, &mut depletions).ok()?;
    let latest = latest_units(transactions, summary)?;
    let invested = if latest <= 0 {
        0
    } else if summary.remaining_units > 0 {
        sum_active_lot_cost(&lots, summary.lot_count)?
    } else {
        0
    };
    let current = if latest <= 0 {
        0
    } else {
        nav_times_units(latest, current_nav).ok()?
    };
    let gain = current.checked_sub(invested)?;
    Some(MetricsSummary {
        latest,
        invested,
        current,
        gain,
        lot_count: summary.lot_count,
    })
}

fn assert_fifo_metrics(
    transactions: &[KernelTransaction],
    current_nav: Nav4,
    expected_latest_units: Units4,
    expected_invested: Paise,
    expected_current: Paise,
    expected_total_gain: Paise,
    expected_ratio_num: i128,
    expected_ratio_den: i128,
    expected_lot_count: usize,
) {
    let metrics = match compute_metrics(transactions, current_nav) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    assert!(metrics.latest == expected_latest_units);
    assert!(metrics.invested == expected_invested);
    assert!(metrics.current == expected_current);
    assert!(metrics.gain == expected_total_gain);
    assert!(metrics.lot_count == expected_lot_count);
    let ratio = match absolute_return_ratio(metrics.invested, metrics.current) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(ratio_matches(ratio, expected_ratio_num, expected_ratio_den));
}

/// Checks one latest-units resolution projection against the FIFO/balance kernels.
pub fn check_latest_units_case(transactions: &[KernelTransaction], expected_latest_units: Units4) {
    let summary = match replay_summary(transactions) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    let latest = match latest_units(transactions, summary) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    assert!(latest == expected_latest_units);
}

/// Checks one FIFO valuation projection scenario against exact kernels.
#[allow(clippy::too_many_arguments)]
pub fn check_fifo_metrics_case(
    transactions: &[KernelTransaction],
    current_nav: Nav4,
    expected_latest_units: Units4,
    expected_invested: Paise,
    expected_current: Paise,
    expected_total_gain: Paise,
    expected_ratio_num: i128,
    expected_ratio_den: i128,
    expected_lot_count: usize,
) {
    assert_fifo_metrics(
        transactions,
        current_nav,
        expected_latest_units,
        expected_invested,
        expected_current,
        expected_total_gain,
        expected_ratio_num,
        expected_ratio_den,
        expected_lot_count,
    );
}

/// Checks one consolidated two-folio scheme projection.
#[allow(clippy::too_many_arguments)]
pub fn check_consolidation_case(
    transactions_a: &[KernelTransaction],
    transactions_b: &[KernelTransaction],
    current_nav: Nav4,
    expected_units_a: Units4,
    expected_invested_a: Paise,
    expected_current_a: Paise,
    expected_lots_a: usize,
    expected_units_b: Units4,
    expected_invested_b: Paise,
    expected_current_b: Paise,
    expected_lots_b: usize,
    expected_total_units: Units4,
    expected_total_invested: Paise,
    expected_total_current: Paise,
    expected_total_gain: Paise,
) {
    let metrics_a = match compute_metrics(transactions_a, current_nav) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    let metrics_b = match compute_metrics(transactions_b, current_nav) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    assert!(metrics_a.latest == expected_units_a);
    assert!(metrics_a.invested == expected_invested_a);
    assert!(metrics_a.current == expected_current_a);
    assert!(metrics_a.lot_count == expected_lots_a);
    assert!(metrics_b.latest == expected_units_b);
    assert!(metrics_b.invested == expected_invested_b);
    assert!(metrics_b.current == expected_current_b);
    assert!(metrics_b.lot_count == expected_lots_b);
    let total_units = match metrics_a.latest.checked_add(metrics_b.latest) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    let total_invested = match metrics_a.invested.checked_add(metrics_b.invested) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    let total_current = match metrics_a.current.checked_add(metrics_b.current) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    let total_gain = match total_current.checked_sub(total_invested) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    assert!(total_units == expected_total_units);
    assert!(total_invested == expected_total_invested);
    assert!(total_current == expected_total_current);
    assert!(total_gain == expected_total_gain);
}

/// Checks one exact unrealized-tax and post-tax valuation projection.
#[allow(clippy::too_many_arguments)]
pub fn check_metrics_tax_case(
    transactions: &[KernelTransaction],
    as_of: CivilDate,
    current_nav: Nav4,
    tax_slab: Rate,
    is_equity: bool,
    expected_estimated_tax: Paise,
    expected_post_tax_value: Paise,
    expected_post_tax_ratio_num: i128,
    expected_post_tax_ratio_den: i128,
) {
    let mut lots = [KernelLot::EMPTY; MAX_TRANSACTIONS];
    let mut depletions = [KernelDepletion::EMPTY; MAX_DEPLETIONS];
    let summary = match replay_lots_in_place(transactions, &mut lots, &mut depletions) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let latest = match latest_units(transactions, summary) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    let invested = if latest <= 0 {
        0
    } else if summary.remaining_units > 0 {
        match sum_active_lot_cost(&lots, summary.lot_count) {
            Some(value) => value,
            None => {
                assert!(false);
                return;
            }
        }
    } else {
        0
    };
    let current = if latest <= 0 {
        0
    } else {
        match nav_times_units(latest, current_nav) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        }
    };
    let mut u_stcg: Paise = 0;
    let mut u_ltcg: Paise = 0;
    let mut u_slab: Paise = 0;
    for lot in &lots[..summary.lot_count] {
        if lot.remaining_units <= 0 {
            continue;
        }
        let deemed = match compute_deemed_cost(
            lot.purchase_date,
            as_of,
            lot.remaining_units,
            lot.purchase_nav,
            current_nav,
            None,
            is_equity,
            false,
        ) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
        let current_val = match nav_times_units(lot.remaining_units, current_nav) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
        let gain = match current_val.checked_sub(deemed.deemed_cost) {
            Some(value) => value,
            None => {
                assert!(false);
                return;
            }
        };
        let tax_class = match classify(is_equity, lot.purchase_date, as_of, tax_slab) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
        match tax_class.tax_kind {
            TaxKind::Stcg => u_stcg += gain,
            TaxKind::Ltcg => u_ltcg += gain,
            TaxKind::Slab => u_slab += gain,
        }
    }
    let (t_stcg, t_ltcg, t_slab) =
        match apply_capital_loss_set_off_with_slab(u_stcg, u_ltcg, u_slab) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
    let post_budget = as_of >= BUDGET_2024_DATE;
    let stcg_rate = if is_equity {
        if post_budget {
            RATE_EQUITY_STCG_POST_BUDGET
        } else {
            RATE_EQUITY_STCG_PRE_BUDGET
        }
    } else {
        tax_slab
    };
    let ltcg_rate = if is_equity {
        if post_budget {
            RATE_EQUITY_LTCG_POST_BUDGET
        } else {
            RATE_EQUITY_LTCG_PRE_BUDGET
        }
    } else if post_budget {
        RATE_DEBT_LTCG_POST_BUDGET
    } else {
        RATE_DEBT_LTCG_PRE_BUDGET
    };
    let mut tax_before: Paise = 0;
    if t_stcg > 0 {
        tax_before += match apply_rate(t_stcg, stcg_rate) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
    }
    if t_ltcg > 0 {
        tax_before += match apply_rate(t_ltcg, ltcg_rate) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
    }
    if t_slab > 0 {
        tax_before += match apply_rate(t_slab, tax_slab) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
    }
    let estimated_tax = if tax_before <= 0 {
        0
    } else {
        let cess = match apply_rate(tax_before, CESS_RATE) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
        tax_before + cess
    };
    let post_tax = match post_tax_value(current, estimated_tax) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let post_ratio = match absolute_return_ratio(invested, post_tax) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(estimated_tax == expected_estimated_tax);
    assert!(post_tax == expected_post_tax_value);
    assert!(ratio_matches(
        post_ratio,
        expected_post_tax_ratio_num,
        expected_post_tax_ratio_den
    ));
}

/// Checks one XIRR guardrail branch projection from fixture transactions.
#[allow(clippy::too_many_arguments)]
pub fn check_guard_case(
    transactions: &[KernelTransaction],
    directions: &[CashFlowDirection],
    as_of: CivilDate,
    current_value: Paise,
    expected_holding_days: i64,
    expected_total_invested: Paise,
    expected_total_redeemed: Paise,
    expected_decision: XirrGuardDecision,
) {
    assert!(transactions.len() == directions.len());
    assert!(transactions.len() <= MAX_TRANSACTIONS);
    let mut total_invested: Paise = 0;
    let mut total_redeemed: Paise = 0;
    let mut first_date: Option<CivilDate> = None;
    let mut last_date: Option<CivilDate> = None;
    for (transaction, direction) in transactions.iter().zip(directions.iter()) {
        let flow = match external_cash_flow(transaction.amount, *direction) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
        if flow < 0 {
            let magnitude = match flow.checked_neg() {
                Some(value) => value,
                None => {
                    assert!(false);
                    return;
                }
            };
            total_invested = match total_invested.checked_add(magnitude) {
                Some(value) => value,
                None => {
                    assert!(false);
                    return;
                }
            };
        } else if flow > 0 {
            total_redeemed = match total_redeemed.checked_add(flow) {
                Some(value) => value,
                None => {
                    assert!(false);
                    return;
                }
            };
        }
        first_date = Some(match first_date {
            Some(existing) if existing <= transaction.date => existing,
            _ => transaction.date,
        });
        last_date = Some(match last_date {
            Some(existing) if existing >= transaction.date => existing,
            _ => transaction.date,
        });
    }
    if current_value > 0 {
        total_redeemed = match total_redeemed.checked_add(current_value) {
            Some(value) => value,
            None => {
                assert!(false);
                return;
            }
        };
        last_date = Some(match last_date {
            Some(existing) if existing >= as_of => existing,
            _ => as_of,
        });
    }
    let (Some(first_date), Some(last_date)) = (first_date, last_date) else {
        assert!(false);
        return;
    };
    let days = match days_between(first_date, last_date) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(days == expected_holding_days);
    assert!(total_invested == expected_total_invested);
    assert!(total_redeemed == expected_total_redeemed);
    assert!(xirr_guard(days, total_invested, total_redeemed) == expected_decision);
}

/// Checks realized capital-gain totals and optional per-bucket projections.
#[allow(clippy::too_many_arguments)]
pub fn check_realized_tax_case(
    transactions: &[KernelTransaction],
    is_equity: bool,
    tax_slab: Rate,
    expected_total: Paise,
    expected_stcg: Option<Paise>,
    expected_ltcg: Option<Paise>,
    expected_slab: Option<Paise>,
) {
    let mut lots = [KernelLot::EMPTY; MAX_TRANSACTIONS];
    let mut depletions = [KernelDepletion::EMPTY; MAX_DEPLETIONS];
    let summary = match replay_lots_in_place(transactions, &mut lots, &mut depletions) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let mut stcg: Paise = 0;
    let mut ltcg: Paise = 0;
    let mut slab: Paise = 0;
    for depletion in &depletions[..summary.depletion_count] {
        let gain = match calculate_gain_with_expenses(
            is_equity,
            depletion.lot_purchase_date,
            depletion.redemption_date,
            depletion.units,
            depletion.purchase_nav,
            depletion.redemption_nav,
            tax_slab,
            None,
            0,
            false,
        ) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        };
        match gain.tax_class.tax_kind {
            TaxKind::Stcg => stcg += gain.gain,
            TaxKind::Ltcg => ltcg += gain.gain,
            TaxKind::Slab => slab += gain.gain,
        }
    }
    let total = match stcg
        .checked_add(ltcg)
        .and_then(|value| value.checked_add(slab))
    {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    assert!(total == expected_total);
    if let Some(value) = expected_stcg {
        assert!(stcg == value);
    }
    if let Some(value) = expected_ltcg {
        assert!(ltcg == value);
    }
    if let Some(value) = expected_slab {
        assert!(slab == value);
    }
}

/// Checks one single-lot capital-gain and statutory tax projection.
#[allow(clippy::too_many_arguments)]
pub fn check_gain_case(
    is_equity: bool,
    buy_date: CivilDate,
    sell_date: CivilDate,
    units: Units4,
    buy_nav: Nav4,
    sell_nav: Nav4,
    tax_slab: Rate,
    grandfather_nav: Option<Nav4>,
    transfer_expenses: Paise,
    is_bonus: bool,
    is_anchor: bool,
    expected_is_grandfathered: bool,
    expected_gross: Paise,
    expected_deemed_cost: Paise,
    expected_gain: Paise,
    expected_tax_before_cess: Paise,
    expected_cess: Paise,
    expected_estimated_tax: Paise,
    expected_holding_kind: HoldingKind,
    expected_tax_kind: TaxKind,
    expected_section: TaxSectionKind,
    expected_tax_rate: Rate,
) {
    let actual_nav = if is_bonus { 0 } else { buy_nav };
    let result = match calculate_gain_with_expenses(
        is_equity,
        buy_date,
        sell_date,
        units,
        actual_nav,
        sell_nav,
        tax_slab,
        grandfather_nav,
        transfer_expenses,
        is_anchor,
    ) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(result.is_grandfathered == expected_is_grandfathered);
    assert!(result.gross_consideration == expected_gross);
    assert!(result.deemed_cost_of_acquisition == expected_deemed_cost);
    assert!(result.gain == expected_gain);
    assert!(result.tax_before_cess == expected_tax_before_cess);
    assert!(result.cess == expected_cess);
    assert!(result.estimated_tax == expected_estimated_tax);
    assert!(result.tax_class.holding_kind == expected_holding_kind);
    assert!(result.tax_class.tax_kind == expected_tax_kind);
    assert!(result.tax_class.section_kind == expected_section);
    assert!(result.tax_rate == expected_tax_rate);
}

/// Checks one ELSS lock-in classification and redemption-allowance projection.
#[allow(clippy::too_many_arguments)]
pub fn check_elss_case(
    asset_name: &[u8],
    transactions: &[KernelTransaction],
    as_of: CivilDate,
    current_nav: Nav4,
    expected_is_elss: bool,
    expected_total_units: Units4,
    expected_locked_units: Units4,
    expected_unlocked_units: Units4,
    first_sell_units: Units4,
    expected_first_allowed: bool,
    expected_first_estimated_value: Paise,
    second_sell_units: Units4,
    expected_second_allowed: bool,
) {
    let is_elss = is_elss_name(asset_name);
    let summary = match replay_summary(transactions) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    let total = match latest_units(transactions, summary) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    let mut lots = [KernelLot::EMPTY; MAX_TRANSACTIONS];
    let mut depletions = [KernelDepletion::EMPTY; MAX_DEPLETIONS];
    let replay = match replay_lots_in_place(transactions, &mut lots, &mut depletions) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let mut locked: Units4 = 0;
    for lot in &lots[..replay.lot_count] {
        if lot.remaining_units > 0 {
            let is_locked = match is_lot_locked(lot.purchase_date, as_of) {
                Ok(value) => value,
                Err(_) => {
                    assert!(false);
                    return;
                }
            };
            if is_locked {
                locked += lot.remaining_units;
            }
        }
    }
    let unlocked = total - locked;
    let allowed = |request: Units4| -> bool {
        if request <= 0 {
            false
        } else if request > total {
            false
        } else if is_elss && request > unlocked {
            false
        } else {
            true
        }
    };
    let first_allowed = allowed(first_sell_units);
    let second_allowed = allowed(second_sell_units);
    let first_value = if first_allowed {
        match nav_times_units(first_sell_units, current_nav) {
            Ok(value) => value,
            Err(_) => {
                assert!(false);
                return;
            }
        }
    } else {
        0
    };
    assert!(is_elss == expected_is_elss);
    assert!(total == expected_total_units);
    assert!(locked == expected_locked_units);
    assert!(unlocked == expected_unlocked_units);
    assert!(first_allowed == expected_first_allowed);
    assert!(first_value == expected_first_estimated_value);
    assert!(second_allowed == expected_second_allowed);
}

/// Checks one allocation-free equity-name decision projection.
pub fn check_asset_equity_decision(kind: AssetKind, name_bytes: &[u8], expected: bool) {
    assert!(is_equity_for_asset(kind, name_bytes) == expected);
}

/// Checks one pure domestic-equity keyword decision.
pub fn check_domestic_equity_decision(name_bytes: &[u8], expected: bool) {
    assert!(is_domestic_equity_name(name_bytes) == expected);
}

/// Checks one pure ELSS scheme decision.
pub fn check_elss_scheme_decision(kind: AssetKind, name_bytes: &[u8], expected: bool) {
    let actual = kind == AssetKind::MutualFund && is_elss_name(name_bytes);
    assert!(actual == expected);
}

/// Checks one pure CAS transaction-type decision.
pub fn check_cas_tx_type_decision(raw_bytes: &[u8], expected: CasTxType) {
    assert!(normalize_cas_tx_type(raw_bytes) == expected);
}

/// Checks one asset-kind flag projection.
pub fn check_asset_kind_case(
    kind: AssetKind,
    expected_equity: bool,
    expected_alternative: bool,
    expected_gold: bool,
) {
    assert!(kind.is_equity() == expected_equity);
    assert!(kind.is_alternative() == expected_alternative);
    assert!(kind.is_gold() == expected_gold);
}

/// Checks pure insight decision projections through exact predicate helpers.
pub fn check_insight_case(
    max_single_stock_pct: f64,
    active_scheme_count: usize,
    expected_regular_drag: bool,
    expected_concentration: bool,
    expected_proliferation: bool,
    regular_plan_positive: bool,
    savings_positive: bool,
) {
    assert!(
        has_regular_plan_drag(regular_plan_positive, savings_positive) == expected_regular_drag
    );
    assert!(has_single_stock_concentration(max_single_stock_pct) == expected_concentration);
    assert!(has_scheme_proliferation(active_scheme_count) == expected_proliferation);
}

/// Checks tenant-isolated profile deletion resolution and post-delete isolation.
#[allow(clippy::too_many_arguments)]
pub fn check_profile_deletion_case(
    profile_ids: &[&str],
    user_ids: &[&str],
    target_profile_id: &str,
    target_user_id: &str,
    expected_deleted_index: Option<usize>,
    expected_remaining_for_user: &[&str],
    expected_other_present_id: &str,
) {
    assert!(profile_ids.len() == user_ids.len());
    let actual = find_owned_profile_index(profile_ids, user_ids, target_profile_id, target_user_id);
    assert!(actual == expected_deleted_index);
    assert!(profile_owned_by(
        target_profile_id,
        target_user_id,
        target_profile_id,
        target_user_id
    ));
    for (index, (profile_id, user_id)) in profile_ids.iter().zip(user_ids.iter()).enumerate() {
        if Some(index) == actual {
            continue;
        }
        assert!(!profile_owned_by(
            profile_id,
            user_id,
            target_profile_id,
            target_user_id
        ));
    }
    let mut remaining_index = 0;
    for (index, (profile_id, user_id)) in profile_ids.iter().zip(user_ids.iter()).enumerate() {
        if Some(index) == actual {
            continue;
        }
        if *user_id == target_user_id {
            assert!(remaining_index < expected_remaining_for_user.len());
            assert!(*profile_id == expected_remaining_for_user[remaining_index]);
            remaining_index += 1;
        }
    }
    assert!(remaining_index == expected_remaining_for_user.len());
    let mut other_present = false;
    for (index, profile_id) in profile_ids.iter().enumerate() {
        if Some(index) == actual {
            continue;
        }
        if *profile_id == expected_other_present_id {
            other_present = true;
        }
    }
    assert!(other_present);
    if let Some(index) = actual {
        assert!(profile_ids[index] == target_profile_id);
    }
}

/// Checks one statutory ELSS lot lock-in decision.
pub fn check_lot_lock_decision(purchase_date: CivilDate, as_of: CivilDate, expected: bool) {
    match is_lot_locked(purchase_date, as_of) {
        Ok(locked) => assert!(locked == expected),
        Err(_) => assert!(false),
    }
}

/// Checks one four-way allocation normalization projection mirroring the
/// production 4-decimal scaling of `AssetAllocationBreakdown::normalize`.
pub fn check_allocation_case(
    components: [i128; 4],
    expected_numerators: [i128; 4],
    expected_denominator: i128,
    expected_total_numerator: i128,
) {
    let scaled =
        match components
            .iter()
            .enumerate()
            .try_fold([0_i128; 4], |mut out, (index, component)| {
                out[index] = component.checked_mul(10_000)?;
                Some(out)
            }) {
            Some(value) => value,
            None => {
                assert!(false);
                return;
            }
        };
    let rates = match normalize_four(scaled) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    for (index, rate) in rates.iter().enumerate() {
        let left = match rate.numerator.checked_mul(expected_denominator) {
            Some(value) => value,
            None => {
                assert!(false);
                return;
            }
        };
        let right = match expected_numerators[index].checked_mul(rate.denominator) {
            Some(value) => value,
            None => {
                assert!(false);
                return;
            }
        };
        assert!(left == right);
    }
    let mut sum_num: i128 = 0;
    let mut sum_den: i128 = 1;
    for rate in rates {
        let new_num = match sum_num.checked_mul(rate.denominator).and_then(|left| {
            rate.numerator
                .checked_mul(sum_den)
                .and_then(|right| left.checked_add(right))
        }) {
            Some(value) => value,
            None => {
                assert!(false);
                return;
            }
        };
        let new_den = match sum_den.checked_mul(rate.denominator) {
            Some(value) => value,
            None => {
                assert!(false);
                return;
            }
        };
        sum_num = new_num;
        sum_den = new_den;
    }
    assert!(sum_num == expected_total_numerator * sum_den);
}

/// Bounded property: a resolved deletion index is in bounds, owned, and the
/// first such match; a `None` result means no index is owned.
#[kani::proof]
#[kani::unwind(8)]
fn property_profile_deletion_cascade_bounded() {
    let profile_ids: [&str; 4] = ["p0", "p1", "p0", "p2"];
    let user_ids: [&str; 4] = ["u0", "u1", "u1", "u0"];
    let target_profile: u8 = kani::any();
    let target_user: u8 = kani::any();
    kani::assume(target_profile < 4);
    kani::assume(target_user < 2);
    let target_profile_id = profile_ids[usize::from(target_profile)];
    let target_user_id = if target_user == 0 { "u0" } else { "u1" };
    match find_owned_profile_index(&profile_ids, &user_ids, target_profile_id, target_user_id) {
        Some(index) => {
            assert!(index < profile_ids.len());
            assert!(profile_owned_by(
                profile_ids[index],
                user_ids[index],
                target_profile_id,
                target_user_id
            ));
            let mut earlier = 0;
            while earlier < index {
                assert!(!profile_owned_by(
                    profile_ids[earlier],
                    user_ids[earlier],
                    target_profile_id,
                    target_user_id
                ));
                earlier += 1;
            }
        }
        None => {
            let mut index = 0;
            while index < profile_ids.len() {
                assert!(!profile_owned_by(
                    profile_ids[index],
                    user_ids[index],
                    target_profile_id,
                    target_user_id
                ));
                index += 1;
            }
        }
    }
}
