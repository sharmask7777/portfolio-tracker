import PortfolioSpec.Arithmetic
import PortfolioSpec.Dates
import PortfolioSpec.Generated.Statutory

namespace PortfolioSpec.Tax.Classification

open PortfolioSpec
open PortfolioSpec.Dates

/-- Holding period category under the Income Tax Act. -/
inductive HoldingKind where
  | ShortTerm
  | LongTerm
deriving BEq, DecidableEq, Repr

/-- Capital-gains tax treatment category. -/
inductive TaxKind where
  | Stcg
  | Ltcg
  | Slab
deriving BEq, DecidableEq, Repr

/-- Statutory section and rate regime under the Income Tax Act. -/
inductive TaxSectionKind where
  | Sec111A15
  | Sec111A20
  | Sec112A10
  | Sec112A12_5
  | Sec50AA
  | Sec112Debt12_5
  | Sec112Debt20
  | Slab
deriving BEq, DecidableEq, Repr

/-- Complete statutory classification result for a transaction or holding lot. -/
structure TaxClass where
  holdingKind : HoldingKind
  taxKind : TaxKind
  sectionKind : TaxSectionKind
  rate : Rate
  holdingDays : Int

/-- Reduced statutory rates mirroring `portfolio_exact::tax`, sourced from
`backend-rs/formal/data/statutory_constants.json`. -/
def rateEquityStcgPreBudget : Rate :=
  let (n, d) := PortfolioSpec.Generated.Statutory.rateEquityStcgPreBudget
  ⟨n, d⟩
def rateEquityStcgPostBudget : Rate :=
  let (n, d) := PortfolioSpec.Generated.Statutory.rateEquityStcgPostBudget
  ⟨n, d⟩
def rateEquityLtcgPreBudget : Rate :=
  let (n, d) := PortfolioSpec.Generated.Statutory.rateEquityLtcgPreBudget
  ⟨n, d⟩
def rateEquityLtcgPostBudget : Rate :=
  let (n, d) := PortfolioSpec.Generated.Statutory.rateEquityLtcgPostBudget
  ⟨n, d⟩
def rateDebtLtcgPreBudget : Rate :=
  let (n, d) := PortfolioSpec.Generated.Statutory.rateDebtLtcgPreBudget
  ⟨n, d⟩
def rateDebtLtcgPostBudget : Rate :=
  let (n, d) := PortfolioSpec.Generated.Statutory.rateDebtLtcgPostBudget
  ⟨n, d⟩
def defaultTaxSlab : Rate :=
  let (n, d) := PortfolioSpec.Generated.Statutory.rateDefaultSlab
  ⟨n, d⟩

/-- Bool equality on exact rational rates. -/
def rateEquals (a b : Rate) : Bool :=
  a.num == b.num && a.den == b.den

/-- Calendar-month long-term holding predicate with Budget 2024 debt threshold. -/
def isLongTermHolding (isEquity : Bool) (buyDate sellDate : CivilDate) : Bool :=
  let threshold :=
    if isEquity then 12
    else if CivilDate.leq budget2024Date sellDate then 24
    else 36
  let anniversary := addMonths buyDate threshold
  CivilDate.leq anniversary sellDate

/-- Classify a holding under Indian statutory capital-gains rules, mirroring
`portfolio_exact::tax::classify`. -/
def classify (isEquity : Bool) (buyDate sellDate : CivilDate) (slab : Rate) : TaxClass :=
  let holdingDays := daysBetween buyDate sellDate
  let postBudget := CivilDate.leq budget2024Date sellDate
  let postDebt := CivilDate.leq debtNewRegimeDate buyDate
  let isLtcg := isLongTermHolding isEquity buyDate sellDate
  let decision :=
    if isEquity then
      if isLtcg then
        if postBudget then
          (HoldingKind.LongTerm, TaxKind.Ltcg, TaxSectionKind.Sec112A12_5,
            rateEquityLtcgPostBudget)
        else
          (HoldingKind.LongTerm, TaxKind.Ltcg, TaxSectionKind.Sec112A10,
            rateEquityLtcgPreBudget)
      else if postBudget then
        (HoldingKind.ShortTerm, TaxKind.Stcg, TaxSectionKind.Sec111A20,
          rateEquityStcgPostBudget)
      else
        (HoldingKind.ShortTerm, TaxKind.Stcg, TaxSectionKind.Sec111A15,
          rateEquityStcgPreBudget)
    else if postDebt then
      (HoldingKind.ShortTerm, TaxKind.Slab, TaxSectionKind.Sec50AA, slab)
    else if isLtcg then
      if postBudget then
        (HoldingKind.LongTerm, TaxKind.Ltcg, TaxSectionKind.Sec112Debt12_5,
          rateDebtLtcgPostBudget)
      else
        (HoldingKind.LongTerm, TaxKind.Ltcg, TaxSectionKind.Sec112Debt20,
          rateDebtLtcgPreBudget)
    else
      (HoldingKind.ShortTerm, TaxKind.Slab, TaxSectionKind.Slab, slab)
  { holdingKind := decision.1
    taxKind := decision.2.1
    sectionKind := decision.2.2.1
    rate := decision.2.2.2
    holdingDays := holdingDays }

