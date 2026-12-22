import PortfolioSpec.Arithmetic
import PortfolioSpec.Dates

namespace PortfolioSpec.Fifo

open PortfolioSpec
open PortfolioSpec.Dates

/-- Transaction classification mirrored from `portfolio_exact::fifo::KernelTxKind`. -/
inductive KernelTxKind where
  | addition
  | negativeAddition
  | redemption
  | purchaseReversal
  | redemptionReversal
  | dividendPayout
  | auxiliary
deriving BEq, DecidableEq, Repr

/-- Transaction inputs mirrored from `portfolio_exact::fifo::KernelTransaction`. -/
structure KernelTransaction where
  date : CivilDate
  kind : KernelTxKind
  units : Int
  amount : Int
  nav : Int
  balance : Int
deriving BEq, DecidableEq, Repr

/-- Tax lot mirrored from `portfolio_exact::fifo::KernelLot`. -/
structure KernelLot where
  purchaseDate : CivilDate
  originalUnits : Int
  remainingUnits : Int
  purchaseNav : Int
  purchaseAmount : Int
deriving BEq, DecidableEq, Repr

/-- FIFO depletion match mirrored from `portfolio_exact::fifo::KernelDepletion`. -/
structure KernelDepletion where
  lotPurchaseDate : CivilDate
  redemptionDate : CivilDate
  units : Int
  purchaseNav : Int
  redemptionNav : Int
  costBasis : Int
  proceeds : Int
  realizedGain : Int
deriving BEq, DecidableEq, Repr

/-- Aggregate replay totals mirrored from `portfolio_exact::fifo::FifoSummary`. -/
structure FifoSummary where
  lotCount : Nat
  depletionCount : Nat
  remainingUnits : Int
  depletedUnits : Int
  totalCostBasis : Int
  totalProceeds : Int
  totalRealizedGain : Int
deriving BEq, DecidableEq, Repr

/-- Fractional dust threshold (`0.0010` units at `10^4` scale). -/
def fractionalDustThreshold : Int := 10

/-- Suppresses fractional dust below the threshold. -/
def suppressFractionalDust (units : Int) : Int :=
  if units < fractionalDustThreshold then 0 else units

/-- Returns `true` when the transaction sorts as a same-day redemption. -/
def txIsSell (tx : KernelTransaction) : Bool :=
  match tx.kind with
  | .addition => false
  | .negativeAddition => true
  | .redemption => true
  | .purchaseReversal => true
  | .redemptionReversal => true
  | .dividendPayout => tx.units < 0
  | .auxiliary => tx.units < 0

def dateLess (a b : CivilDate) : Bool :=
  a.year < b.year ||
    (a.year == b.year && a.month < b.month) ||
    (a.year == b.year && a.month == b.month && a.day < b.day)

/-- Bounded non-identifier sort predicate mirroring
`portfolio_exact::fifo::compare_order`. String identifier tie-breaking remains
in the production wrapper. -/
def txPrecedes (a b : KernelTransaction) : Bool :=
  if dateLess a.date b.date then true
  else if dateLess b.date a.date then false
  else if txIsSell a != txIsSell b then !txIsSell a
  else if txIsSell a then a.balance > b.balance
  else if (a.balance > 0) != (b.balance > 0) then a.balance > 0
  else a.balance < b.balance

/-- Same-day purchases sort before same-day redemptions in the kernel ordering
predicate. -/
theorem sameDay_buy_before_sell (buy sell : KernelTransaction)
    (hDate : buy.date = sell.date)
    (hBuyKind : buy.kind = KernelTxKind.addition)
    (hSellKind : sell.kind = KernelTxKind.redemption) :
    txPrecedes buy sell = true := by
  unfold txPrecedes txIsSell dateLess
  rw [hDate, hBuyKind, hSellKind]
  simp

/-- Units consumed by a depletion request; non-positive inputs consume zero. -/
def depleteUnits (remaining requested : Int) : Int :=
  if remaining ≤ 0 ∨ requested ≤ 0 then 0
  else if requested < remaining then requested else remaining

