//! Direct tests for the exact fixed-buffer FIFO and holdings kernels.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::cmp::Ordering;

use portfolio_exact::arithmetic::{KernelError, Paise, Units4};
use portfolio_exact::date::CivilDate;
use portfolio_exact::fifo::{
    FRACTIONAL_DUST_THRESHOLD_UNITS4, FifoSummary, KernelDepletion, KernelLot, KernelTransaction,
    KernelTxKind, compare_order, deplete_units, is_fractional_dust, replay_lots_in_place,
    resolve_balance_latest_units, suppress_fractional_dust,
};

fn date(year: i32, month: u8, day: u8) -> CivilDate {
    CivilDate::new(year, month, day)
}

fn read_only(
    transactions: &[KernelTransaction],
) -> (FifoSummary, Vec<KernelLot>, Vec<KernelDepletion>) {
    let mut lots = [KernelLot::EMPTY; 8];
    let mut depletions = [KernelDepletion::EMPTY; 16];
    let summary = replay_lots_in_place(transactions, &mut lots, &mut depletions).unwrap();
    (
        summary,
        lots[..summary.lot_count].to_vec(),
        depletions[..summary.depletion_count].to_vec(),
    )
}

fn tx(
    date: CivilDate,
    kind: KernelTxKind,
    units: Units4,
    amount: Paise,
    nav: Units4,
    balance: Units4,
) -> KernelTransaction {
    KernelTransaction {
        date,
        kind,
        units,
        amount,
        nav,
        balance,
    }
}

#[test]
fn test_deplete_units_guards() {
    assert_eq!(deplete_units(1_000, 0), 0);
    assert_eq!(deplete_units(1_000, -1), 0);
    assert_eq!(deplete_units(0, 100), 0);
    assert_eq!(deplete_units(-50, 100), 0);
    assert_eq!(deplete_units(1_000, 400), 400);
    assert_eq!(deplete_units(1_000, 1_000), 1_000);
    assert_eq!(deplete_units(1_000, 1_500), 1_000);
}

#[test]
fn test_multi_lot_redemption_with_derived_nav() {
    let transactions = [
        tx(
            date(2023, 1, 1),
            KernelTxKind::Addition,
            1_000_000,
            100_000,
            100_000,
            1_000_000,
        ),
        tx(
            date(2023, 2, 1),
            KernelTxKind::Addition,
            1_000_000,
            150_000,
            150_000,
            2_000_000,
        ),
        tx(
            date(2023, 3, 1),
            KernelTxKind::Redemption,
            -1_500_000,
            300_000,
            0,
            500_000,
        ),
    ];
    let (summary, lots, depletions) = read_only(&transactions);

    assert_eq!(summary.lot_count, 1);
    assert_eq!(summary.depletion_count, 2);
    assert_eq!(summary.remaining_units, 500_000);
    assert_eq!(summary.depleted_units, 1_500_000);
    assert_eq!(summary.total_cost_basis, 175_000);
    assert_eq!(summary.total_proceeds, 300_000);
    assert_eq!(summary.total_realized_gain, 125_000);

    assert_eq!(lots[0].remaining_units, 500_000);
    assert_eq!(lots[0].purchase_nav, 150_000);

    assert_eq!(depletions[0].units, 1_000_000);
    assert_eq!(depletions[0].purchase_nav, 100_000);
    assert_eq!(depletions[0].redemption_nav, 200_000);
    assert_eq!(depletions[0].cost_basis, 100_000);
    assert_eq!(depletions[0].proceeds, 200_000);
    assert_eq!(depletions[0].realized_gain, 100_000);

    assert_eq!(depletions[1].units, 500_000);
    assert_eq!(depletions[1].purchase_nav, 150_000);
    assert_eq!(depletions[1].redemption_nav, 200_000);
    assert_eq!(depletions[1].cost_basis, 75_000);
    assert_eq!(depletions[1].proceeds, 100_000);
    assert_eq!(depletions[1].realized_gain, 25_000);
}

#[test]
fn test_buy_lot_nav_derivation_when_zero() {
    let transactions = [tx(
        date(2023, 1, 15),
        KernelTxKind::Addition,
        1_000_000,
        250_000,
        0,
        1_000_000,
    )];
    let (summary, lots, depletions) = read_only(&transactions);

    assert_eq!(summary.lot_count, 1);
    assert_eq!(summary.depletion_count, 0);
    assert_eq!(summary.remaining_units, 1_000_000);
    assert_eq!(depletions.len(), 0);
    assert_eq!(lots[0].purchase_nav, 250_000);
    assert_eq!(lots[0].purchase_amount, 250_000);
    assert_eq!(lots[0].remaining_units, 1_000_000);
}

