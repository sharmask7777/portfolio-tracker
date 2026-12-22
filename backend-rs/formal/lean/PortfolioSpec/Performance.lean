import PortfolioSpec.Arithmetic
import PortfolioSpec.Dates
import PortfolioSpec.Tax.Classification
import PortfolioSpec.Tax.Grandfathering

namespace PortfolioSpec.Performance

open PortfolioSpec
open PortfolioSpec.Dates
open PortfolioSpec.Tax.Classification
open PortfolioSpec.Tax.Grandfathering

/-- Exact absolute-return ratio `(current - invested) / invested`.
Non-positive invested capital yields the zero ratio `0/1`, matching the
production wrapper's guard behavior. -/
def absoluteReturnRatio (invested current : Int) : Rate :=
  if invested ≤ 0 then { num := 0, den := 1 }
  else { num := current - invested, den := invested }

theorem absoluteReturnRatio_nonpositive_invested (invested current : Int)
    (h : invested ≤ 0) :
    absoluteReturnRatio invested current = { num := 0, den := 1 } := by
  unfold absoluteReturnRatio
  simp [h]

theorem absoluteReturnRatio_zero_invested (current : Int) :
    absoluteReturnRatio 0 current = { num := 0, den := 1 } := by
  exact absoluteReturnRatio_nonpositive_invested 0 current (by omega)

theorem absoluteReturnRatio_den_positive (invested current : Int) :
    0 < (absoluteReturnRatio invested current).den := by
  unfold absoluteReturnRatio
  split
  · decide
  · rename_i h
    have hpos : 0 < invested := by omega
    exact hpos

theorem absoluteReturnRatio_gain_identity (invested current : Int)
    (hinvested : 0 < invested) :
    (absoluteReturnRatio invested current).num =
        current - invested ∧
      (absoluteReturnRatio invested current).den = invested := by
  unfold absoluteReturnRatio
  have hnot : ¬ invested ≤ 0 := by omega
  simp [hnot]

theorem absoluteReturnRatio_positive_gain (invested current : Int)
    (hinvested : 0 < invested) (hcurrent : invested < current) :
    0 < (absoluteReturnRatio invested current).num := by
  have h := absoluteReturnRatio_gain_identity invested current hinvested
  rw [h.1]
  omega

theorem absoluteReturnRatio_negative_gain (invested current : Int)
    (hinvested : 0 < invested) (hcurrent : current < invested) :
    (absoluteReturnRatio invested current).num < 0 := by
  have h := absoluteReturnRatio_gain_identity invested current hinvested
  rw [h.1]
  omega

theorem absoluteReturnRatio_zero_gain (invested current : Int)
    (hinvested : 0 < invested) (hcurrent : current = invested) :
    (absoluteReturnRatio invested current).num = 0 := by
  have h := absoluteReturnRatio_gain_identity invested current hinvested
  rw [h.1, hcurrent]
  omega

/-- Exact post-tax value `max(current - tax, 0)` using the production strict
`current > tax` comparison. -/
def postTaxValue (current tax : Int) : Int :=
  if current > tax then current - tax else 0

theorem postTaxValue_le_current (current tax : Int)
    (hcurrent : 0 ≤ current) (htax : 0 ≤ tax) :
    postTaxValue current tax ≤ current := by
  unfold postTaxValue
  split <;> omega

theorem postTaxValue_nonnegative (current tax : Int) :
    0 ≤ postTaxValue current tax := by
  unfold postTaxValue
  split <;> omega

theorem postTaxValue_positive_tax_strictly_less (current tax : Int)
    (hcurrent : 0 < current) (htax : 0 < tax) :
    postTaxValue current tax < current := by
  unfold postTaxValue
  split <;> omega

theorem postTaxValue_zero_tax (current : Int) (hcurrent : 0 ≤ current) :
    postTaxValue current 0 = current := by
  unfold postTaxValue
  by_cases hpos : current > 0
  · simp [hpos]
  · simp [hpos]
    omega

theorem postTaxValue_antitone_tax (current taxLow taxHigh : Int)
    (hle : taxLow ≤ taxHigh) :
    postTaxValue current taxHigh ≤ postTaxValue current taxLow := by
  unfold postTaxValue
  split <;> split <;> omega

/-- Returns `true` for holding periods below the 30-day XIRR guardrail. -/
def shortDurationFallback (holdingDays : Int) : Bool :=
  holdingDays < 30

/-- XIRR guardrail branch decisions. -/
inductive XirrGuardDecision where
  | invalid
  | absoluteReturn
  | annualized
