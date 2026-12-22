import PortfolioSpec.Arithmetic
import PortfolioSpec.Dates
import PortfolioSpec.Tax.Classification
import PortfolioSpec.Tax.Grandfathering
import PortfolioSpec.Tax.LossSetOff

namespace PortfolioSpec.Tax.Rules

open PortfolioSpec
open PortfolioSpec.Dates
open PortfolioSpec.Tax.Classification
open PortfolioSpec.Tax.Grandfathering

/-- Statutory three-year ELSS lock-in expiry (purchase date + 36 months). -/
def elssLockInExpiry (purchaseDate : CivilDate) : CivilDate :=
  addMonths purchaseDate 36

/-- Returns `true` when an ELSS lot is still locked as of `asOf`. -/
def isLotLocked (purchaseDate asOf : CivilDate) : Bool :=
  CivilDate.lt asOf (elssLockInExpiry purchaseDate)

/-- Resolved exit-load fund category. -/
inductive ExitLoadCategory where
  | Exempt
  | Overnight
  | Liquid
  | Arbitrage
  | ParagParikhFlexi
  | Equity
  | Debt
deriving BEq, DecidableEq, Repr

/-- Exact rational exit-load rate for a resolved category and holding period. -/
def exitLoadRate (category : ExitLoadCategory) (holdingDays : Int) : Rate :=
  let days := if holdingDays < 0 then 0 else holdingDays
  match category with
  | ExitLoadCategory.Exempt | ExitLoadCategory.Overnight => { num := 0, den := 1 }
  | ExitLoadCategory.Liquid =>
    if days == 0 || days == 1 then { num := 70, den := 1_000_000 }
    else if days == 2 then { num := 65, den := 1_000_000 }
    else if days == 3 then { num := 60, den := 1_000_000 }
    else if days == 4 then { num := 55, den := 1_000_000 }
    else if days == 5 then { num := 50, den := 1_000_000 }
    else if days == 6 then { num := 45, den := 1_000_000 }
    else { num := 0, den := 1 }
  | ExitLoadCategory.Arbitrage =>
    if days < 30 then { num := 25, den := 10_000 } else { num := 0, den := 1 }
  | ExitLoadCategory.ParagParikhFlexi =>
    if days < 365 then { num := 2, den := 100 }
    else if days < 730 then { num := 1, den := 100 }
    else { num := 0, den := 1 }
  | ExitLoadCategory.Equity =>
    if days < 365 then { num := 1, den := 100 } else { num := 0, den := 1 }
  | ExitLoadCategory.Debt =>
    if days < 90 then { num := 5, den := 1_000 } else { num := 0, den := 1 }

/-- Applies a rate when its denominator is strictly positive, otherwise zero. -/
def safeApplyRate (amount : Int) (rate : Rate) : Int :=
  if h : 0 < rate.den then applyRate amount rate h else 0

/-- Computes exit load in paise from a category/dates or metadata rate override. -/
def exitLoadAmount (value : Int) (category : ExitLoadCategory)
    (buyDate sellDate : CivilDate) (overrideRate : Option Rate) : Int :=
  match overrideRate with
  | some rate => safeApplyRate value rate
  | none =>
    let rawDays := daysBetween buyDate sellDate
    let days := if rawDays < 0 then 0 else rawDays
    safeApplyRate value (exitLoadRate category days)

/-- Remaining Section 112A harvesting exemption capacity. -/
def harvestCap (exemptionLimit realizedLtcgFy : Int) : Int :=
  let remaining := exemptionLimit - realizedLtcgFy
  if remaining > 0 then remaining else 0

/-- Caps a lot's harvestable gain to the non-negative remaining exemption. -/
def harvestableGain (lotGain remainingExemption : Int) : Int :=
  let cap := if remainingExemption > 0 then remainingExemption else 0
  if lotGain < cap then lotGain else cap

/-- Result of numeric single-lot redemption simulation. -/
structure SellSimulationResult where
  estimatedValue : Int
  exitLoad : Int
  gainResult : GainResult

