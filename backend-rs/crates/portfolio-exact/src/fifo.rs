//! Fixed-buffer FIFO tax-lot replay and holdings balance kernels.
//!
//! The kernel operates on caller-provided slices so no heap allocation occurs
//! inside the verified replay loop. All arithmetic is checked `i128` over the
//! shared scales in [`crate::arithmetic`]: units and NAV are scaled by `10^4`
//! and money is stored in paise. Transactions must be supplied in the
//! deterministic processing order produced by the wrapper (chronological, with
//! same-day additions before same-day redemptions).
//!
//! Documented domain bounds:
//! - Caller buffers must be large enough for every active lot and emitted
//!   depletion; insufficient capacity returns
//!   [`crate::arithmetic::KernelError::OutOfDomain`].
//! - Every multiplication, negation, and addition is checked; overflow returns
//!   [`crate::arithmetic::KernelError::Overflow`] so the production wrapper can
//!   fall back to the decimal implementation.
//! - Dates are carried through to outputs unchanged; the wrapper supplies
//!   validated civil dates.

use core::cmp::Ordering;

use crate::arithmetic::{
    KernelError, Nav4, Paise, Units4, checked_add_paise, checked_add_units4, checked_sub_paise,
    checked_sub_units4, nav_times_units, round_div_nearest_even,
};
use crate::date::CivilDate;

/// Fractional unit threshold below which a holding is treated as zero dust.
///
/// `10` in `Units4` (`10^4` scale) represents `0.0010` units.
pub const FRACTIONAL_DUST_THRESHOLD_UNITS4: Units4 = 10;

/// Classification of a transaction for the FIFO and balance kernels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelTxKind {
    /// Unit addition (purchase, SIP, buy, switch-in, dividend reinvestment)
    /// with non-negative units.
    Addition,
    /// A unit-addition transaction type carrying negative units; processed as
    /// a redemption while retaining its addition-type balance metadata.
    NegativeAddition,
    /// Unit redemption (redemption, sell, switch-out) or negative-unit sale.
    Redemption,
    /// Reversal that removes units from existing lots without taxable
    /// depletions.
    PurchaseReversal,
    /// Reversal that credits units back as a fresh lot.
    RedemptionReversal,
    /// Dividend payout: neither a unit addition nor a redemption for FIFO, but
    /// not an auxiliary balance record.
    DividendPayout,
    /// Auxiliary record such as stamp duty or a miscellaneous remark.
    Auxiliary,
}

/// A transaction converted to pure scaled-integer kernel inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KernelTransaction {
    /// Transaction date carried onto emitted lots and depletions.
    pub date: CivilDate,
    /// Transaction kind encoding reversal and addition/redemption behavior.
    pub kind: KernelTxKind,
    /// Signed transaction units scaled by `10^4`.
    pub units: Units4,
    /// Signed transaction amount in paise.
    pub amount: Paise,
    /// Explicit transaction NAV scaled by `10^4`; zero derives NAV from amount
    /// and units where the transaction semantics allow it.
    pub nav: Nav4,
    /// Reported running unit balance scaled by `10^4`, used only for same-day
    /// ordering metadata and explicit-balance latest-unit resolution.
    pub balance: Units4,
}

impl KernelTransaction {
    /// Returns whether the transaction sorts as a redemption on its date.
    ///
    /// Mirrors the wrapper's direction tier: all redemption and reversal kinds
    /// sort after additions, while payout/auxiliary rows follow their signed
    /// unit direction.
    #[must_use]
    pub const fn is_sell(&self) -> bool {
        match self.kind {
            KernelTxKind::Addition => false,
            KernelTxKind::NegativeAddition
            | KernelTxKind::Redemption
            | KernelTxKind::PurchaseReversal
            | KernelTxKind::RedemptionReversal => true,
            KernelTxKind::DividendPayout | KernelTxKind::Auxiliary => self.units < 0,
        }
    }
}