deriving BEq, DecidableEq, Repr

/-- Decides the XIRR guard branch from holding days and flow direction totals. -/
def xirrGuard (holdingDays totalInvested totalRedeemed : Int) : XirrGuardDecision :=
  if totalInvested ≤ 0 ∨ totalRedeemed ≤ 0 then .invalid
  else if shortDurationFallback holdingDays then .absoluteReturn
  else .annualized

theorem xirrGuard_invalid_invested (holdingDays totalInvested totalRedeemed : Int)
    (h : totalInvested ≤ 0) :
    xirrGuard holdingDays totalInvested totalRedeemed = .invalid := by
  unfold xirrGuard
  simp [h]

theorem xirrGuard_invalid_redeemed (holdingDays totalInvested totalRedeemed : Int)
    (h : totalRedeemed ≤ 0) :
    xirrGuard holdingDays totalInvested totalRedeemed = .invalid := by
  unfold xirrGuard
  simp [h]

theorem xirrGuard_short_duration (holdingDays totalInvested totalRedeemed : Int)
    (hinvested : 0 < totalInvested) (hredeemed : 0 < totalRedeemed)
    (hdays : holdingDays < 30) :
    xirrGuard holdingDays totalInvested totalRedeemed = .absoluteReturn := by
  unfold xirrGuard shortDurationFallback
  have hleft : ¬ totalInvested ≤ 0 := by omega
  have hright : ¬ totalRedeemed ≤ 0 := by omega
  simp [hleft, hright, hdays]

theorem xirrGuard_thirty_days (totalInvested totalRedeemed : Int)
    (hinvested : 0 < totalInvested) (hredeemed : 0 < totalRedeemed) :
    xirrGuard 30 totalInvested totalRedeemed = .annualized := by
  unfold xirrGuard shortDurationFallback
  have hleft : ¬ totalInvested ≤ 0 := by omega
  have hright : ¬ totalRedeemed ≤ 0 := by omega
  have hdays : ¬ (30 : Int) < 30 := by omega
  simp [hleft, hright, hdays]

theorem xirrGuard_branch_iff_days_lt_30
    (holdingDays totalInvested totalRedeemed : Int)
    (hinvested : 0 < totalInvested) (hredeemed : 0 < totalRedeemed) :
    (xirrGuard holdingDays totalInvested totalRedeemed = .absoluteReturn) ↔
      holdingDays < 30 := by
  unfold xirrGuard shortDurationFallback
  have hleft : ¬ totalInvested ≤ 0 := by omega
  have hright : ¬ totalRedeemed ≤ 0 := by omega
  by_cases hdays : holdingDays < 30
  · simp [hleft, hright, hdays]
  · simp [hleft, hright, hdays]

/-- Exact rational XIRR clamp into `[-1, 10]` (integer-equivalent bounds). -/
def clampXirrRate (rate : Rate) : Rate :=
  if rate.den ≤ 0 then rate
  else if rate.num < -rate.den then { num := -1, den := 1 }
  else if rate.num > 10 * rate.den then { num := 10, den := 1 }
  else rate

theorem clampXirrRate_den_positive (rate : Rate) (hden : 0 < rate.den) :
    0 < (clampXirrRate rate).den := by
  unfold clampXirrRate
  have hnot : ¬ rate.den ≤ 0 := by omega
  by_cases hlow : rate.num < -rate.den
  · simp [hnot, hlow]
  · by_cases hhigh : rate.num > 10 * rate.den
    · simp [hnot, hlow, hhigh]
    · simp [hnot, hlow, hhigh, hden]

/-- The clamped rational rate always lies between `-1` and `10`. -/
theorem clampXirrRate_bounds (rate : Rate) (hden : 0 < rate.den) :
    -(clampXirrRate rate).den ≤ (clampXirrRate rate).num ∧
      (clampXirrRate rate).num ≤ 10 * (clampXirrRate rate).den := by
  unfold clampXirrRate
  have hnot : ¬ rate.den ≤ 0 := by omega
  by_cases hlow : rate.num < -rate.den
  · simp [hnot, hlow]
  · by_cases hhigh : rate.num > 10 * rate.den
    · simp [hnot, hlow, hhigh]
    · simp [hnot, hlow, hhigh]
      omega