theorem depleteUnits_nonneg (remaining requested : Int)
    (hRemaining : 0 ≤ remaining) (hRequested : 0 ≤ requested) :
    0 ≤ depleteUnits remaining requested := by
  unfold depleteUnits
  split
  · omega
  · split <;> omega

theorem depleteUnits_le_remaining (remaining requested : Int)
    (hRemaining : 0 ≤ remaining) :
    depleteUnits remaining requested ≤ remaining := by
  unfold depleteUnits
  split
  · omega
  · split <;> omega

theorem depleteUnits_le_requested (remaining requested : Int)
    (hRequested : 0 ≤ requested) :
    depleteUnits remaining requested ≤ requested := by
  unfold depleteUnits
  split
  · omega
  · split <;> omega

theorem depleteUnits_eq_requested (remaining requested : Int)
    (hRequested : 0 < requested) (hWithin : requested ≤ remaining) :
    depleteUnits remaining requested = requested := by
  unfold depleteUnits
  split
  · omega
  · split <;> omega

/-- Depletes up to `requested` units from a lot, returning the updated lot and
consumed units. -/
def deplete (lot : KernelLot) (requested : Int) : KernelLot × Int :=
  let consumed := depleteUnits lot.remainingUnits requested
  ({ lot with remainingUnits := lot.remainingUnits - consumed }, consumed)

/-- A lot's remaining plus consumed units equal its prior remaining balance. -/
theorem deplete_conservation (lot : KernelLot) (requested : Int) :
    (deplete lot requested).1.remainingUnits + (deplete lot requested).2 =
      lot.remainingUnits := by
  unfold deplete
  dsimp only
  omega

/-- Cumulative conservation for a lot: remaining + all depleted units equals
the original units whenever that invariant held before the depletion. -/
theorem deplete_cumulative_conservation (lot : KernelLot) (requested
    previouslyDepleted : Int)
    (hInvariant : lot.remainingUnits + previouslyDepleted = lot.originalUnits) :
    (deplete lot requested).1.remainingUnits +
        (previouslyDepleted + (deplete lot requested).2) = lot.originalUnits := by
  unfold deplete
  dsimp only
  omega

/-- Depleting a non-negative lot never leaves negative remaining units. -/
theorem deplete_remaining_nonneg (lot : KernelLot) (requested : Int)
    (hRemaining : 0 ≤ lot.remainingUnits) :
    0 ≤ (deplete lot requested).1.remainingUnits := by
  unfold deplete
  dsimp only
  have hLe := depleteUnits_le_remaining lot.remainingUnits requested hRemaining
  omega

/-- Depleted units for a non-negative lot are non-negative. -/
theorem deplete_consumed_nonneg (lot : KernelLot) (requested : Int)
    (hRemaining : 0 ≤ lot.remainingUnits)
    (hRequested : 0 ≤ requested) :
    0 ≤ (deplete lot requested).2 := by
  unfold deplete
  dsimp only
  exact depleteUnits_nonneg lot.remainingUnits requested hRemaining hRequested

/-- Derives NAV scaled by `10^4` from an absolute paise amount and units. -/
def deriveNav (amount units : Int) : Int :=
  if h : 0 < units then
    roundDivEven (amount * 1_000_000) units h
  else 0

/-- Resolves lot acquisition NAV and amount from explicit NAV or amount/units. -/
def resolveLotNavAmount (explicitNav signedAmount unitsAbs : Int) : Int × Int :=
  let amountAbs := intAbs signedAmount
  let nav :=
    if explicitNav > 0 then explicitNav
    else if amountAbs > 0 then deriveNav amountAbs unitsAbs
    else 0
  let amount :=
    if amountAbs > 0 then amountAbs
    else navTimesUnits unitsAbs nav
  (nav, amount)

