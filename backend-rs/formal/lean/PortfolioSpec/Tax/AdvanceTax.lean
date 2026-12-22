import PortfolioSpec.Arithmetic
import PortfolioSpec.Dates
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

def quarterTotalsFor (quarter : AdvanceTaxQuarter)
    (points : List GainPoint) : QuarterTotals :=
  points.foldl (fun acc point =>
    if point.quarter == quarter then addGainPoint acc point else acc) emptyQuarterTotals

/-- Aggregate points into the six statutory Table F quarter totals. -/
def tableFQuarterTotals (points : List GainPoint) : List QuarterTotals :=
  allQuarters.map (fun quarter => quarterTotalsFor quarter points)

/-- Annual aggregate of Table F gain and tax totals. -/
structure AnnualTotals where
  totalGain : Int
  estimatedTax : Int

def sumQuarterGains (quarters : List QuarterTotals) : Int :=
  quarters.foldl (fun acc quarter => acc + quarter.totalGain) 0

def sumQuarterEstimatedTax (quarters : List QuarterTotals) : Int :=
  quarters.foldl (fun acc quarter => acc + quarter.estimatedTax) 0

/-- Annual aggregate derived from the six Table F quarter totals. -/
def annualAggregate (points : List GainPoint) : AnnualTotals :=
  let quarters := tableFQuarterTotals points
  { totalGain := sumQuarterGains quarters
    estimatedTax := sumQuarterEstimatedTax quarters }

/-- Table F quarterly sum equals the annual gain total by construction of the
shared aggregation model. -/
theorem tableF_sum_equals_annual_gain (points : List GainPoint) :
    sumQuarterGains (tableFQuarterTotals points) =
      (annualAggregate points).totalGain := rfl

/-- Table F quarterly estimated-tax sum equals the annual tax total. -/
theorem tableF_sum_equals_annual_tax (points : List GainPoint) :
    sumQuarterEstimatedTax (tableFQuarterTotals points) =
      (annualAggregate points).estimatedTax := rfl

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
  if financialYearStart ≥ 2024 then 12_500_000 else 10_000_000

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