theorem clampXirrRate_identity_within_bounds (rate : Rate) (hden : 0 < rate.den)
    (hlow : -rate.den ≤ rate.num) (hhigh : rate.num ≤ 10 * rate.den) :
    clampXirrRate rate = rate := by
  unfold clampXirrRate
  have hnot : ¬ rate.den ≤ 0 := by omega
  have hnotLow : ¬ rate.num < -rate.den := by omega
  have hnotHigh : ¬ rate.num > 10 * rate.den := by omega
  simp [hnot, hnotLow, hnotHigh]

/-- Exact rational real post-tax return `(1 + postTax)/(1 + inflation) - 1`. -/
def realPostTaxRate (postTax inflation : Rate) : Rate :=
  let onePlus := inflation.den + inflation.num
  { num := postTax.num * inflation.den - inflation.num * postTax.den
    den := postTax.den * onePlus }

/-- Rounds a rational rate scaled by `scale` with banker's rounding. -/
def rateScaled (rate : Rate) (scale : Int) : Int :=
  if h : 0 < rate.den then roundDivEven (rate.num * scale) rate.den h else 0

def rateScaled6 (rate : Rate) : Int :=
  rateScaled rate 1_000_000

def scaledRate6 (value : Int) : Rate :=
  { num := value, den := 1_000_000 }

def rateSubtract (left right : Rate) : Rate :=
  { num := left.num * right.den - right.num * left.den
    den := left.den * right.den }

def rateMultiply (left right : Rate) : Rate :=
  { num := left.num * right.num
    den := left.den * right.den }

def realPostTaxScaled6 (postTax : Option Rate) (inflation : Rate) : Option Int :=
  match postTax with
  | none => none
  | some postTaxRate =>
      if 0 < postTaxRate.den ∧ 0 < inflation.den ∧
          0 < inflation.den + inflation.num then
        some (rateScaled6 (realPostTaxRate postTaxRate inflation))
      else none

/-- Exact rational drag-attribution inputs. -/
structure DragInput where
  nominalXirr : Option Rate
  postTaxXirr : Option Rate
  debtTax : Int
  equityTax : Int
  cessAndOtherTax : Int
  cpiInflation : Rate
  taxSlab : Rate
  riskFreeNominalRate : Option Rate

/-- Drag-attribution computation result scaled by `10^6`. -/
structure DragComputation where
  realPostTaxScaled : Option Int
  debtDragScaled : Int
  equityDragScaled : Int
  cessAndOtherDragScaled : Int
  inflationDragScaled : Int
  totalTaxDragScaled : Int
  totalOverallDragScaled : Int
  benchmarkSpreadScaled : Option Int

def dragAttributionScaled (input : DragInput) : DragComputation :=
  let realScaled := realPostTaxScaled6 input.postTaxXirr input.cpiInflation
  let (debtDrag, equityDrag, cessDrag, inflationDrag) :=
    match input.nominalXirr, input.postTaxXirr, realScaled with
    | some nominal, some postTax, some real =>
        let raw := rateSubtract nominal postTax
        let totalTax := input.debtTax + input.equityTax + input.cessAndOtherTax
        let inflation := rateScaled6 (rateSubtract postTax (scaledRate6 real))
        if totalTax > 0 ∧ raw.num > 0 then
          let debt := rateScaled6
            (rateMultiply raw { num := input.debtTax, den := totalTax })
          let equity := rateScaled6
            (rateMultiply raw { num := input.equityTax, den := totalTax })
          let cess := rateScaled6
            (rateSubtract (rateSubtract raw (scaledRate6 debt))
              (scaledRate6 equity))
          (debt, equity, cess, inflation)
        else
          (0, 0, 0, inflation)
    | _, _, _ => (0, 0, 0, 0)
  let totalTaxDrag :=
    match input.nominalXirr, input.postTaxXirr with
    | some nominal, some postTax =>
        if nominal.num > 0 then
          let difference := rateSubtract nominal postTax
          let positive :=
            if difference.num > 0 then difference else { num := 0, den := 1 }
          rateScaled6 positive
        else 0
    | _, _ => 0
  let totalOverallDrag :=
    match input.nominalXirr, realScaled with
    | some nominal, some real =>
        rateScaled6 (rateSubtract nominal (scaledRate6 real))
    | _, _ => totalTaxDrag
  let benchmarkSpread :=
    match realScaled, input.riskFreeNominalRate with
    | some real, some riskFree =>
        let retentionRaw := rateSubtract { num := 1, den := 1 } input.taxSlab
        let retention :=
          if retentionRaw.num < 0 then { num := 0, den := 1 } else retentionRaw
        let riskFreePostTax := rateMultiply riskFree retention
        let riskFreeReal :=
          match realPostTaxScaled6 (some riskFreePostTax) input.cpiInflation with
          | some value => value
          | none => 0
        some (rateScaled6
          (rateSubtract (scaledRate6 real) (scaledRate6 riskFreeReal)))
    | _, _ => none
  { realPostTaxScaled := realScaled
    debtDragScaled := debtDrag
    equityDragScaled := equityDrag
    cessAndOtherDragScaled := cessDrag
    inflationDragScaled := inflationDrag
    totalTaxDragScaled := totalTaxDrag
    totalOverallDragScaled := totalOverallDrag
    benchmarkSpreadScaled := benchmarkSpread }