/-- Resolves effective redemption NAV from explicit NAV or amount/units. -/
def resolveRedemptionNav (explicitNav signedAmount unitsAbs : Int) : Int :=
  if explicitNav > 0 then explicitNav
  else
    let amountAbs := intAbs signedAmount
    if 0 < unitsAbs ∧ 0 < amountAbs then deriveNav amountAbs unitsAbs else 0

/-- Depletes active lots in list order, emitting depletion records in that
same order. Returns `(updatedLots, depletions, unfilledRequest)`. -/
def consumeLots (lots : List KernelLot) (requested : Int)
    (redemptionDate : CivilDate) (redemptionNav : Int) :
    List KernelLot × List KernelDepletion × Int :=
  match lots with
  | [] => ([], [], requested)
  | lot :: rest =>
    if requested ≤ 0 then
      (lot :: rest, [], requested)
    else if lot.remainingUnits = 0 then
      let result := consumeLots rest requested redemptionDate redemptionNav
      (lot :: result.1, result.2.1, result.2.2)
    else
      let consumed := depleteUnits lot.remainingUnits requested
      let costBasis := navTimesUnits consumed lot.purchaseNav
      let proceeds := navTimesUnits consumed redemptionNav
      let depletion : KernelDepletion := {
        lotPurchaseDate := lot.purchaseDate
        redemptionDate := redemptionDate
        units := consumed
        purchaseNav := lot.purchaseNav
        redemptionNav := redemptionNav
        costBasis := costBasis
        proceeds := proceeds
        realizedGain := proceeds - costBasis
      }
      let updated := { lot with remainingUnits := lot.remainingUnits - consumed }
      let result :=
        consumeLots rest (requested - consumed) redemptionDate redemptionNav
      (updated :: result.1, depletion :: result.2.1, result.2.2)

/-- Removal of units for a purchase reversal in lot order without depletions. -/
def reverseLots (lots : List KernelLot) (remainingReversal : Int) : List KernelLot :=
  match lots with
  | [] => []
  | lot :: rest =>
    if remainingReversal ≤ 0 then
      lot :: rest
    else if lot.remainingUnits = 0 then
      lot :: reverseLots rest remainingReversal
    else
      let consumed := depleteUnits lot.remainingUnits remainingReversal
      { lot with remainingUnits := lot.remainingUnits - consumed } ::
        reverseLots rest (remainingReversal - consumed)

/-- Applies one transaction to the replay state. -/
def replayStep (state : List KernelLot × List KernelDepletion)
    (tx : KernelTransaction) : List KernelLot × List KernelDepletion :=
  let lots := state.1
  let depletions := state.2
  let unitsAbs := intAbs tx.units
  match tx.kind with
  | .addition | .redemptionReversal =>
    if unitsAbs = 0 then (lots, depletions)
    else
      let resolved := resolveLotNavAmount tx.nav tx.amount unitsAbs
      let newLot : KernelLot := {
        purchaseDate := tx.date
        originalUnits := unitsAbs
        remainingUnits := unitsAbs
        purchaseNav := resolved.1
        purchaseAmount := resolved.2
      }
      (lots ++ [newLot], depletions)
  | .purchaseReversal =>
    if unitsAbs = 0 then (lots, depletions)
    else (reverseLots lots unitsAbs, depletions)
  | .redemption | .negativeAddition =>
    if unitsAbs = 0 then (lots, depletions)
    else
      let effectiveNav := resolveRedemptionNav tx.nav tx.amount unitsAbs
      let result := consumeLots lots unitsAbs tx.date effectiveNav
      (result.1, depletions ++ result.2.1)
  | .dividendPayout | .auxiliary => (lots, depletions)

/-- Replays pre-sorted transactions into lots and depletion matches. -/
def replayLots (transactions : List KernelTransaction) :
    List KernelLot × List KernelDepletion :=
  transactions.foldl replayStep ([], [])

def activeLots (lots : List KernelLot) : List KernelLot :=
  lots.filter (fun lot => lot.remainingUnits != 0)

def sumLotRemaining (lots : List KernelLot) : Int :=
  lots.foldl (fun total lot => total + lot.remainingUnits) 0