/// An active or depleted tax lot in the caller-provided lot buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KernelLot {
    /// Date when the units were originally purchased or acquired.
    pub purchase_date: CivilDate,
    /// Total quantity of units initially acquired in this lot.
    pub original_units: Units4,
    /// Unsold quantity of units currently remaining in this lot.
    pub remaining_units: Units4,
    /// Net asset value per unit at acquisition.
    pub purchase_nav: Nav4,
    /// Total monetary amount paid for the lot.
    pub purchase_amount: Paise,
}

impl KernelLot {
    /// Empty placeholder used to initialize caller-owned scratch buffers.
    pub const EMPTY: Self = Self {
        purchase_date: CivilDate::new(0, 1, 1),
        original_units: 0,
        remaining_units: 0,
        purchase_nav: 0,
        purchase_amount: 0,
    };
}

/// A FIFO depletion match recorded in the caller-provided depletion buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KernelDepletion {
    /// Date when the matched purchase lot was originally acquired.
    pub lot_purchase_date: CivilDate,
    /// Date when the redemption or sale occurred.
    pub redemption_date: CivilDate,
    /// Number of units depleted from the lot.
    pub units: Units4,
    /// Purchase NAV of the depleted lot.
    pub purchase_nav: Nav4,
    /// Effective redemption NAV at which units were sold.
    pub redemption_nav: Nav4,
    /// Proportional cost basis for the depleted units.
    pub cost_basis: Paise,
    /// Gross consideration received for the depleted units.
    pub proceeds: Paise,
    /// Net realized gain or loss (`proceeds - cost_basis`).
    pub realized_gain: Paise,
}

impl KernelDepletion {
    /// Empty placeholder used to initialize caller-owned scratch buffers.
    pub const EMPTY: Self = Self {
        lot_purchase_date: CivilDate::new(0, 1, 1),
        redemption_date: CivilDate::new(0, 1, 1),
        units: 0,
        purchase_nav: 0,
        redemption_nav: 0,
        cost_basis: 0,
        proceeds: 0,
        realized_gain: 0,
    };
}

/// Aggregate totals and output counts produced by [`replay_lots_in_place`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FifoSummary {
    /// Number of active lots written to the front of the lot buffer.
    pub lot_count: usize,
    /// Number of depletion records written to the depletion buffer.
    pub depletion_count: usize,
    /// Sum of remaining units across active lots.
    pub remaining_units: Units4,
    /// Sum of units depleted by taxable redemptions.
    pub depleted_units: Units4,
    /// Sum of cost basis across all recorded depletions.
    pub total_cost_basis: Paise,
    /// Sum of gross proceeds across all recorded depletions.
    pub total_proceeds: Paise,
    /// Sum of realized gains across all recorded depletions.
    pub total_realized_gain: Paise,
}

fn checked_abs(value: i128) -> Result<i128, KernelError> {
    value.checked_abs().ok_or(KernelError::Overflow)
}

/// Returns the units consumed when depleting up to `requested` units from
/// `remaining`.
///
/// Zero or negative inputs consume nothing; otherwise returns the minimum of
/// `remaining` and `requested`.
#[must_use]
pub fn deplete_units(remaining: Units4, requested: Units4) -> Units4 {
    if remaining <= 0 || requested <= 0 {
        0
    } else if requested < remaining {
        requested
    } else {
        remaining
    }
}

/// Returns `true` when `units` is below the fractional dust threshold.
#[must_use]
pub const fn is_fractional_dust(units: Units4) -> bool {
    units < FRACTIONAL_DUST_THRESHOLD_UNITS4
}

/// Applies the fractional dust rule, collapsing below-threshold balances to
/// zero without modifying larger balances.
#[must_use]
pub const fn suppress_fractional_dust(units: Units4) -> Units4 {
    if units < FRACTIONAL_DUST_THRESHOLD_UNITS4 {
        0
    } else {
        units
    }
}