/-- Golden fixture input + expected classification for one scenario. -/
structure ClassificationCase where
  isEquity : Bool
  buyDate : CivilDate
  sellDate : CivilDate
  taxSlab : Rate
  expectedHoldingKind : HoldingKind
  expectedTaxKind : TaxKind
  expectedSectionKind : TaxSectionKind
  expectedTaxRate : Rate
  expectedHoldingDays : Int

/-- Kernel-checkable certificate for a classification scenario. -/
def certifyClassificationCase (c : ClassificationCase) : Bool :=
  let result := classify c.isEquity c.buyDate c.sellDate c.taxSlab
  result.holdingKind == c.expectedHoldingKind &&
    result.taxKind == c.expectedTaxKind &&
    result.sectionKind == c.expectedSectionKind &&
    rateEquals result.rate c.expectedTaxRate &&
    result.holdingDays == c.expectedHoldingDays

-- Threshold lemmas supporting classification certificates.
theorem leap_day_anniversary_is_long_term :
    isLongTermHolding true { year := 2016, month := 2, day := 29 }
      { year := 2017, month := 2, day := 28 } = true := by decide

theorem leap_day_anniversary_classification :
    (classify true { year := 2016, month := 2, day := 29 }
      { year := 2017, month := 2, day := 28 } defaultTaxSlab).holdingKind =
      HoldingKind.LongTerm ∧
    (classify true { year := 2016, month := 2, day := 29 }
      { year := 2017, month := 2, day := 28 } defaultTaxSlab).sectionKind =
      TaxSectionKind.Sec112A10 ∧
    (classify true { year := 2016, month := 2, day := 29 }
      { year := 2017, month := 2, day := 28 } defaultTaxSlab).holdingDays = 365 := by
  decide

theorem budget_cutoff_day_before_is_pre_budget :
    (classify true { year := 2024, month := 1, day := 1 }
      { year := 2024, month := 7, day := 22 } defaultTaxSlab).sectionKind =
      TaxSectionKind.Sec111A15 := by decide

theorem budget_cutoff_day_is_post_budget :
    (classify true { year := 2024, month := 1, day := 1 }
      { year := 2024, month := 7, day := 23 } defaultTaxSlab).sectionKind =
      TaxSectionKind.Sec111A20 := by decide

theorem debt_purchase_cutoff_day_is_sec50aa :
    (classify false { year := 2023, month := 4, day := 1 }
      { year := 2026, month := 5, day := 1 } defaultTaxSlab).sectionKind =
      TaxSectionKind.Sec50AA := by decide

theorem debt_purchase_day_before_is_pre_regime_ltcg :
    (classify false { year := 2023, month := 3, day := 31 }
      { year := 2026, month := 5, day := 1 } defaultTaxSlab).sectionKind =
      TaxSectionKind.Sec112Debt12_5 := by decide

-- #guard certificates for all 11 golden classification vectors.
#guard certifyClassificationCase {
  isEquity := true
  buyDate := { year := 2024, month := 1, day := 10 }
  sellDate := { year := 2024, month := 5, day := 15 }
  taxSlab := { num := 3, den := 10 }
  expectedHoldingKind := HoldingKind.ShortTerm
  expectedTaxKind := TaxKind.Stcg
  expectedSectionKind := TaxSectionKind.Sec111A15
  expectedTaxRate := { num := 3, den := 20 }
  expectedHoldingDays := 126 } == true

#guard certifyClassificationCase {
  isEquity := true
  buyDate := { year := 2024, month := 1, day := 10 }
  sellDate := { year := 2024, month := 8, day := 15 }
  taxSlab := { num := 3, den := 10 }
  expectedHoldingKind := HoldingKind.ShortTerm
  expectedTaxKind := TaxKind.Stcg
  expectedSectionKind := TaxSectionKind.Sec111A20
  expectedTaxRate := { num := 1, den := 5 }
  expectedHoldingDays := 218 } == true

