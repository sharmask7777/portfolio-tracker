import PortfolioSpec.Arithmetic
import PortfolioSpec.Dates
import PortfolioSpec.Performance
import PortfolioSpec.Tax.Classification
import PortfolioSpec.Tax.Grandfathering
import PortfolioSpec.Tax.LossSetOff

namespace PortfolioSpec.RefinementSupport

open PortfolioSpec
open PortfolioSpec.Dates
open PortfolioSpec.Performance
open PortfolioSpec.Tax.Classification
open PortfolioSpec.Tax.Grandfathering
open PortfolioSpec.Tax.LossSetOff

/-- Total rounding wrapper: `none` for a non-positive denominator, so
refinement vectors can be encoded without carrying a positivity proof. -/
def roundOption (num den : Int) : Option Int :=
  if h : 0 < den then some (roundDivEven num den h) else none

/-- Observation encoding for `add_months` (always succeeds on valid dates). -/
def encodeAddMonths (date : CivilDate) (offset : Int) : List Int :=
  let shifted := addMonths date offset
  [1, shifted.year, shifted.month, shifted.day]

/-- 1-based ordinal for `HoldingKind`, matching the Rust runner's explicit match. -/
def holdingOrdinal : HoldingKind → Int
  | .ShortTerm => 1
  | .LongTerm => 2

/-- 1-based ordinal for `TaxKind`, matching the Rust runner's explicit match. -/
def taxKindOrdinal : TaxKind → Int
  | .Stcg => 1
  | .Ltcg => 2
  | .Slab => 3

/-- 1-based ordinal for `TaxSectionKind`, matching the Rust runner's explicit match. -/
def sectionOrdinal : TaxSectionKind → Int
  | .Sec111A15 => 1
  | .Sec111A20 => 2
  | .Sec112A10 => 3
  | .Sec112A12_5 => 4
  | .Sec50AA => 5
  | .Sec112Debt12_5 => 6
  | .Sec112Debt20 => 7
  | .Slab => 8

/-- Observation encoding for `classify`. -/
def encodeClassify (isEquity : Bool) (buyDate sellDate : CivilDate) (slab : Rate) : List Int :=
  let result := classify isEquity buyDate sellDate slab
  [holdingOrdinal result.holdingKind, taxKindOrdinal result.taxKind,
    sectionOrdinal result.sectionKind, result.rate.num, result.rate.den,
    result.holdingDays]

/-- One refinement vector for the deemed-cost kernel. -/
structure GrandfatheringVector where
  buy : CivilDate
  sell : CivilDate
  units : Int
  actualNav : Int
  sellNav : Int
  grandfatherNav : Option Int
  isEquity : Bool
  isAnchor : Bool
  expected : List Int

/-- Observation encoding for `compute_deemed_cost`. -/
def encodeDeemedCost (buy sell : CivilDate) (units actualNav sellNav : Int)
    (grandfatherNav : Option Int) (isEquity isAnchor : Bool) : List Int :=
  let result := computeDeemedCost buy sell units actualNav sellNav grandfatherNav isEquity isAnchor
  [result.deemedCost, if result.isGrandfathered then 1 else 0, result.fmvNav, result.totalFmv]

/-- Observation encoding for `setOff`. -/
def encodeSetOff (realizedStcg realizedLtcg realizedSlab : Int) : List Int :=
  let result := setOff realizedStcg realizedLtcg realizedSlab
  [result.stcg, result.ltcg, result.slab]

/-- 1-based ordinal for `AdvanceTaxQuarter`, matching the Rust runner's explicit match. -/
def advanceQuarterOrdinal : AdvanceTaxQuarter → Int
  | .Q1 => 1
  | .Q2A => 2
  | .Q2B => 3
  | .Q3 => 4
  | .Q4 => 5
  | .Q5 => 6

/-- Observation encoding for `advance_tax_quarter`. -/
def encodeAdvanceQuarter (date : CivilDate) : List Int :=
  [advanceQuarterOrdinal (advanceTaxQuarter date)]

/-- 1-based ordinal for `XirrGuardDecision`, matching the Rust runner's explicit match. -/
def xirrGuardOrdinal : XirrGuardDecision → Int
  | .invalid => 1
  | .absoluteReturn => 2
  | .annualized => 3

/-- Observation encoding for `xirr_guard`. -/
def encodeXirrGuard (holdingDays totalInvested totalRedeemed : Int) : List Int :=
  [xirrGuardOrdinal (xirrGuard holdingDays totalInvested totalRedeemed)]

end PortfolioSpec.RefinementSupport