def sumDepletionUnits (depletions : List KernelDepletion) : Int :=
  depletions.foldl (fun total depletion => total + depletion.units) 0

def sumDepletionCost (depletions : List KernelDepletion) : Int :=
  depletions.foldl (fun total depletion => total + depletion.costBasis) 0

def sumDepletionProceeds (depletions : List KernelDepletion) : Int :=
  depletions.foldl (fun total depletion => total + depletion.proceeds) 0

def sumDepletionGain (depletions : List KernelDepletion) : Int :=
  depletions.foldl (fun total depletion => total + depletion.realizedGain) 0

/-- Summarizes replay outputs into active-lot and depletion totals. -/
def summarize (state : List KernelLot × List KernelDepletion) : FifoSummary :=
  let active := activeLots state.1
  let depletions := state.2
  {
    lotCount := active.length
    depletionCount := depletions.length
    remainingUnits := sumLotRemaining active
    depletedUnits := sumDepletionUnits depletions
    totalCostBasis := sumDepletionCost depletions
    totalProceeds := sumDepletionProceeds depletions
    totalRealizedGain := sumDepletionGain depletions
  }

/-- Convenience replay summary used by generated certificates. -/
def replaySummary (transactions : List KernelTransaction) : FifoSummary :=
  summarize (replayLots transactions)

def isAdditionType (kind : KernelTxKind) : Bool :=
  match kind with
  | .addition | .negativeAddition => true
  | _ => false

def isAuxiliary (kind : KernelTxKind) : Bool :=
  match kind with
  | .auxiliary => true
  | _ => false

/-- Balance adjustment for one transaction following the last explicit anchor. -/
def applyLatestAdjustment (running : Int) (tx : KernelTransaction) : Int :=
  let unitsAbs := intAbs tx.units
  match tx.kind with
  | .purchaseReversal =>
    let decreased := running - unitsAbs
    if decreased < 0 then 0 else decreased
  | .redemptionReversal => running + unitsAbs
  | .redemption =>
    let decreased := running - unitsAbs
    if decreased < 0 then 0 else decreased
  | .addition | .negativeAddition =>
    if tx.units < 0 then
      let decreased := running - unitsAbs
      if decreased < 0 then 0 else decreased
    else running + unitsAbs
  | .dividendPayout =>
    if tx.units < 0 then
      let decreased := running - unitsAbs
      if decreased < 0 then 0 else decreased
    else running
  | .auxiliary => running

def isRelevantBalanceTx (tx : KernelTransaction) : Bool :=
  tx.units != 0 && !isAuxiliary tx.kind

/-- Explicit running-balance resolution returning `none` when the FIFO
fallback should be used. -/
def explicitLatestUnits (transactions : List KernelTransaction) : Option Int :=
  if !(transactions.any (fun tx => tx.balance != 0)) then
    none
  else
    let resolved := transactions.foldl
      (fun running tx =>
        if !isRelevantBalanceTx tx then running
        else if tx.balance != 0 || !isAdditionType tx.kind then some tx.balance
        else
          match running with
          | none => none
          | some current => some (applyLatestAdjustment current tx))
      none
    match resolved with
    | none => none
    | some balance => some (suppressFractionalDust balance)

def fifoFallbackLatestUnits (transactions : List KernelTransaction) : Int :=
  suppressFractionalDust (replaySummary transactions).remainingUnits

/-- Latest units resolution mirroring `get_latest_units` exact adapter. -/
def latestUnitsFromTransactions (transactions : List KernelTransaction) : Int :=
  match explicitLatestUnits transactions with
  | some balance => balance
  | none => fifoFallbackLatestUnits transactions

/-- Fixture certificate input for one holdings/FIFO scenario case. -/
structure FifoCase where
  transactions : List KernelTransaction
  expectedLotCount : Nat
  expectedDepletionCount : Nat
  expectedRemainingUnits : Int
  expectedDepletedUnits : Int
  expectedCostBasis : Int
  expectedProceeds : Int
  expectedRealizedGain : Int
  expectedLatestUnits : Int

