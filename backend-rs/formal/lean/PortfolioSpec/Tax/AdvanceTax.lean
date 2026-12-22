import PortfolioSpec.Arithmetic
import PortfolioSpec.Dates
import PortfolioSpec.Generated.Statutory
import PortfolioSpec.Tax.Classification
import PortfolioSpec.Tax.Grandfathering
import PortfolioSpec.Tax.LossSetOff

namespace PortfolioSpec.Tax.AdvanceTax

open PortfolioSpec
open PortfolioSpec.Dates
open PortfolioSpec.Tax.Classification
open PortfolioSpec.Tax.Grandfathering
open PortfolioSpec.Tax.LossSetOff

/-- One date-to-quarter expectation in an advance-tax scenario. -/
structure QuarterCheck where
  date : CivilDate
  expectedQuarter : AdvanceTaxQuarter

/-- Advance-tax quarter scenario fixture. -/
structure AdvanceTaxCase where
  checks : List QuarterCheck

/-- Kernel-checkable certificate for advance-tax quarter scenarios. -/
def certifyAdvanceTaxCase (c : AdvanceTaxCase) : Bool :=
  c.checks.all (fun check => advanceTaxQuarter check.date == check.expectedQuarter)

/-- All statutory quarters in chronological order. -/
def allQuarters : List AdvanceTaxQuarter :=
  [AdvanceTaxQuarter.Q1, AdvanceTaxQuarter.Q2A, AdvanceTaxQuarter.Q2B,
    AdvanceTaxQuarter.Q3, AdvanceTaxQuarter.Q4, AdvanceTaxQuarter.Q5]

/-- One realized-gain point entering Schedule CG Table F. -/
structure GainPoint where
  quarter : AdvanceTaxQuarter
  sectionKind : TaxSectionKind
  gain : Int
  taxBeforeCess : Int
  cess : Int
  estimatedTax : Int

/-- Seven numeric Table F buckets for one quarter. -/
structure QuarterBuckets where
  stcg15 : Int := 0
  stcg20 : Int := 0
  ltcg10 : Int := 0
  ltcg12_5 : Int := 0
  debtLtcg12_5 : Int := 0
  debtLtcg20 : Int := 0
  slab : Int := 0

/-- Aggregated numeric totals for one Table F quarter. -/
structure QuarterTotals where
  buckets : QuarterBuckets := {}
  totalGain : Int := 0
  taxBeforeCess : Int := 0
  cess : Int := 0
  estimatedTax : Int := 0

def emptyQuarterTotals : QuarterTotals := {}

def addGainPoint (totals : QuarterTotals) (point : GainPoint) : QuarterTotals :=
  let buckets :=
    match point.sectionKind with
    | TaxSectionKind.Sec111A15 =>
      { totals.buckets with stcg15 := totals.buckets.stcg15 + point.gain }
    | TaxSectionKind.Sec111A20 =>
      { totals.buckets with stcg20 := totals.buckets.stcg20 + point.gain }
    | TaxSectionKind.Sec112A10 =>
      { totals.buckets with ltcg10 := totals.buckets.ltcg10 + point.gain }
    | TaxSectionKind.Sec112A12_5 =>
      { totals.buckets with ltcg12_5 := totals.buckets.ltcg12_5 + point.gain }
    | TaxSectionKind.Sec112Debt12_5 =>
      { totals.buckets with
          debtLtcg12_5 := totals.buckets.debtLtcg12_5 + point.gain }
    | TaxSectionKind.Sec112Debt20 =>
      { totals.buckets with debtLtcg20 := totals.buckets.debtLtcg20 + point.gain }
    | TaxSectionKind.Sec50AA | TaxSectionKind.Slab =>
      { totals.buckets with slab := totals.buckets.slab + point.gain }
  { buckets := buckets
    totalGain := totals.totalGain + point.gain
    taxBeforeCess := totals.taxBeforeCess + point.taxBeforeCess
    cess := totals.cess + point.cess
    estimatedTax := totals.estimatedTax + point.estimatedTax }

/-- Adds a gain point to an accumulator only when it belongs to `quarter`. -/
def quarterStep (quarter : AdvanceTaxQuarter)
    (acc : QuarterTotals) (point : GainPoint) : QuarterTotals :=
  if point.quarter == quarter then addGainPoint acc point else acc