/-- Simulates tax and exit load for a single lot, mirroring
`portfolio_exact::tax::rules::simulate_sell_numeric`. -/
def simulateSell (isEquity : Bool) (buyDate sellDate : CivilDate)
    (units buyNav sellNav : Int) (taxSlab : Rate)
    (grandfatherNav : Option Int) (exitRate : Rate) : SellSimulationResult :=
  let gross := navTimesUnits units sellNav
  let exitLoad := safeApplyRate gross exitRate
  let gainResult := calculateGain isEquity buyDate sellDate units buyNav sellNav
    taxSlab grandfatherNav exitLoad false
  { estimatedValue := gross, exitLoad := exitLoad, gainResult := gainResult }

/-- Fixture case for a single-lot sell simulation / unrealized tax projection. -/
structure SellSimulationCase where
  isEquity : Bool
  buyDate : CivilDate
  sellDate : CivilDate
  units : Int
  buyNav : Int
  sellNav : Int
  taxSlab : Rate
  grandfatherNav : Option Int
  exitLoadRate : Rate
  expectedValue : Int
  expectedExitLoad : Int
  expectedDeemedCost : Int
  expectedGain : Int
  expectedTaxBeforeCess : Int
  expectedCess : Int
  expectedEstimatedTax : Int
  expectedTaxKind : TaxKind
  expectedSection : TaxSectionKind
  expectedRate : Rate

/-- One exit-load tier check within a scenario. -/
structure ExitLoadCheck where
  category : ExitLoadCategory
  buyDate : CivilDate
  sellDate : CivilDate
  value : Int
  overrideRate : Option Rate
  expectedLoad : Int

/-- Numeric harvesting projection case. -/
structure HarvestCase where
  exemptionLimit : Int
  realizedLtcgFy : Int
  lotGain : Int
  expectedRemainingExemption : Int
  expectedHarvestableGain : Int
  elssBuyDate : CivilDate
  elssAsOf : CivilDate
  expectedElssExpiry : CivilDate
  expectedElssLocked : Bool
  ppBuyDate : CivilDate
  ppAsOf : CivilDate
  expectedPpExitLoadRate : Rate
  taxRate : Rate
  expectedTaxSavings : Int

/-- Cost inflation index table coverage case. -/
structure CiiTableCase where
  rangeStart : Int
  rangeCount : Int
  outOfRangeYear : Int
  expectedAllPresent : Bool
  expectedOutNone : Bool

def optionIsSome {α : Type} : Option α → Bool
  | some _ => true
  | none => false

def optionIsNone {α : Type} : Option α → Bool
  | some _ => false
  | none => true

def ciiRangeAllPresent (start count : Int) : Bool :=
  (List.range count.toNat).all (fun offset =>
    optionIsSome (costInflationIndex (start + Int.ofNat offset)))

/-- Scenario case union for the tax-rules domain. -/
inductive RulesCase where
  | sellSimulation (c : SellSimulationCase)
  | exitLoad (checks : List ExitLoadCheck)
  | harvest (c : HarvestCase)
  | ciiTable (c : CiiTableCase)

def certifySellSimulation (c : SellSimulationCase) : Bool :=
  let result := simulateSell c.isEquity c.buyDate c.sellDate c.units c.buyNav
    c.sellNav c.taxSlab c.grandfatherNav c.exitLoadRate
  result.estimatedValue == c.expectedValue &&
    result.exitLoad == c.expectedExitLoad &&
    result.gainResult.grossConsideration == c.expectedValue &&
    result.gainResult.deemedCostOfAcquisition == c.expectedDeemedCost &&
    result.gainResult.gain == c.expectedGain &&
    result.gainResult.taxBeforeCess == c.expectedTaxBeforeCess &&
    result.gainResult.cess == c.expectedCess &&
    result.gainResult.estimatedTax == c.expectedEstimatedTax &&
    result.gainResult.taxClass.taxKind == c.expectedTaxKind &&
    result.gainResult.taxClass.sectionKind == c.expectedSection &&
    rateEquals result.gainResult.taxRate c.expectedRate

def certifyExitLoadCheck (check : ExitLoadCheck) : Bool :=
  exitLoadAmount check.value check.category check.buyDate check.sellDate
    check.overrideRate == check.expectedLoad

