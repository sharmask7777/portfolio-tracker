#![cfg(kani)]
//! Kani scenario adapters and bounded properties for holdings/FIFO kernels.
//!
//! Adapters call only `portfolio_exact::fifo`; no decimal, chrono, serde,
//! formatting, or allocating code is reachable from these harnesses.

use portfolio_exact::arithmetic::{Paise, Units4};
use portfolio_exact::date::CivilDate;
use portfolio_exact::fifo::{
    KernelDepletion, KernelLot, KernelTransaction, KernelTxKind, compare_order,
    replay_lots_in_place, resolve_balance_latest_units, suppress_fractional_dust,
};

const MAX_LOTS: usize = 16;
const MAX_DEPLETIONS: usize = 32;

/// Checks one holdings/FIFO scenario case against the exact kernels.
#[allow(clippy::too_many_arguments, unreachable_pub)]
pub fn check_holdings_case(
    transactions: &[KernelTransaction],
    expected_lot_count: usize,
    expected_depletion_count: usize,
    expected_remaining_units: Units4,
    expected_depleted_units: Units4,
    expected_cost_basis: Paise,
    expected_proceeds: Paise,
    expected_realized_gain: Paise,
    expected_latest_units: Units4,
) {
    assert!(transactions.len() <= MAX_LOTS);
    let mut lots = [KernelLot::EMPTY; MAX_LOTS];
    let mut depletions = [KernelDepletion::EMPTY; MAX_DEPLETIONS];
    let summary = match replay_lots_in_place(transactions, &mut lots, &mut depletions) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(summary.lot_count == expected_lot_count);
    assert!(summary.depletion_count == expected_depletion_count);
    assert!(summary.remaining_units == expected_remaining_units);
    assert!(summary.depleted_units == expected_depleted_units);
    assert!(summary.total_cost_basis == expected_cost_basis);
    assert!(summary.total_proceeds == expected_proceeds);
    assert!(summary.total_realized_gain == expected_realized_gain);

    let latest_units = match resolve_balance_latest_units(transactions) {
        Ok(Some(value)) => value,
        Ok(None) => suppress_fractional_dust(summary.remaining_units),
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(latest_units == expected_latest_units);
}

#[kani::proof]
#[kani::unwind(12)]
fn property_fifo_conservation() {
    // One operand of the FIFO walk stays concrete: a symbolic 4-lot buffer with
    // symbolic units and request exceeds the Kani budget (path explosion in the
    // lot/depletion loops), so the lot sizes are fixed at production magnitudes
    // and only the redemption request is symbolic.
    let requested_any: i32 = kani::any();
    kani::assume(requested_any >= 0 && requested_any <= 1_000_000);
    let requested = i128::from(requested_any);
    let lot_units = [100_000_i128, 200_000, 300_000, 400_000];
    let acquired: i128 = 1_000_000;
    let transactions = [
        KernelTransaction {
            date: CivilDate::new(2025, 1, 1),
            kind: KernelTxKind::Addition,
            units: lot_units[0],
            amount: 0,
            nav: 0,
            balance: lot_units[0],
        },
        KernelTransaction {
            date: CivilDate::new(2025, 1, 2),
            kind: KernelTxKind::Addition,
            units: lot_units[1],
            amount: 0,
            nav: 0,
            balance: lot_units[1],
        },
        KernelTransaction {
            date: CivilDate::new(2025, 1, 3),
            kind: KernelTxKind::Addition,
            units: lot_units[2],
            amount: 0,
            nav: 0,
            balance: lot_units[2],
        },
        KernelTransaction {
            date: CivilDate::new(2025, 1, 4),
            kind: KernelTxKind::Addition,
            units: lot_units[3],
            amount: 0,
            nav: 0,
            balance: lot_units[3],
        },
        KernelTransaction {
            date: CivilDate::new(2025, 2, 1),
            kind: KernelTxKind::Redemption,
            units: -requested,
            amount: 0,
            nav: 0,
            balance: 0,
        },
    ];
    let mut lots = [KernelLot::EMPTY; 4];
    let mut depletions = [KernelDepletion::EMPTY; 8];
    let summary = match replay_lots_in_place(&transactions, &mut lots, &mut depletions) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(summary.depleted_units == requested);
    assert!(summary.remaining_units == acquired - requested);
    assert!(summary.remaining_units >= 0);
    assert!(summary.remaining_units + summary.depleted_units == acquired);
    let mut remaining = 0;
    for lot in &lots[..summary.lot_count] {
        assert!(lot.remaining_units >= 0);
        remaining += lot.remaining_units;
    }
    assert!(remaining == summary.remaining_units);
    assert!(summary.total_realized_gain == summary.total_proceeds - summary.total_cost_basis);
}

#[kani::proof]
#[kani::unwind(4)]
fn property_fifo_order() {
    let first_units_any: i8 = kani::any();
    let second_units_any: i8 = kani::any();
    let requested_any: i8 = kani::any();
    kani::assume(first_units_any > 0 && first_units_any <= 5);
    kani::assume(second_units_any > 0 && second_units_any <= 5);
    kani::assume(requested_any > 0 && requested_any <= 10);
    let first_units = i128::from(first_units_any);
    let second_units = i128::from(second_units_any);
    let requested = i128::from(requested_any);
    let first_day = CivilDate::new(2025, 1, 1);
    let second_day = CivilDate::new(2025, 1, 2);
    let redemption_day = CivilDate::new(2025, 1, 3);
    let transactions = [
        KernelTransaction {
            date: first_day,
            kind: KernelTxKind::Addition,
            units: first_units,
            amount: 0,
            nav: 0,
            balance: first_units,
        },
        KernelTransaction {
            date: second_day,
            kind: KernelTxKind::Addition,
            units: second_units,
            amount: 0,
            nav: 0,
            balance: first_units + second_units,
        },
        KernelTransaction {
            date: redemption_day,
            kind: KernelTxKind::Redemption,
            units: -requested,
            amount: 0,
            nav: 0,
            balance: 0,
        },
    ];
    let mut lots = [KernelLot::EMPTY; 2];
    let mut depletions = [KernelDepletion::EMPTY; 2];
    let summary = match replay_lots_in_place(&transactions, &mut lots, &mut depletions) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let consumed_first = if requested < first_units {
        requested
    } else {
        first_units
    };
    let remainder = requested - consumed_first;
    let consumed_second = if remainder < second_units {
        remainder
    } else {
        second_units
    };
    assert!(summary.depleted_units == consumed_first + consumed_second);
    assert!(
        summary.remaining_units == first_units + second_units - consumed_first - consumed_second
    );
    assert!(summary.depletion_count >= 1);
    assert!(depletions[0].lot_purchase_date == first_day);
    assert!(depletions[0].units == consumed_first);
    if remainder > 0 {
        assert!(summary.depletion_count == 2);
        assert!(depletions[1].lot_purchase_date == second_day);
        assert!(depletions[1].units == consumed_second);
    } else {
        assert!(summary.depletion_count == 1);
    }

    let same_day_buy = KernelTransaction {
        date: redemption_day,
        kind: KernelTxKind::Addition,
        units: 100,
        amount: 0,
        nav: 0,
        balance: 100,
    };
    let same_day_sell = KernelTransaction {
        date: redemption_day,
        kind: KernelTxKind::Redemption,
        units: -50,
        amount: 0,
        nav: 0,
        balance: 50,
    };
    assert!(compare_order(&same_day_buy, &same_day_sell) == core::cmp::Ordering::Less);
}