#[test]
fn test_reversal_purchase_and_redemption_semantics() {
    let purchase_reversal = [
        tx(
            date(2025, 1, 1),
            KernelTxKind::Addition,
            1_000_000,
            1_000_000,
            1_000_000,
            1_000_000,
        ),
        tx(
            date(2025, 1, 5),
            KernelTxKind::PurchaseReversal,
            -400_000,
            -400_000,
            1_000_000,
            600_000,
        ),
    ];
    let (purchase_summary, purchase_lots, purchase_deps) = read_only(&purchase_reversal);
    assert_eq!(purchase_summary.lot_count, 1);
    assert_eq!(purchase_summary.depletion_count, 0);
    assert_eq!(purchase_summary.remaining_units, 600_000);
    assert_eq!(purchase_summary.depleted_units, 0);
    assert_eq!(purchase_lots[0].remaining_units, 600_000);
    assert_eq!(purchase_lots[0].purchase_amount, 1_000_000);
    assert_eq!(purchase_deps.len(), 0);

    let redemption_reversal = [
        tx(
            date(2025, 1, 1),
            KernelTxKind::Addition,
            1_000_000,
            1_000_000,
            1_000_000,
            1_000_000,
        ),
        tx(
            date(2025, 1, 2),
            KernelTxKind::Redemption,
            -400_000,
            440_000,
            1_100_000,
            600_000,
        ),
        tx(
            date(2025, 1, 3),
            KernelTxKind::RedemptionReversal,
            400_000,
            440_000,
            1_100_000,
            1_000_000,
        ),
    ];
    let (summary, lots, depletions) = read_only(&redemption_reversal);
    assert_eq!(summary.lot_count, 2);
    assert_eq!(summary.depletion_count, 1);
    assert_eq!(summary.remaining_units, 1_000_000);
    assert_eq!(summary.depleted_units, 400_000);
    assert_eq!(summary.total_cost_basis, 400_000);
    assert_eq!(summary.total_proceeds, 440_000);
    assert_eq!(summary.total_realized_gain, 40_000);
    assert_eq!(lots[0].remaining_units, 600_000);
    assert_eq!(lots[1].original_units, 400_000);
    assert_eq!(lots[1].remaining_units, 400_000);
    assert_eq!(lots[1].purchase_nav, 1_100_000);
    assert_eq!(lots[1].purchase_amount, 440_000);
    assert_eq!(depletions[0].units, 400_000);
}

#[test]
fn test_get_latest_units_dust_threshold_zero_balances_and_intermediate_zeroed() {
    assert_eq!(FRACTIONAL_DUST_THRESHOLD_UNITS4, 10);
    assert!(is_fractional_dust(9));
    assert!(!is_fractional_dust(10));
    assert_eq!(suppress_fractional_dust(9), 0);
    assert_eq!(suppress_fractional_dust(10), 10);

    let dust = [
        tx(
            date(2023, 1, 1),
            KernelTxKind::Addition,
            5_000_000,
            5_000_000,
            1_000_000,
            5_000_000,
        ),
        tx(
            date(2023, 6, 1),
            KernelTxKind::Redemption,
            -4_999_996,
            6_000_000,
            1_200_000,
            4,
        ),
    ];
    assert_eq!(resolve_balance_latest_units(&dust).unwrap(), Some(0));
    let (dust_summary, _, _) = read_only(&dust);
    assert_eq!(dust_summary.remaining_units, 4);
    assert_eq!(suppress_fractional_dust(dust_summary.remaining_units), 0);

    let zero_balances = [
        tx(
            date(2023, 1, 1),
            KernelTxKind::Addition,
            1_000_000,
            100_000,
            100_000,
            0,
        ),
        tx(
            date(2023, 2, 1),
            KernelTxKind::Addition,
            500_000,
            50_000,
            100_000,
            0,
        ),
    ];
    assert_eq!(resolve_balance_latest_units(&zero_balances).unwrap(), None);
    let (zero_summary, _, _) = read_only(&zero_balances);
    assert_eq!(
        suppress_fractional_dust(zero_summary.remaining_units),
        1_500_000
    );

    let zeroed_intermediate = [
        tx(
            date(2025, 1, 1),
            KernelTxKind::Addition,
            1_000_000,
            1_000_000,
            1_000_000,
            1_000_000,
        ),
        tx(
            date(2025, 2, 1),
            KernelTxKind::Addition,
            500_000,
            500_000,
            1_000_000,
            0,
        ),
        tx(
            date(2025, 3, 1),
            KernelTxKind::Addition,
            250_000,
            250_000,
            1_000_000,
            0,
        ),
    ];
    assert_eq!(
        resolve_balance_latest_units(&zeroed_intermediate).unwrap(),
        Some(1_750_000)
    );
}

#[test]
fn test_replay_returns_domain_error_when_buffers_are_too_small() {
    let transactions = [
        tx(
            date(2023, 1, 1),
            KernelTxKind::Addition,
            1_000_000,
            100_000,
            100_000,
            1_000_000,
        ),
        tx(
            date(2023, 2, 1),
            KernelTxKind::Addition,
            1_000_000,
            150_000,
            150_000,
            2_000_000,
        ),
    ];
    let mut lots = [KernelLot::EMPTY; 1];
    let mut depletions = [KernelDepletion::EMPTY; 4];
    assert_eq!(
        replay_lots_in_place(&transactions, &mut lots, &mut depletions),
        Err(KernelError::OutOfDomain)
    );
}

#[test]
fn test_same_day_order_predicate_places_additions_before_redemptions() {
    let same_day = date(2025, 5, 1);
    let addition = tx(
        same_day,
        KernelTxKind::Addition,
        1_000_000,
        100_000,
        100_000,
        1_000_000,
    );
    let redemption = tx(
        same_day,
        KernelTxKind::Redemption,
        -500_000,
        60_000,
        120_000,
        500_000,
    );
    assert_eq!(compare_order(&addition, &redemption), Ordering::Less);
    assert_eq!(compare_order(&redemption, &addition), Ordering::Greater);
}