/// Compares the bounded non-identifier sort keys of two kernel transactions.
///
/// Mirrors the production total-order comparator before the wrapper's string
/// identifier tie-break: chronological date, same-day additions before
/// redemptions, then running-balance progression.
#[must_use]
pub fn compare_order(left: &KernelTransaction, right: &KernelTransaction) -> Ordering {
    left.date
        .cmp(&right.date)
        .then_with(|| left.is_sell().cmp(&right.is_sell()))
        .then_with(|| {
            if left.is_sell() {
                right.balance.cmp(&left.balance)
            } else {
                let left_has_balance = left.balance > 0;
                let right_has_balance = right.balance > 0;
                right_has_balance
                    .cmp(&left_has_balance)
                    .then_with(|| left.balance.cmp(&right.balance))
            }
        })
}

fn derive_nav4(amount_abs: Paise, units_abs: Units4) -> Result<Nav4, KernelError> {
    if units_abs <= 0 {
        return Err(KernelError::OutOfDomain);
    }
    let scaled = amount_abs
        .checked_mul(1_000_000)
        .ok_or(KernelError::Overflow)?;
    round_div_nearest_even(scaled, units_abs)
}

fn resolve_lot_nav_amount(
    explicit_nav: Nav4,
    signed_amount: Paise,
    units_abs: Units4,
) -> Result<(Nav4, Paise), KernelError> {
    let amount_abs = checked_abs(signed_amount)?;
    let nav = if explicit_nav > 0 {
        explicit_nav
    } else if amount_abs > 0 {
        derive_nav4(amount_abs, units_abs)?
    } else {
        0
    };
    let amount = if amount_abs > 0 {
        amount_abs
    } else {
        nav_times_units(units_abs, nav)?
    };
    Ok((nav, amount))
}

fn resolve_redemption_nav(
    explicit_nav: Nav4,
    signed_amount: Paise,
    units_abs: Units4,
) -> Result<Nav4, KernelError> {
    if explicit_nav > 0 {
        return Ok(explicit_nav);
    }
    let amount_abs = checked_abs(signed_amount)?;
    if units_abs > 0 && amount_abs > 0 {
        derive_nav4(amount_abs, units_abs)
    } else {
        Ok(0)
    }
}

fn apply_lot_creation(
    transaction: &KernelTransaction,
    lots: &mut [KernelLot],
    lot_count: usize,
) -> Result<usize, KernelError> {
    let units_abs = checked_abs(transaction.units)?;
    if units_abs == 0 {
        return Ok(lot_count);
    }
    let (nav, amount) = resolve_lot_nav_amount(transaction.nav, transaction.amount, units_abs)?;
    if lot_count >= lots.len() {
        return Err(KernelError::OutOfDomain);
    }
    lots[lot_count] = KernelLot {
        purchase_date: transaction.date,
        original_units: units_abs,
        remaining_units: units_abs,
        purchase_nav: nav,
        purchase_amount: amount,
    };
    Ok(lot_count + 1)
}

fn apply_purchase_reversal(
    transaction: &KernelTransaction,
    lots: &mut [KernelLot],
    lot_count: usize,
) -> Result<usize, KernelError> {
    let units_abs = checked_abs(transaction.units)?;
    if units_abs == 0 {
        return Ok(lot_count);
    }
    let mut units_to_reverse = units_abs;
    for lot in &mut lots[..lot_count] {
        if units_to_reverse == 0 {
            break;
        }
        if lot.remaining_units == 0 {
            continue;
        }
        let consumed = deplete_units(lot.remaining_units, units_to_reverse);
        lot.remaining_units = checked_sub_units4(lot.remaining_units, consumed)?;
        units_to_reverse = checked_sub_units4(units_to_reverse, consumed)?;
    }
    Ok(lot_count)
}