def certifyHarvest (c : HarvestCase) : Bool :=
  let remaining := harvestCap c.exemptionLimit c.realizedLtcgFy
  let harvestable := harvestableGain c.lotGain remaining
  let elssExpiry := elssLockInExpiry c.elssBuyDate
  let elssLocked := isLotLocked c.elssBuyDate c.elssAsOf
  let ppRate := exitLoadRate ExitLoadCategory.ParagParikhFlexi
    (daysBetween c.ppBuyDate c.ppAsOf)
  let taxSavings := safeApplyRate harvestable c.taxRate
  elssExpiry == c.expectedElssExpiry &&
    remaining == c.expectedRemainingExemption &&
    harvestable == c.expectedHarvestableGain &&
    elssLocked == c.expectedElssLocked &&
    rateEquals ppRate c.expectedPpExitLoadRate &&
    taxSavings == c.expectedTaxSavings

def certifyCiiTable (c : CiiTableCase) : Bool :=
  ciiRangeAllPresent c.rangeStart c.rangeCount == c.expectedAllPresent &&
    optionIsNone (costInflationIndex c.outOfRangeYear) == c.expectedOutNone

/-- Kernel-checkable certificate for one tax-rules scenario. -/
def certifyRulesCase (c : RulesCase) : Bool :=
  match c with
  | RulesCase.sellSimulation sim => certifySellSimulation sim
  | RulesCase.exitLoad checks => checks.all certifyExitLoadCheck
  | RulesCase.harvest harvest => certifyHarvest harvest
  | RulesCase.ciiTable cii => certifyCiiTable cii

-- Universal rule theorems.
theorem elssLockInExpiry_leapDay :
    elssLockInExpiry { year := 2016, month := 2, day := 29 } =
      { year := 2019, month := 2, day := 28 } := by
  decide

theorem elss_lot_locked_before_expiry :
    isLotLocked { year := 2023, month := 1, day := 1 }
      { year := 2025, month := 3, day := 15 } = true := by
  decide

theorem elss_lot_unlocked_on_expiry :
    isLotLocked { year := 2023, month := 1, day := 1 }
      { year := 2026, month := 1, day := 1 } = false := by
  decide

theorem elss_leap_day_unlocked_on_expiry :
    isLotLocked { year := 2016, month := 2, day := 29 }
      { year := 2019, month := 2, day := 28 } = false := by
  decide

theorem exitLoadRate_tier_boundaries :
    rateEquals (exitLoadRate ExitLoadCategory.Equity 364) { num := 1, den := 100 } = true ∧
      rateEquals (exitLoadRate ExitLoadCategory.Equity 365) { num := 0, den := 1 } = true ∧
      rateEquals (exitLoadRate ExitLoadCategory.Arbitrage 29) { num := 25, den := 10_000 } = true ∧
      rateEquals (exitLoadRate ExitLoadCategory.Arbitrage 30) { num := 0, den := 1 } = true ∧
      rateEquals (exitLoadRate ExitLoadCategory.Debt 89) { num := 5, den := 1_000 } = true ∧
      rateEquals (exitLoadRate ExitLoadCategory.Debt 90) { num := 0, den := 1 } = true ∧
      rateEquals (exitLoadRate ExitLoadCategory.Liquid 0) { num := 70, den := 1_000_000 } = true ∧
      rateEquals (exitLoadRate ExitLoadCategory.Liquid 7) { num := 0, den := 1 } = true ∧
      rateEquals (exitLoadRate ExitLoadCategory.ParagParikhFlexi 364) { num := 2, den := 100 } = true ∧
      rateEquals (exitLoadRate ExitLoadCategory.ParagParikhFlexi 365) { num := 1, den := 100 } = true ∧
      rateEquals (exitLoadRate ExitLoadCategory.ParagParikhFlexi 730) { num := 0, den := 1 } = true := by
  decide

theorem rate_ite_den_positive (cond : Prop) [Decidable cond] (a b : Rate)
    (ha : 0 < a.den) (hb : 0 < b.den) : 0 < (if cond then a else b).den := by
  by_cases h : cond <;> simp [h, ha, hb]