def quarterTotalsFor (quarter : AdvanceTaxQuarter)
    (points : List GainPoint) : QuarterTotals :=
  points.foldl (quarterStep quarter) emptyQuarterTotals

/-- Aggregate points into the six statutory Table F quarter totals. -/
def tableFQuarterTotals (points : List GainPoint) : List QuarterTotals :=
  allQuarters.map (fun quarter => quarterTotalsFor quarter points)

/-- Annual aggregate of Table F gain and tax totals. -/
structure AnnualTotals where
  totalGain : Int
  estimatedTax : Int

/-- Folds a selected gain/tax field over points independently of Table F
bucket assignment. -/
def sumPointsFrom (select : GainPoint → Int) (init : Int)
    (points : List GainPoint) : Int :=
  points.foldl (fun acc point => acc + select point) init

/-- Step function for a selected field restricted to one statutory quarter. -/
def selectedStep (select : GainPoint → Int) (quarter : AdvanceTaxQuarter)
    (acc : Int) (point : GainPoint) : Int :=
  if point.quarter == quarter then acc + select point else acc

/-- Folds a selected field restricted to one statutory quarter. -/
def selectedSumFrom (select : GainPoint → Int) (quarter : AdvanceTaxQuarter)
    (init : Int) (points : List GainPoint) : Int :=
  points.foldl (selectedStep select quarter) init

/-- Sum of any field across a list of quarter totals. -/
def sumQuarterValues (get : QuarterTotals → Int)
    (quarters : List QuarterTotals) : Int :=
  quarters.foldl (fun acc quarter => acc + get quarter) 0

/-- Sum of quarter gain totals. -/
def sumQuarterGains (quarters : List QuarterTotals) : Int :=
  sumQuarterValues (fun quarter => quarter.totalGain) quarters

/-- Sum of quarter estimated-tax totals. -/
def sumQuarterEstimatedTax (quarters : List QuarterTotals) : Int :=
  sumQuarterValues (fun quarter => quarter.estimatedTax) quarters

/-- Annual aggregate folded directly over gain points, independently of the
six Table F quarter buckets. -/
def annualAggregate (points : List GainPoint) : AnnualTotals :=
  { totalGain := sumPointsFrom (fun point => point.gain) 0 points
    estimatedTax := sumPointsFrom (fun point => point.estimatedTax) 0 points }

theorem foldl_selected_shift (select : GainPoint → Int)
    (quarter : AdvanceTaxQuarter) (init : Int) (points : List GainPoint) :
    points.foldl (selectedStep select quarter) init =
      init + points.foldl (selectedStep select quarter) 0 := by
  induction points generalizing init with
  | nil => simp
  | cons point rest ih =>
    simp only [List.foldl_cons]
    cases hb : (point.quarter == quarter) with
    | false =>
      have hinit : selectedStep select quarter init point = init := by
        simp [selectedStep, hb]
      have hzero : selectedStep select quarter 0 point = 0 := by
        simp [selectedStep, hb]
      rw [hinit, hzero, ih init]
    | true =>
      have hinit : selectedStep select quarter init point = init + select point := by
        simp [selectedStep, hb]
      have hzero : selectedStep select quarter 0 point = select point := by
        simp [selectedStep, hb]
      rw [hinit, hzero, ih (init + select point), ih (select point)]
      omega

theorem selectedSumFrom_cons (select : GainPoint → Int)
    (quarter : AdvanceTaxQuarter) (point : GainPoint) (rest : List GainPoint) :
    selectedSumFrom select quarter 0 (point :: rest) =
      (if point.quarter == quarter then select point else 0) +
        selectedSumFrom select quarter 0 rest := by
  unfold selectedSumFrom
  simp only [List.foldl_cons]
  have hstep : selectedStep select quarter 0 point =
      (if point.quarter == quarter then select point else 0) := by
    unfold selectedStep
    split <;> omega
  rw [hstep]
  have hshift := foldl_selected_shift select quarter
    (if point.quarter == quarter then select point else 0) rest
  rw [hshift]