/-- External cash-flow direction classification. -/
inductive CashFlowDirection where
  | outflow
  | inflow
  | dividendReinvestment
deriving BEq, DecidableEq, Repr

/-- Signed external cash flow from an amount and direction. -/
def externalCashFlow (amount : Int) (direction : CashFlowDirection) : Int :=
  match direction with
  | .outflow => -intAbs amount
  | .inflow => intAbs amount
  | .dividendReinvestment => 0

theorem intAbs_nonnegative (value : Int) : 0 ≤ intAbs value := by
  unfold intAbs
  split <;> omega

theorem externalCashFlow_dividend_reinvestment (amount : Int) :
    externalCashFlow amount .dividendReinvestment = 0 := rfl

theorem externalCashFlow_outflow_nonpositive (amount : Int) :
    externalCashFlow amount .outflow ≤ 0 := by
  have h := intAbs_nonnegative amount
  simp [externalCashFlow]
  omega

theorem externalCashFlow_inflow_nonnegative (amount : Int) :
    0 ≤ externalCashFlow amount .inflow := by
  have h := intAbs_nonnegative amount
  simp [externalCashFlow]
  exact h

/-- Exact ratio equality against a rational expected numerator/denominator. -/
def ratioMatches (actual : Rate) (expectedNum expectedDen : Int) : Bool :=
  actual.num * expectedDen == expectedNum * actual.den

/-- Fixture case for one performance metrics projection. -/
structure MetricsCase where
  activeUnits : Int
  purchaseNav : Int
  currentNav : Int
  firstDate : CivilDate
  lastDate : CivilDate
  totalInvested : Int
  totalRedeemed : Int
  expectedInvested : Int
  expectedCurrent : Int
  expectedTotalGain : Int
  expectedAbsoluteReturnNum : Int
  expectedAbsoluteReturnDen : Int
  expectedDecision : XirrGuardDecision
  expectedHoldingDays : Int
  taxSlab : Option Rate
  isEquity : Bool
  expectedEstimatedTax : Option Int
  expectedPostTaxValue : Option Int
  expectedPostTaxReturnNum : Option Int
  expectedPostTaxReturnDen : Option Int

/-- Certifies exact performance metrics components and guardrail branch. -/
def certifyMetricsCase (c : MetricsCase) : Bool :=
  let invested := navTimesUnits c.activeUnits c.purchaseNav
  let current := navTimesUnits c.activeUnits c.currentNav
  let totalGain := current - invested
  let ratio := absoluteReturnRatio invested current
  let days := daysBetween c.firstDate c.lastDate
  let baseOk :=
    invested == c.expectedInvested &&
      current == c.expectedCurrent &&
      totalGain == c.expectedTotalGain &&
      ratioMatches ratio c.expectedAbsoluteReturnNum
        c.expectedAbsoluteReturnDen &&
      days == c.expectedHoldingDays &&
      xirrGuard days c.totalInvested c.totalRedeemed == c.expectedDecision
  let taxOk :=
    match c.taxSlab with
    | none =>
        c.expectedEstimatedTax == none &&
          c.expectedPostTaxValue == none &&
          c.expectedPostTaxReturnNum == none &&
          c.expectedPostTaxReturnDen == none
    | some slab =>
        let estimatedTax :=
          (calculateGain c.isEquity c.firstDate c.lastDate c.activeUnits
            c.purchaseNav c.currentNav slab none 0 false).estimatedTax
        let postTax := postTaxValue current estimatedTax
        let postRatio := absoluteReturnRatio invested postTax
        some estimatedTax == c.expectedEstimatedTax &&
          some postTax == c.expectedPostTaxValue &&
          match c.expectedPostTaxReturnNum, c.expectedPostTaxReturnDen with
          | some num, some den => ratioMatches postRatio num den
          | _, _ => false
  baseOk && taxOk