fn apply_redemption(
    transaction: &KernelTransaction,
    lots: &mut [KernelLot],
    lot_count: usize,
    depletions: &mut [KernelDepletion],
    depletion_count: usize,
) -> Result<(usize, usize), KernelError> {
    let units_to_sell = checked_abs(transaction.units)?;
    if units_to_sell == 0 {
        return Ok((lot_count, depletion_count));
    }
    let effective_nav = resolve_redemption_nav(transaction.nav, transaction.amount, units_to_sell)?;
    let mut remaining_request = units_to_sell;
    let mut written = depletion_count;

    for lot in &mut lots[..lot_count] {
        if remaining_request == 0 {
            break;
        }
        if lot.remaining_units == 0 {
            continue;
        }
        let consumed = deplete_units(lot.remaining_units, remaining_request);
        let cost_basis = nav_times_units(consumed, lot.purchase_nav)?;
        let proceeds = nav_times_units(consumed, effective_nav)?;
        let realized_gain = checked_sub_paise(proceeds, cost_basis)?;
        let updated_remaining = checked_sub_units4(lot.remaining_units, consumed)?;
        let updated_request = checked_sub_units4(remaining_request, consumed)?;
        if written >= depletions.len() {
            return Err(KernelError::OutOfDomain);
        }
        let depletion = KernelDepletion {
            lot_purchase_date: lot.purchase_date,
            redemption_date: transaction.date,
            units: consumed,
            purchase_nav: lot.purchase_nav,
            redemption_nav: effective_nav,
            cost_basis,
            proceeds,
            realized_gain,
        };
        lot.remaining_units = updated_remaining;
        remaining_request = updated_request;
        depletions[written] = depletion;
        written += 1;
    }
    Ok((lot_count, written))
}

fn compact_active_lots(lots: &mut [KernelLot], lot_count: usize) -> usize {
    let mut write = 0;
    for read in 0..lot_count {
        if lots[read].remaining_units != 0 {
            lots[write] = lots[read];
            write += 1;
        }
    }
    write
}

fn summarize(
    lots: &[KernelLot],
    lot_count: usize,
    depletions: &[KernelDepletion],
    depletion_count: usize,
) -> Result<FifoSummary, KernelError> {
    let mut remaining_units = 0;
    for lot in &lots[..lot_count] {
        remaining_units = checked_add_units4(remaining_units, lot.remaining_units)?;
    }
    let mut depleted_units = 0;
    let mut total_cost_basis = 0;
    let mut total_proceeds = 0;
    let mut total_realized_gain = 0;
    for depletion in &depletions[..depletion_count] {
        depleted_units = checked_add_units4(depleted_units, depletion.units)?;
        total_cost_basis = checked_add_paise(total_cost_basis, depletion.cost_basis)?;
        total_proceeds = checked_add_paise(total_proceeds, depletion.proceeds)?;
        total_realized_gain = checked_add_paise(total_realized_gain, depletion.realized_gain)?;
    }
    Ok(FifoSummary {
        lot_count,
        depletion_count,
        remaining_units,
        depleted_units,
        total_cost_basis,
        total_proceeds,
        total_realized_gain,
    })
}