theorem foldl_sumPoints_shift (select : GainPoint → Int) (init : Int)
    (points : List GainPoint) :
    points.foldl (fun acc point => acc + select point) init =
      init + points.foldl (fun acc point => acc + select point) 0 := by
  induction points generalizing init with
  | nil => simp
  | cons point rest ih =>
    simp only [List.foldl_cons]
    rw [ih (init + select point), ih (0 + select point)]
    omega

theorem sumPointsFrom_cons (select : GainPoint → Int) (point : GainPoint)
    (rest : List GainPoint) :
    sumPointsFrom select 0 (point :: rest) =
      select point + sumPointsFrom select 0 rest := by
  unfold sumPointsFrom
  simp only [List.foldl_cons]
  have hshift := foldl_sumPoints_shift select (0 + select point) rest
  rw [hshift]
  omega

theorem foldl_quarter_field (get : QuarterTotals → Int)
    (select : GainPoint → Int) (quarter : AdvanceTaxQuarter)
    (points : List GainPoint) (init : QuarterTotals)
    (hadd : ∀ acc point, get (addGainPoint acc point) = get acc + select point) :
    get (points.foldl (quarterStep quarter) init) =
      get init + selectedSumFrom select quarter 0 points := by
  induction points generalizing init with
  | nil => simp [selectedSumFrom]
  | cons point rest ih =>
    simp only [List.foldl_cons]
    cases hb : (point.quarter == quarter) with
    | false =>
      have hstep : quarterStep quarter init point = init := by
        simp [quarterStep, hb]
      rw [hstep, ih init, selectedSumFrom_cons select quarter point rest]
      simp [hb]
    | true =>
      have hstep : quarterStep quarter init point = addGainPoint init point := by
        simp [quarterStep, hb]
      rw [hstep, ih (addGainPoint init point), hadd init point,
        selectedSumFrom_cons select quarter point rest]
      simp [hb]
      omega

theorem quarterTotalsFor_field (get : QuarterTotals → Int)
    (select : GainPoint → Int) (quarter : AdvanceTaxQuarter)
    (points : List GainPoint)
    (hadd : ∀ acc point, get (addGainPoint acc point) = get acc + select point)
    (hzero : get emptyQuarterTotals = 0) :
    get (quarterTotalsFor quarter points) =
      selectedSumFrom select quarter 0 points := by
  unfold quarterTotalsFor
  have hfold := foldl_quarter_field get select quarter points emptyQuarterTotals hadd
  simpa [hzero] using hfold

def selectedSix (select : GainPoint → Int) (point : GainPoint) : Int :=
  ((if point.quarter == AdvanceTaxQuarter.Q1 then select point else 0) +
    (if point.quarter == AdvanceTaxQuarter.Q2A then select point else 0) +
    (if point.quarter == AdvanceTaxQuarter.Q2B then select point else 0) +
    (if point.quarter == AdvanceTaxQuarter.Q3 then select point else 0) +
    (if point.quarter == AdvanceTaxQuarter.Q4 then select point else 0) +
    (if point.quarter == AdvanceTaxQuarter.Q5 then select point else 0))

theorem selectedSix_covers (select : GainPoint → Int) (point : GainPoint) :
    selectedSix select point = select point := by
  cases hq : point.quarter <;> simp [selectedSix, hq]

theorem selected_six_sum (select : GainPoint → Int) (points : List GainPoint) :
    selectedSumFrom select AdvanceTaxQuarter.Q1 0 points +
      selectedSumFrom select AdvanceTaxQuarter.Q2A 0 points +
      selectedSumFrom select AdvanceTaxQuarter.Q2B 0 points +
      selectedSumFrom select AdvanceTaxQuarter.Q3 0 points +
      selectedSumFrom select AdvanceTaxQuarter.Q4 0 points +
      selectedSumFrom select AdvanceTaxQuarter.Q5 0 points =
    sumPointsFrom select 0 points := by
  induction points with
  | nil => simp [selectedSumFrom, sumPointsFrom]
  | cons point rest ih =>
    rw [selectedSumFrom_cons select AdvanceTaxQuarter.Q1 point rest,
      selectedSumFrom_cons select AdvanceTaxQuarter.Q2A point rest,
      selectedSumFrom_cons select AdvanceTaxQuarter.Q2B point rest,
      selectedSumFrom_cons select AdvanceTaxQuarter.Q3 point rest,
      selectedSumFrom_cons select AdvanceTaxQuarter.Q4 point rest,
      selectedSumFrom_cons select AdvanceTaxQuarter.Q5 point rest,
      sumPointsFrom_cons select point rest]
    have hcover := selectedSix_covers select point
    unfold selectedSix at hcover
    omega