/-- Fixture case for one drag-attribution projection. -/
structure DragAttributionCase where
  input : DragInput
  expectedRealPostTaxXirr : Option Int
  expectedDebtDrag : Int
  expectedEquityDrag : Int
  expectedCessAndOtherDrag : Int
  expectedInflationDrag : Int
  expectedTotalTaxDrag : Int
  expectedTotalOverallDrag : Int
  expectedBenchmarkSpread : Option Int

def certifyDragAttributionCase (c : DragAttributionCase) : Bool :=
  let result := dragAttributionScaled c.input
  result.realPostTaxScaled == c.expectedRealPostTaxXirr &&
    result.debtDragScaled == c.expectedDebtDrag &&
    result.equityDragScaled == c.expectedEquityDrag &&
    result.cessAndOtherDragScaled == c.expectedCessAndOtherDrag &&
    result.inflationDragScaled == c.expectedInflationDrag &&
    result.totalTaxDragScaled == c.expectedTotalTaxDrag &&
    result.totalOverallDragScaled == c.expectedTotalOverallDrag &&
    result.benchmarkSpreadScaled == c.expectedBenchmarkSpread

/-- Fixture case for one cash-flow direction scenario. -/
structure CashFlowCase where
  amount : Int
  direction : CashFlowDirection
  expectedCashFlow : Int

def certifyCashFlowCase (c : CashFlowCase) : Bool :=
  externalCashFlow c.amount c.direction == c.expectedCashFlow

/-- Fixture case for one XIRR guardrail scenario check. -/
structure XirrGuardCase where
  holdingDays : Int
  totalInvested : Int
  totalRedeemed : Int
  expectedDecision : XirrGuardDecision
  expectedRatioNum : Option Int
  expectedRatioDen : Option Int
  expectedMinRate : Option Rate
  expectedMaxRate : Option Rate

def ratioMatchesOption (actual : Rate) (num den : Option Int) : Bool :=
  match num, den with
  | some expectedNum, some expectedDen => ratioMatches actual expectedNum expectedDen
  | none, none => true
  | _, _ => false

def clampBoundsCheck (minRate maxRate : Option Rate) : Bool :=
  match minRate, maxRate with
  | some minimum, some maximum =>
      let clampedMin := clampXirrRate minimum
      let clampedMax := clampXirrRate maximum
      let below := rateSubtract minimum { num := 1, den := 1 }
      let above := { num := maximum.num + maximum.den, den := maximum.den }
      rateEquals clampedMin minimum &&
        rateEquals clampedMax maximum &&
        rateEquals (clampXirrRate below) minimum &&
        rateEquals (clampXirrRate above) maximum
  | none, none => true
  | _, _ => false

/-- Certifies the guardrail branch, expected absolute-ratio projection, and
concrete clamp boundaries without claiming analytic solver convergence. -/
def certifyXirrGuardCase (c : XirrGuardCase) : Bool :=
  let decision := xirrGuard c.holdingDays c.totalInvested c.totalRedeemed
  let ratio := absoluteReturnRatio c.totalInvested c.totalRedeemed
  decision == c.expectedDecision &&
    ratioMatchesOption ratio c.expectedRatioNum c.expectedRatioDen &&
    clampBoundsCheck c.expectedMinRate c.expectedMaxRate

/-- Scenario case union for performance-domain certificates. -/
inductive PerformanceCase where
  | metrics (c : MetricsCase)
  | drag (c : DragAttributionCase)
  | cashFlow (c : CashFlowCase)

/-- Kernel-checkable certificate for one performance scenario. -/
def certifyPerformanceCase : PerformanceCase → Bool
  | .metrics c => certifyMetricsCase c
  | .drag c => certifyDragAttributionCase c
  | .cashFlow c => certifyCashFlowCase c

-- Concrete guard and boundary sanity checks.
#guard (absoluteReturnRatio 100000 150000).num == 50000 &&
  (absoluteReturnRatio 100000 150000).den == 100000
#guard (absoluteReturnRatio 0 150000).num == 0 &&
  (absoluteReturnRatio 0 150000).den == 1
#guard postTaxValue 150000 10400 == 139600
#guard xirrGuard 1 5000000 5197131 == XirrGuardDecision.absoluteReturn
#guard xirrGuard 30 5000000 5197131 == XirrGuardDecision.annualized
#guard rateEquals (clampXirrRate { num := 25, den := 1 }) { num := 10, den := 1 }
#guard rateEquals (clampXirrRate { num := -2, den := 1 }) { num := -1, den := 1 }

end PortfolioSpec.Performance