theorem rate_ite_num_nonnegative (cond : Prop) [Decidable cond] (a b : Rate)
    (ha : 0 ≤ a.num) (hb : 0 ≤ b.num) : 0 ≤ (if cond then a else b).num := by
  by_cases h : cond <;> simp [h, ha, hb]

theorem exitLoadRate_den_positive (category : ExitLoadCategory) (days : Int) :
    0 < (exitLoadRate category days).den := by
  cases category <;> unfold exitLoadRate <;> dsimp only <;>
    repeat' (first | apply rate_ite_den_positive | decide)

theorem exitLoadRate_num_nonnegative (category : ExitLoadCategory) (days : Int) :
    0 ≤ (exitLoadRate category days).num := by
  cases category <;> unfold exitLoadRate <;> dsimp only <;>
    repeat' (first | apply rate_ite_num_nonnegative | decide)

theorem roundDivEven_nonnegative (num den : Int) (h : 0 < den) (hnum : 0 ≤ num) :
    0 ≤ roundDivEven num den h := by
  unfold roundDivEven
  dsimp only
  have hq : 0 ≤ num / den := Int.ediv_nonneg hnum (by omega)
  have hr : 0 ≤ num % den := Int.emod_nonneg num (by omega)
  repeat' split <;> omega

theorem safeApplyRate_nonnegative (amount : Int) (rate : Rate)
    (hamount : 0 ≤ amount) (hnum : 0 ≤ rate.num) (hden : 0 < rate.den) :
    0 ≤ safeApplyRate amount rate := by
  unfold safeApplyRate
  rw [dite_eq_left hden]
  unfold applyRate
  exact roundDivEven_nonnegative (amount * rate.num) rate.den hden
    (Int.mul_nonneg hamount hnum)

theorem exitLoadAmount_nonnegative (value : Int) (category : ExitLoadCategory)
    (buyDate sellDate : CivilDate) (overrideRate : Option Rate)
    (hvalue : 0 ≤ value)
    (hoverride : ∀ rate, overrideRate = some rate → 0 ≤ rate.num ∧ 0 < rate.den) :
    0 ≤ exitLoadAmount value category buyDate sellDate overrideRate := by
  unfold exitLoadAmount
  cases overrideRate with
  | some rate =>
    have hbound := hoverride rate rfl
    exact safeApplyRate_nonnegative value rate hvalue hbound.1 hbound.2
  | none =>
    have hnum := exitLoadRate_num_nonnegative category
      (let rawDays := daysBetween buyDate sellDate
       if rawDays < 0 then 0 else rawDays)
    have hden := exitLoadRate_den_positive category
      (let rawDays := daysBetween buyDate sellDate
       if rawDays < 0 then 0 else rawDays)
    exact safeApplyRate_nonnegative value _ hvalue hnum hden

theorem harvestCap_nonnegative (limit realized : Int) :
    0 ≤ harvestCap limit realized := by
  unfold harvestCap
  dsimp only
  split <;> omega

theorem harvestCap_le_limit (limit realized : Int) (hlimit : 0 ≤ limit)
    (hrealized : 0 ≤ realized) : harvestCap limit realized ≤ limit := by
  unfold harvestCap
  dsimp only
  split <;> omega

theorem harvestableGain_le_remaining (lotGain remaining : Int) :
    harvestableGain lotGain remaining ≤ (if remaining < 0 then 0 else remaining) := by
  unfold harvestableGain
  dsimp only
  split
  · rename_i hpos
    have hnonneg : (if remaining < 0 then (0 : Int) else remaining) = remaining := by
      split <;> omega
    rw [hnonneg]
    split <;> omega
  · have hnonpos : (if remaining < 0 then (0 : Int) else remaining) = 0 := by
      split <;> omega
    rw [hnonpos]
    split <;> omega

theorem harvestableGain_le_lotGain (lotGain remaining : Int) :
    harvestableGain lotGain remaining ≤ lotGain := by
  unfold harvestableGain
  dsimp only
  split
  · split <;> omega
  · split <;> omega

theorem harvestableGain_nonnegative (lotGain remaining : Int) (hlot : 0 ≤ lotGain) :
    0 ≤ harvestableGain lotGain remaining := by
  unfold harvestableGain
  dsimp only
  split <;> split <;> omega

end PortfolioSpec.Tax.Rules
