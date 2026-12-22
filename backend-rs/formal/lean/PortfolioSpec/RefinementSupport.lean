import PortfolioSpec.Arithmetic
import PortfolioSpec.Dates
import PortfolioSpec.Tax.Classification

namespace PortfolioSpec.RefinementSupport

open PortfolioSpec
open PortfolioSpec.Dates
open PortfolioSpec.Tax.Classification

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

end PortfolioSpec.RefinementSupport