theorem sumQuarterValues_tableF (get : QuarterTotals → Int)
    (select : GainPoint → Int) (points : List GainPoint)
    (hadd : ∀ acc point, get (addGainPoint acc point) = get acc + select point)
    (hzero : get emptyQuarterTotals = 0) :
    sumQuarterValues get (tableFQuarterTotals points) =
      sumPointsFrom select 0 points := by
  unfold sumQuarterValues tableFQuarterTotals allQuarters
  simp only [List.map_cons, List.map_nil, List.foldl_cons, List.foldl_nil]
  rw [quarterTotalsFor_field get select AdvanceTaxQuarter.Q1 points hadd hzero,
    quarterTotalsFor_field get select AdvanceTaxQuarter.Q2A points hadd hzero,
    quarterTotalsFor_field get select AdvanceTaxQuarter.Q2B points hadd hzero,
    quarterTotalsFor_field get select AdvanceTaxQuarter.Q3 points hadd hzero,
    quarterTotalsFor_field get select AdvanceTaxQuarter.Q4 points hadd hzero,
    quarterTotalsFor_field get select AdvanceTaxQuarter.Q5 points hadd hzero]
  simpa using selected_six_sum select points

theorem tableF_sum_equals_annual_gain (points : List GainPoint) :
    sumQuarterGains (tableFQuarterTotals points) =
      (annualAggregate points).totalGain := by
  unfold sumQuarterGains annualAggregate
  exact sumQuarterValues_tableF (fun quarter => quarter.totalGain)
    (fun point => point.gain) points (by intro acc point; rfl) rfl

theorem tableF_sum_equals_annual_tax (points : List GainPoint) :
    sumQuarterEstimatedTax (tableFQuarterTotals points) =
      (annualAggregate points).estimatedTax := by
  unfold sumQuarterEstimatedTax annualAggregate
  exact sumQuarterValues_tableF (fun quarter => quarter.estimatedTax)
    (fun point => point.estimatedTax) points (by intro acc point; rfl) rfl

/-- Multi-point certificate across quarters and negative gains, comparing the
quarter-sum against the independent point fold. -/
theorem tableF_multi_point_aggregation_guard :
    sumQuarterGains (tableFQuarterTotals [
        { quarter := AdvanceTaxQuarter.Q2B, sectionKind := TaxSectionKind.Sec112A12_5,
          gain := 1_000_000, taxBeforeCess := 125_000, cess := 5_000, estimatedTax := 130_000 },
        { quarter := AdvanceTaxQuarter.Q2B, sectionKind := TaxSectionKind.Sec111A20,
          gain := 200_000, taxBeforeCess := 40_000, cess := 1_600, estimatedTax := 41_600 },
        { quarter := AdvanceTaxQuarter.Q4, sectionKind := TaxSectionKind.Sec50AA,
          gain := -50_000, taxBeforeCess := 0, cess := 0, estimatedTax := 0 }
      ]) = (annualAggregate [
        { quarter := AdvanceTaxQuarter.Q2B, sectionKind := TaxSectionKind.Sec112A12_5,
          gain := 1_000_000, taxBeforeCess := 125_000, cess := 5_000, estimatedTax := 130_000 },
        { quarter := AdvanceTaxQuarter.Q2B, sectionKind := TaxSectionKind.Sec111A20,
          gain := 200_000, taxBeforeCess := 40_000, cess := 1_600, estimatedTax := 41_600 },
        { quarter := AdvanceTaxQuarter.Q4, sectionKind := TaxSectionKind.Sec50AA,
          gain := -50_000, taxBeforeCess := 0, cess := 0, estimatedTax := 0 }
      ]).totalGain ∧
    sumQuarterEstimatedTax (tableFQuarterTotals [
        { quarter := AdvanceTaxQuarter.Q2B, sectionKind := TaxSectionKind.Sec112A12_5,
          gain := 1_000_000, taxBeforeCess := 125_000, cess := 5_000, estimatedTax := 130_000 },
        { quarter := AdvanceTaxQuarter.Q2B, sectionKind := TaxSectionKind.Sec111A20,
          gain := 200_000, taxBeforeCess := 40_000, cess := 1_600, estimatedTax := 41_600 },
        { quarter := AdvanceTaxQuarter.Q4, sectionKind := TaxSectionKind.Sec50AA,
          gain := -50_000, taxBeforeCess := 0, cess := 0, estimatedTax := 0 }
      ]) = (annualAggregate [
        { quarter := AdvanceTaxQuarter.Q2B, sectionKind := TaxSectionKind.Sec112A12_5,
          gain := 1_000_000, taxBeforeCess := 125_000, cess := 5_000, estimatedTax := 130_000 },
        { quarter := AdvanceTaxQuarter.Q2B, sectionKind := TaxSectionKind.Sec111A20,
          gain := 200_000, taxBeforeCess := 40_000, cess := 1_600, estimatedTax := 41_600 },
        { quarter := AdvanceTaxQuarter.Q4, sectionKind := TaxSectionKind.Sec50AA,
          gain := -50_000, taxBeforeCess := 0, cess := 0, estimatedTax := 0 }
      ]).estimatedTax := by
  decide