/// Replays pre-sorted transactions through the FIFO lot engine using only
/// caller-provided buffers.
///
/// On success the first `summary.lot_count` entries of `lots` hold active lots
/// in FIFO order and the first `summary.depletion_count` entries of
/// `depletions` hold chronological depletion matches. Buffer contents after the
/// reported counts are unspecified.
///
/// # Errors
///
/// - [`KernelError::OutOfDomain`] when `lots` or `depletions` is too small, or
///   when a derived NAV has a non-positive denominator.
/// - [`KernelError::Overflow`] when checked scaling or arithmetic overflows.
pub fn replay_lots_in_place(
    transactions: &[KernelTransaction],
    lots: &mut [KernelLot],
    depletions: &mut [KernelDepletion],
) -> Result<FifoSummary, KernelError> {
    let mut lot_count = 0;
    let mut depletion_count = 0;

    for transaction in transactions {
        match transaction.kind {
            KernelTxKind::Addition | KernelTxKind::RedemptionReversal => {
                lot_count = apply_lot_creation(transaction, lots, lot_count)?;
            }
            KernelTxKind::PurchaseReversal => {
                lot_count = apply_purchase_reversal(transaction, lots, lot_count)?;
            }
            KernelTxKind::Redemption | KernelTxKind::NegativeAddition => {
                (lot_count, depletion_count) =
                    apply_redemption(transaction, lots, lot_count, depletions, depletion_count)?;
            }
            KernelTxKind::DividendPayout | KernelTxKind::Auxiliary => {}
        }
    }

    let active_lot_count = compact_active_lots(lots, lot_count);
    summarize(lots, active_lot_count, depletions, depletion_count)
}

fn is_addition_type(kind: KernelTxKind) -> bool {
    matches!(
        kind,
        KernelTxKind::Addition | KernelTxKind::NegativeAddition
    )
}

fn is_auxiliary(kind: KernelTxKind) -> bool {
    matches!(kind, KernelTxKind::Auxiliary)
}

fn find_balance_anchor(transactions: &[KernelTransaction]) -> Option<usize> {
    for (index, transaction) in transactions.iter().enumerate().rev() {
        if transaction.units == 0 || is_auxiliary(transaction.kind) {
            continue;
        }
        if transaction.balance != 0 || !is_addition_type(transaction.kind) {
            return Some(index);
        }
    }
    None
}

fn apply_running_adjustment(
    running: Units4,
    transaction: &KernelTransaction,
) -> Result<Units4, KernelError> {
    let units_abs = checked_abs(transaction.units)?;
    let next = match transaction.kind {
        KernelTxKind::PurchaseReversal => {
            let decreased = checked_sub_units4(running, units_abs)?;
            if decreased < 0 { 0 } else { decreased }
        }
        KernelTxKind::RedemptionReversal => checked_add_units4(running, units_abs)?,
        KernelTxKind::Redemption => {
            let decreased = checked_sub_units4(running, units_abs)?;
            if decreased < 0 { 0 } else { decreased }
        }
        KernelTxKind::Addition | KernelTxKind::NegativeAddition => {
            if transaction.units < 0 {
                let decreased = checked_sub_units4(running, units_abs)?;
                if decreased < 0 { 0 } else { decreased }
            } else {
                checked_add_units4(running, units_abs)?
            }
        }
        KernelTxKind::DividendPayout => {
            if transaction.units < 0 {
                let decreased = checked_sub_units4(running, units_abs)?;
                if decreased < 0 { 0 } else { decreased }
            } else {
                running
            }
        }
        KernelTxKind::Auxiliary => running,
    };
    Ok(next)
}

/// Resolves the latest units from explicit running balances in pre-sorted
/// transaction order.
///
/// Returns `Ok(Some(units))` when an explicit balance anchor exists (already
/// dust-suppressed), `Ok(None)` when explicit balances are absent or no anchor
/// is found so the caller should use FIFO reconstruction, and an error when
/// checked arithmetic overflows.
pub fn resolve_balance_latest_units(
    transactions: &[KernelTransaction],
) -> Result<Option<Units4>, KernelError> {
    let has_explicit_balances = transactions
        .iter()
        .any(|transaction| transaction.balance != 0);
    if !has_explicit_balances {
        return Ok(None);
    }
    let Some(anchor_index) = find_balance_anchor(transactions) else {
        return Ok(None);
    };

    let mut running = transactions[anchor_index].balance;
    for transaction in transactions.iter().skip(anchor_index + 1) {
        if transaction.units == 0 || is_auxiliary(transaction.kind) {
            continue;
        }
        running = apply_running_adjustment(running, transaction)?;
    }
    Ok(Some(suppress_fractional_dust(running)))
}