#guard certifyClassificationCase {
  isEquity := true
  buyDate := { year := 2022, month := 1, day := 10 }
  sellDate := { year := 2024, month := 6, day := 15 }
  taxSlab := { num := 3, den := 10 }
  expectedHoldingKind := HoldingKind.LongTerm
  expectedTaxKind := TaxKind.Ltcg
  expectedSectionKind := TaxSectionKind.Sec112A10
  expectedTaxRate := { num := 1, den := 10 }
  expectedHoldingDays := 887 } == true

#guard certifyClassificationCase {
  isEquity := true
  buyDate := { year := 2022, month := 1, day := 10 }
  sellDate := { year := 2024, month := 8, day := 1 }
  taxSlab := { num := 3, den := 10 }
  expectedHoldingKind := HoldingKind.LongTerm
  expectedTaxKind := TaxKind.Ltcg
  expectedSectionKind := TaxSectionKind.Sec112A12_5
  expectedTaxRate := { num := 1, den := 8 }
  expectedHoldingDays := 934 } == true

#guard certifyClassificationCase {
  isEquity := true
  buyDate := { year := 2024, month := 1, day := 1 }
  sellDate := { year := 2024, month := 7, day := 23 }
  taxSlab := { num := 3, den := 10 }
  expectedHoldingKind := HoldingKind.ShortTerm
  expectedTaxKind := TaxKind.Stcg
  expectedSectionKind := TaxSectionKind.Sec111A20
  expectedTaxRate := { num := 1, den := 5 }
  expectedHoldingDays := 204 } == true

#guard certifyClassificationCase {
  isEquity := true
  buyDate := { year := 2024, month := 1, day := 1 }
  sellDate := { year := 2024, month := 7, day := 22 }
  taxSlab := { num := 3, den := 10 }
  expectedHoldingKind := HoldingKind.ShortTerm
  expectedTaxKind := TaxKind.Stcg
  expectedSectionKind := TaxSectionKind.Sec111A15
  expectedTaxRate := { num := 3, den := 20 }
  expectedHoldingDays := 203 } == true

#guard certifyClassificationCase {
  isEquity := false
  buyDate := { year := 2023, month := 5, day := 1 }
  sellDate := { year := 2023, month := 11, day := 1 }
  taxSlab := { num := 3, den := 10 }
  expectedHoldingKind := HoldingKind.ShortTerm
  expectedTaxKind := TaxKind.Slab
  expectedSectionKind := TaxSectionKind.Sec50AA
  expectedTaxRate := { num := 3, den := 10 }
  expectedHoldingDays := 184 } == true

#guard certifyClassificationCase {
  isEquity := false
  buyDate := { year := 2023, month := 4, day := 5 }
  sellDate := { year := 2026, month := 5, day := 1 }
  taxSlab := { num := 3, den := 10 }
  expectedHoldingKind := HoldingKind.ShortTerm
  expectedTaxKind := TaxKind.Slab
  expectedSectionKind := TaxSectionKind.Sec50AA
  expectedTaxRate := { num := 3, den := 10 }
  expectedHoldingDays := 1122 } == true

#guard certifyClassificationCase {
  isEquity := false
  buyDate := { year := 2020, month := 1, day := 10 }
  sellDate := { year := 2024, month := 1, day := 15 }
  taxSlab := { num := 3, den := 10 }
  expectedHoldingKind := HoldingKind.LongTerm
  expectedTaxKind := TaxKind.Ltcg
  expectedSectionKind := TaxSectionKind.Sec112Debt20
  expectedTaxRate := { num := 1, den := 5 }
  expectedHoldingDays := 1466 } == true

#guard certifyClassificationCase {
  isEquity := false
  buyDate := { year := 2020, month := 1, day := 10 }
  sellDate := { year := 2024, month := 8, day := 1 }
  taxSlab := { num := 3, den := 10 }
  expectedHoldingKind := HoldingKind.LongTerm
  expectedTaxKind := TaxKind.Ltcg
  expectedSectionKind := TaxSectionKind.Sec112Debt12_5
  expectedTaxRate := { num := 1, den := 8 }
  expectedHoldingDays := 1665 } == true

#guard certifyClassificationCase {
  isEquity := false
  buyDate := { year := 2023, month := 1, day := 10 }
  sellDate := { year := 2023, month := 9, day := 10 }
  taxSlab := { num := 3, den := 10 }
  expectedHoldingKind := HoldingKind.ShortTerm
  expectedTaxKind := TaxKind.Slab
  expectedSectionKind := TaxSectionKind.Slab
  expectedTaxRate := { num := 3, den := 10 }
  expectedHoldingDays := 243 } == true

end PortfolioSpec.Tax.Classification