/-- Statutory quarter partition: every civil date resolves to one of the six
quarters. -/
theorem advanceTaxQuarter_partition (date : CivilDate) :
    advanceTaxQuarter date = AdvanceTaxQuarter.Q1 ∨
      advanceTaxQuarter date = AdvanceTaxQuarter.Q2A ∨
      advanceTaxQuarter date = AdvanceTaxQuarter.Q2B ∨
      advanceTaxQuarter date = AdvanceTaxQuarter.Q3 ∨
      advanceTaxQuarter date = AdvanceTaxQuarter.Q4 ∨
      advanceTaxQuarter date = AdvanceTaxQuarter.Q5 := by
  cases advanceTaxQuarter date <;> simp

/-- Q2A and Q2B are disjoint sub-periods around the 23-Jul-2024 Budget split. -/
theorem advanceTaxQuarter_q2a_not_q2b (date : CivilDate)
    (h : advanceTaxQuarter date = AdvanceTaxQuarter.Q2A) :
    advanceTaxQuarter date ≠ AdvanceTaxQuarter.Q2B := by
  rw [h]
  decide

theorem advanceTaxQuarter_q2b_not_q2a (date : CivilDate)
    (h : advanceTaxQuarter date = AdvanceTaxQuarter.Q2B) :
    advanceTaxQuarter date ≠ AdvanceTaxQuarter.Q2A := by
  rw [h]
  decide

-- Boundary model checks for the quarter split and fiscal-year wrap.
theorem advanceTaxQuarter_q1_end :
    advanceTaxQuarter { year := 2024, month := 6, day := 15 } = AdvanceTaxQuarter.Q1 := by
  decide

theorem advanceTaxQuarter_q2a_start :
    advanceTaxQuarter { year := 2024, month := 6, day := 16 } = AdvanceTaxQuarter.Q2A := by
  decide

theorem advanceTaxQuarter_q2a_end :
    advanceTaxQuarter { year := 2024, month := 7, day := 22 } = AdvanceTaxQuarter.Q2A := by
  decide

theorem advanceTaxQuarter_q2b_start :
    advanceTaxQuarter { year := 2024, month := 7, day := 23 } = AdvanceTaxQuarter.Q2B := by
  decide

theorem advanceTaxQuarter_q2b_end :
    advanceTaxQuarter { year := 2024, month := 9, day := 15 } = AdvanceTaxQuarter.Q2B := by
  decide

theorem advanceTaxQuarter_q3_start :
    advanceTaxQuarter { year := 2024, month := 9, day := 16 } = AdvanceTaxQuarter.Q3 := by
  decide

theorem advanceTaxQuarter_q3_end :
    advanceTaxQuarter { year := 2024, month := 12, day := 15 } = AdvanceTaxQuarter.Q3 := by
  decide