/-- Kernel-checkable certificate for one holdings/FIFO scenario case. -/
def certifyFifoCase (c : FifoCase) : Bool :=
  let summary := replaySummary c.transactions
  let latest := latestUnitsFromTransactions c.transactions
  summary.lotCount == c.expectedLotCount &&
    summary.depletionCount == c.expectedDepletionCount &&
    summary.remainingUnits == c.expectedRemainingUnits &&
    summary.depletedUnits == c.expectedDepletedUnits &&
    summary.totalCostBasis == c.expectedCostBasis &&
    summary.totalProceeds == c.expectedProceeds &&
    summary.totalRealizedGain == c.expectedRealizedGain &&
    latest == c.expectedLatestUnits

/-- Four FIFO order proof obligations mirroring the Rust kernel. -/

theorem consumeLots_nonpos (lots : List KernelLot) (requested : Int)
    (redemptionDate : CivilDate) (redemptionNav : Int)
    (hNonpos : requested ≤ 0) :
    consumeLots lots requested redemptionDate redemptionNav =
      (lots, [], requested) := by
  cases lots with
  | nil => rfl
  | cons lot rest =>
    simp [consumeLots, hNonpos]

theorem consumeLots_length (lots : List KernelLot) (requested : Int)
    (redemptionDate : CivilDate) (redemptionNav : Int) :
    (consumeLots lots requested redemptionDate redemptionNav).1.length = lots.length := by
  induction lots generalizing requested with
  | nil => rfl
  | cons lot rest ih =>
    unfold consumeLots
    split
    · rfl
    · rename_i hNotRequested
      split
      · have h := ih requested
        simp [h]
      · have h := ih (requested - depleteUnits lot.remainingUnits requested)
        simp [h]

/-- Redemptions consume the earliest active lot first: a request fully
satisfied by the first positive lot leaves every later lot untouched. -/
theorem consumeLots_takes_earliest (first second : KernelLot)
    (rest : List KernelLot) (requested : Int)
    (redemptionDate : CivilDate) (redemptionNav : Int)
    (hFirstPositive : 0 < first.remainingUnits)
    (hRequestPositive : 0 < requested)
    (hWithinFirst : requested ≤ first.remainingUnits) :
    (consumeLots (first :: second :: rest) requested redemptionDate redemptionNav).1 =
      ({ first with remainingUnits := first.remainingUnits - requested } :: second :: rest) := by
  rw [consumeLots]
  have hConsumed := depleteUnits_eq_requested first.remainingUnits requested
    hRequestPositive hWithinFirst
  have hZero : requested - requested = 0 := by omega
  have hRest := consumeLots_nonpos (second :: rest) 0 redemptionDate redemptionNav
    (by omega)
  split
  · exfalso; omega
  · split
    · exfalso; omega
    · simp only [hConsumed, hZero, hRest]

/-- When the first lot is exhausted, the remainder continues with the next lot
in list order. -/
theorem consumeLots_continues_to_next (first second : KernelLot)
    (rest : List KernelLot) (requested : Int)
    (redemptionDate : CivilDate) (redemptionNav : Int)
    (hFirstPositive : 0 < first.remainingUnits)
    (hExceedsFirst : first.remainingUnits < requested) :
    (consumeLots (first :: second :: rest) requested redemptionDate redemptionNav).1 =
      ({ first with remainingUnits := 0 } ::
        (consumeLots (second :: rest) (requested - first.remainingUnits)
          redemptionDate redemptionNav).1) := by
  conv =>
    lhs
    rw [consumeLots]
  have hConsumed : depleteUnits first.remainingUnits requested = first.remainingUnits := by
    unfold depleteUnits
    split
    · omega
    · split
      · rename_i hLt
        omega
      · rfl
  have hZero : first.remainingUnits - first.remainingUnits = 0 := by omega
  split
  · exfalso; omega
  · split
    · exfalso; omega
    · simp only [hConsumed, hZero]

end PortfolioSpec.Fifo