theorem advanceTaxQuarter_q4_start :
    advanceTaxQuarter { year := 2024, month := 12, day := 16 } = AdvanceTaxQuarter.Q4 := by
  decide

theorem advanceTaxQuarter_q4_end :
    advanceTaxQuarter { year := 2025, month := 3, day := 15 } = AdvanceTaxQuarter.Q4 := by
  decide

theorem advanceTaxQuarter_q5_start :
    advanceTaxQuarter { year := 2025, month := 3, day := 16 } = AdvanceTaxQuarter.Q5 := by
  decide

theorem advanceTaxQuarter_q5_end :
    advanceTaxQuarter { year := 2025, month := 3, day := 31 } = AdvanceTaxQuarter.Q5 := by
  decide

/-- ITR invariant failure classification mirroring
`portfolio_exact::tax::itr::ItrInvariantErrorKind`. -/
inductive ItrErrorKind where
  | ok
  | quarterlyMismatch
  | tableFBucketMismatch
  | tableFTaxMismatch
  | tableFQuarterTotalMismatch
  | negativeExemption
  | exemptionExceedsLimit
  | negativeTaxableGain
  | lossSetOffMismatch
  | arithmeticOverflow
deriving BEq, DecidableEq, Repr

/-- Numeric ITR invariant violation payload. -/
structure ItrViolation where
  kind : ItrErrorKind
  value : Int
  related : Int
deriving BEq, DecidableEq, Repr

/-- Numeric inputs and expected result for one ITR invariant check. -/
structure ItrInvariantCheck where
  financialYearStart : Int
  quarterlyGainSum : Int
  netRealized : Int
  exemptLtcg112a : Int
  eligibleLtcg112a : Option Int
  taxableStcg : Int
  taxableLtcg : Int
  taxableSlab : Int
  realizedStcg : Int
  realizedLtcg : Int
  realizedSlab : Int
  expectedError : ItrErrorKind
  expectedValue : Int
  expectedRelated : Int

/-- Section 112A annual exemption limit in paise. -/
def exemptionLimit (financialYearStart : Int) : Int :=
  if financialYearStart ≥ 2024 then
    PortfolioSpec.Generated.Statutory.exemptionLimitBudget2024
  else
    PortfolioSpec.Generated.Statutory.exemptionLimitPreBudget2024

def checkItrTaxable (c : ItrInvariantCheck) : Option ItrViolation :=
  if c.taxableStcg < 0 then
    some { kind := .negativeTaxableGain, value := c.taxableStcg, related := 0 }
  else if c.taxableLtcg < 0 then
    some { kind := .negativeTaxableGain, value := c.taxableLtcg, related := 0 }
  else if c.taxableSlab < 0 then
    some { kind := .negativeTaxableGain, value := c.taxableSlab, related := 0 }
  else
    let total := c.taxableStcg + c.taxableLtcg + c.taxableSlab
    if total < 0 then
      some { kind := .negativeTaxableGain, value := total, related := 0 }
    else
      let recomputed := setOff c.realizedStcg c.realizedLtcg c.realizedSlab
      if recomputed.stcg == c.taxableStcg &&
          recomputed.ltcg == c.taxableLtcg &&
          recomputed.slab == c.taxableSlab then
        none
      else
        some
          { kind := .lossSetOffMismatch
            value := recomputed.stcg + recomputed.ltcg + recomputed.slab
            related := total }

/-- Checks numeric ITR Schedule CG invariants in production order. -/
def checkItrInvariants (c : ItrInvariantCheck) : Option ItrViolation :=
  if c.quarterlyGainSum != c.netRealized then
    some
      { kind := .quarterlyMismatch
        value := c.quarterlyGainSum
        related := c.netRealized }
  else if c.exemptLtcg112a < 0 then
    some { kind := .negativeExemption, value := c.exemptLtcg112a, related := 0 }
  else
    let limit := exemptionLimit c.financialYearStart
    if c.exemptLtcg112a > limit then
      some
        { kind := .exemptionExceedsLimit
          value := c.exemptLtcg112a
          related := limit }
    else
      match c.eligibleLtcg112a with
      | some eligible =>
        if c.exemptLtcg112a > eligible then
          some
            { kind := .exemptionExceedsLimit
              value := c.exemptLtcg112a
              related := eligible }
        else checkItrTaxable c
      | none => checkItrTaxable c

def certifyItrInvariantCheck (c : ItrInvariantCheck) : Bool :=
  match checkItrInvariants c with
  | none =>
    c.expectedError == ItrErrorKind.ok && c.expectedValue == 0 &&
      c.expectedRelated == 0
  | some violation =>
    c.expectedError != ItrErrorKind.ok &&
      violation.kind == c.expectedError &&
      violation.value == c.expectedValue &&
      violation.related == c.expectedRelated

/-- Numeric gain-report projection for a single-lot FY-scoped report. -/
structure ReportTotalsCase where
  isEquity : Bool
  buyDate : CivilDate
  sellDate : CivilDate
  units : Int
  buyNav : Int
  sellNav : Int
  taxSlab : Rate
  grandfatherNav : Option Int
  expectedGain : Int
  expectedTaxBeforeCess : Int
  expectedCess : Int
  expectedEstimatedTax : Int
  expectedTaxKind : TaxKind
  expectedSection : TaxSectionKind
  expectedRate : Rate
  expectedQuarter : AdvanceTaxQuarter
  expectedTableFGain : Int
  expectedTableFTax : Int
  expectedSectionTotalGain : Int
  expectedSectionTotalTax : Int

/-- Kernel-checkable certificate for numeric FY report / Table F / section
total projections. -/
def certifyReportTotalsCase (c : ReportTotalsCase) : Bool :=
  let result := calculateGain c.isEquity c.buyDate c.sellDate c.units c.buyNav
    c.sellNav c.taxSlab c.grandfatherNav 0 false
  let quarter := advanceTaxQuarter c.sellDate
  let point : GainPoint :=
    { quarter := quarter
      sectionKind := result.taxClass.sectionKind
      gain := result.gain
      taxBeforeCess := result.taxBeforeCess
      cess := result.cess
      estimatedTax := result.estimatedTax }
  let quarterTotals := quarterTotalsFor c.expectedQuarter [point]
  result.gain == c.expectedGain &&
    result.taxBeforeCess == c.expectedTaxBeforeCess &&
    result.cess == c.expectedCess &&
    result.estimatedTax == c.expectedEstimatedTax &&
    result.taxClass.taxKind == c.expectedTaxKind &&
    result.taxClass.sectionKind == c.expectedSection &&
    rateEquals result.taxRate c.expectedRate &&
    quarter == c.expectedQuarter &&
    quarterTotals.totalGain == c.expectedTableFGain &&
    quarterTotals.estimatedTax == c.expectedTableFTax &&
    point.gain == c.expectedSectionTotalGain &&
    point.estimatedTax == c.expectedSectionTotalTax

/-- ITR scenario case: invariant gate checks or numeric report totals. -/
inductive ItrCase where
  | invariant (checks : List ItrInvariantCheck)
  | reportTotals (report : ReportTotalsCase)

/-- Kernel-checkable certificate for one ITR scenario. -/
def certifyItrCase (c : ItrCase) : Bool :=
  match c with
  | ItrCase.invariant checks => checks.all certifyItrInvariantCheck
  | ItrCase.reportTotals report => certifyReportTotalsCase report

theorem exemptionLimit_pre_budget : exemptionLimit 2023 = 10_000_000 := by decide

theorem exemptionLimit_post_budget : exemptionLimit 2024 = 12_500_000 := by decide

/-- Concrete quarterly-mismatch invariant check. -/
theorem itr_quarterly_mismatch_guard :
    (checkItrInvariants
      { financialYearStart := 2024
        quarterlyGainSum := 10_000
        netRealized := 50_000
        exemptLtcg112a := 5_000_000
        eligibleLtcg112a := none
        taxableStcg := 0
        taxableLtcg := 50_000
        taxableSlab := 0
        realizedStcg := 0
        realizedLtcg := 50_000
        realizedSlab := 0
        expectedError := .quarterlyMismatch
        expectedValue := 10_000
        expectedRelated := 50_000 }).map (fun v => v.kind) =
      some ItrErrorKind.quarterlyMismatch := by
  decide

end PortfolioSpec.Tax.AdvanceTax
