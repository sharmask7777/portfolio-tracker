import PortfolioSpec.Arithmetic
import PortfolioSpec.Dates
import PortfolioSpec.Generated.Statutory
import PortfolioSpec.Tax.Classification

namespace PortfolioSpec.Tax.Grandfathering

open PortfolioSpec
open PortfolioSpec.Dates
open PortfolioSpec.Tax.Classification

/-- Numeric deemed-cost result under Section 55(2)(ac) / Section 112. -/
structure DeemedCost where
  deemedCost : Int
  isGrandfathered : Bool
  fmvNav : Int
  totalFmv : Int
deriving BEq, DecidableEq, Repr

/-- Numeric capital-gain and estimated-tax result. -/
structure GainResult where
  grossConsideration : Int
  deemedCostOfAcquisition : Int
  gain : Int
  taxBeforeCess : Int
  cess : Int
  estimatedTax : Int
  taxRate : Rate
  taxClass : TaxClass
  isGrandfathered : Bool

/-- Statutory 4% health and education cess rate, reduced to 1/25. -/
def cessRate : Rate :=
  ⟨PortfolioSpec.Generated.Statutory.cessNumerator,
    PortfolioSpec.Generated.Statutory.cessDenominator⟩

/-- Tax on positive gains before cess; non-positive gains are untaxed. -/
def taxOnGain (gain : Int) (rate : Rate) (hden : 0 < rate.den) : Int :=
  if gain > 0 then applyRate gain rate hden else 0

/-- Statutory 4% cess on tax before cess. -/
def cessOnTax (taxBeforeCess : Int) : Int :=
  applyRate taxBeforeCess cessRate (by decide)

/-- Estimated tax = tax before cess + 4% cess. -/
def estimatedTaxOn (taxBeforeCess : Int) : Int :=
  taxBeforeCess + cessOnTax taxBeforeCess

/-- Compute deemed cost under Section 55(2)(ac) or pre-50AA debt indexation,
mirroring `portfolio_exact::tax::compute_deemed_cost`. -/
def computeDeemedCost
    (buyDate sellDate : CivilDate) (units actualNav sellNav : Int)
    (grandfatherNav : Option Int) (isEquityAsset isAnchor : Bool) : DeemedCost :=
  let cost := navTimesUnits units actualNav
  let isLongTerm := isLongTermHolding isEquityAsset buyDate sellDate
  if isEquityAsset && CivilDate.leq buyDate grandfatherDate && isLongTerm && !isAnchor then
    match grandfatherNav with
    | some fmv =>
      let deemedUnit := max actualNav (min fmv sellNav)
      { deemedCost := navTimesUnits units deemedUnit
        isGrandfathered := true
        fmvNav := fmv
        totalFmv := navTimesUnits units fmv }
    | none =>
      { deemedCost := cost, isGrandfathered := true, fmvNav := 0, totalFmv := 0 }
  else if !isEquityAsset && CivilDate.lt buyDate debtNewRegimeDate && !isAnchor then
    if isLongTerm && CivilDate.lt sellDate budget2024Date then
      let buyFy := financialYearStartYear buyDate
      let sellFy := financialYearStartYear sellDate
      match costInflationIndex buyFy, costInflationIndex sellFy with
      | some ciiBuy, some ciiSell =>
        if hBuy : 0 < ciiBuy then
          if ciiSell ≥ ciiBuy then
            let indexed := roundDivEven (cost * ciiSell) ciiBuy hBuy
            { deemedCost := max indexed cost
              isGrandfathered := true
              fmvNav := 0
              totalFmv := 0 }
          else
            { deemedCost := cost, isGrandfathered := true, fmvNav := 0, totalFmv := 0 }
        else
          { deemedCost := cost, isGrandfathered := true, fmvNav := 0, totalFmv := 0 }
      | _, _ =>
        { deemedCost := cost, isGrandfathered := true, fmvNav := 0, totalFmv := 0 }
    else
      { deemedCost := cost, isGrandfathered := true, fmvNav := 0, totalFmv := 0 }
  else
    { deemedCost := cost, isGrandfathered := false, fmvNav := 0, totalFmv := 0 }

/-- Compute statutory capital gain, tax before cess, 4% cess, and estimated
total tax, mirroring `portfolio_exact::tax::calculate_gain_with_expenses`. -/
def calculateGain
    (isEquity : Bool) (buyDate sellDate : CivilDate)
    (units actualNav sellNav : Int) (taxSlab : Rate)
    (grandfatherNav : Option Int) (transferExpenses : Int) (isAnchor : Bool) : GainResult :=
  let taxClass := classify isEquity buyDate sellDate taxSlab
  let gross := navTimesUnits units sellNav
  let deemed := computeDeemedCost buyDate sellDate units actualNav sellNav
    grandfatherNav isEquity isAnchor
  let gain := gross - deemed.deemedCost - transferExpenses
  let taxBefore :=
    if hden : 0 < taxClass.rate.den then taxOnGain gain taxClass.rate hden else 0
  let cess := cessOnTax taxBefore
  { grossConsideration := gross
    deemedCostOfAcquisition := deemed.deemedCost
    gain := gain
    taxBeforeCess := taxBefore
    cess := cess
    estimatedTax := taxBefore + cess
    taxRate := taxClass.rate
    taxClass := taxClass
    isGrandfathered := deemed.isGrandfathered }

/-- Golden fixture input + expected gain result for one scenario. -/
structure GrandfatheringCase where
  buyDate : CivilDate
  sellDate : CivilDate
  units : Int
  buyNav : Int
  sellNav : Int
  fmvNav : Int
  transferExpenses : Int
  isBonus : Bool
  expectedIsGrandfathered : Bool
  expectedDeemedCost : Int
  expectedGain : Int
  expectedTaxKind : TaxKind
  expectedSectionKind : TaxSectionKind
  expectedTaxRate : Rate

/-- Kernel-checkable certificate for a grandfathering scenario. -/
def certifyGrandfatheringCase (c : GrandfatheringCase) : Bool :=
  let actualNav := if c.isBonus then 0 else c.buyNav
  let result := calculateGain true c.buyDate c.sellDate c.units actualNav c.sellNav
    defaultTaxSlab (some c.fmvNav) c.transferExpenses false
  result.isGrandfathered == c.expectedIsGrandfathered &&
    result.gain == c.expectedGain &&
    result.deemedCostOfAcquisition == c.expectedDeemedCost &&
    result.taxClass.taxKind == c.expectedTaxKind &&
    result.taxClass.sectionKind == c.expectedSectionKind &&
    rateEquals result.taxRate c.expectedTaxRate

/-- Golden branch input and expected deemed-cost projection for one scenario. -/
structure DeemedCostCase where
  buyDate : CivilDate
  sellDate : CivilDate
  units : Int
  actualNav : Int
  sellNav : Int
  grandfatherNav : Option Int
  isEquityAsset : Bool
  isAnchor : Bool
  expectedIsGrandfathered : Bool
  expectedDeemedCost : Int
  expectedFmvNav : Int
  expectedTotalFmv : Int
deriving BEq, Repr

/-- Kernel-checkable certificate for one deemed-cost branch scenario. -/
def certifyDeemedCostCase (c : DeemedCostCase) : Bool :=
  let result := computeDeemedCost c.buyDate c.sellDate c.units c.actualNav c.sellNav
    c.grandfatherNav c.isEquityAsset c.isAnchor
  result.isGrandfathered == c.expectedIsGrandfathered &&
    result.deemedCost == c.expectedDeemedCost &&
    result.fmvNav == c.expectedFmvNav &&
    result.totalFmv == c.expectedTotalFmv

-- Rounding monotonicity and deemed-cost bounds.
theorem roundDivEven_le_succ (num den : Int) (h : 0 < den) :
    num / den ≤ roundDivEven num den h ∧ roundDivEven num den h ≤ num / den + 1 := by
  unfold roundDivEven
  dsimp only
  split <;> omega

theorem roundDivEven_mono (n1 n2 den : Int) (h : 0 < den) (hle : n1 ≤ n2) :
    roundDivEven n1 den h ≤ roundDivEven n2 den h := by
  have hq := Int.ediv_le_ediv h hle
  have hb1 := roundDivEven_le_succ n1 den h
  have hb2 := roundDivEven_le_succ n2 den h
  by_cases hlt : n1 / den < n2 / den
  · omega
  · have hqeq : n1 / den = n2 / den := by omega
    have hr1 : 0 ≤ n1 % den := Int.emod_nonneg n1 (by omega)
    have hr1lt : n1 % den < den := Int.emod_lt_of_pos n1 h
    have hr2 : 0 ≤ n2 % den := Int.emod_nonneg n2 (by omega)
    have hr2lt : n2 % den < den := Int.emod_lt_of_pos n2 h
    have hd1 := Int.mul_ediv_add_emod n1 den
    have hd2 := Int.mul_ediv_add_emod n2 den
    rw [← hqeq] at hd2
    have hrle : n1 % den ≤ n2 % den := by omega
    unfold roundDivEven
    dsimp only
    rw [hqeq]
    repeat' split
    all_goals omega

theorem navTimesUnits_mono_nav
    (units nav1 nav2 : Int) (hunits : 0 ≤ units) (hle : nav1 ≤ nav2) :
    navTimesUnits units nav1 ≤ navTimesUnits units nav2 := by
  unfold navTimesUnits
  exact roundDivEven_mono (units * nav1) (units * nav2) 1_000_000
    (by decide) (Int.mul_le_mul_of_nonneg_left hle hunits)

/-- Section 55(2)(ac) lower bound: deemed cost is never below actual cost. -/
theorem computeDeemedCost_ge_actual
    (buyDate sellDate : CivilDate) (units actualNav sellNav : Int)
    (grandfatherNav : Option Int) (isEquityAsset isAnchor : Bool)
    (hunits : 0 ≤ units) :
    navTimesUnits units actualNav ≤
      (computeDeemedCost buyDate sellDate units actualNav sellNav
        grandfatherNav isEquityAsset isAnchor).deemedCost := by
  unfold computeDeemedCost
  dsimp only
  split
  · cases grandfatherNav with
    | none => exact Int.le_refl _
    | some fmv =>
      exact navTimesUnits_mono_nav units actualNav
        (max actualNav (min fmv sellNav)) hunits (Int.le_max_left _ _)
  · split
    · split
      · split
        · split
          · split
            · exact Int.le_max_right _ _
            · exact Int.le_refl _
          · exact Int.le_refl _
        · exact Int.le_refl _
      · exact Int.le_refl _
    · exact Int.le_refl _

/-- Capital gain never exceeds gross consideration minus actual cost. -/
theorem calculateGain_gain_le_gross_sub_actual
    (isEquity : Bool) (buyDate sellDate : CivilDate) (units actualNav sellNav : Int)
    (taxSlab : Rate) (grandfatherNav : Option Int) (transferExpenses : Int)
    (isAnchor : Bool) (hunits : 0 ≤ units) (hexpenses : 0 ≤ transferExpenses) :
    (calculateGain isEquity buyDate sellDate units actualNav sellNav taxSlab
      grandfatherNav transferExpenses isAnchor).gain ≤
      (calculateGain isEquity buyDate sellDate units actualNav sellNav taxSlab
        grandfatherNav transferExpenses isAnchor).grossConsideration -
        navTimesUnits units actualNav := by
  unfold calculateGain
  dsimp only
  have hdeemed := computeDeemedCost_ge_actual buyDate sellDate units actualNav sellNav
    grandfatherNav isEquity isAnchor hunits
  omega

theorem computeDeemedCost_gf_equity
    (buyDate sellDate : CivilDate) (units actualNav sellNav fmv : Int)
    (hbuy : CivilDate.leq buyDate grandfatherDate = true)
    (hlt : isLongTermHolding true buyDate sellDate = true) :
    computeDeemedCost buyDate sellDate units actualNav sellNav (some fmv) true false =
      { deemedCost := navTimesUnits units (max actualNav (min fmv sellNav))
        isGrandfathered := true
        fmvNav := fmv
        totalFmv := navTimesUnits units fmv } := by
  unfold computeDeemedCost
  simp [hbuy, hlt]

/-- Loss-limitation branch (`actual ≤ sell ≤ fmv`, zero expenses) yields zero gain. -/
theorem lossLimitation_gain_zero
    (buyDate sellDate : CivilDate) (units actualNav sellNav fmv : Int)
    (hbuy : CivilDate.leq buyDate grandfatherDate = true)
    (hlt : isLongTermHolding true buyDate sellDate = true)
    (hcost : actualNav ≤ sellNav) (hfvm : sellNav ≤ fmv) :
    (calculateGain true buyDate sellDate units actualNav sellNav defaultTaxSlab
      (some fmv) 0 false).gain = 0 := by
  unfold calculateGain
  dsimp only
  rw [computeDeemedCost_gf_equity buyDate sellDate units actualNav sellNav fmv hbuy hlt]
  dsimp only
  rw [Int.min_eq_right hfvm, Int.max_eq_right hcost]
  omega

/-- Positive gains apply the exact rational rate with banker's rounding. -/
theorem taxOnGain_positive_formula
    (gain : Int) (rate : Rate) (hden : 0 < rate.den) (hpos : 0 < gain) :
    taxOnGain gain rate hden = applyRate gain rate hden := by
  unfold taxOnGain
  simp [hpos]

/-- Non-positive gains carry zero tax before cess. -/
theorem taxOnGain_nonpositive_zero
    (gain : Int) (rate : Rate) (hden : 0 < rate.den) (hnonpos : gain ≤ 0) :
    taxOnGain gain rate hden = 0 := by
  unfold taxOnGain
  split <;> omega

/-- 4% cess is the 1/25 rational rate applied with banker's rounding. -/
theorem cessOnTax_formula (taxBeforeCess : Int) :
    cessOnTax taxBeforeCess = applyRate taxBeforeCess cessRate (by decide) := rfl

/-- Estimated tax is tax before cess plus the 4% cess. -/
theorem estimatedTaxOn_formula (taxBeforeCess : Int) :
    estimatedTaxOn taxBeforeCess = taxBeforeCess + cessOnTax taxBeforeCess := rfl

theorem cessOnTax_zero : cessOnTax 0 = 0 := by
  unfold cessOnTax applyRate roundDivEven
  decide

theorem estimatedTaxOn_zero : estimatedTaxOn 0 = 0 := by
  unfold estimatedTaxOn
  rw [cessOnTax_zero]
  decide

/-- Non-positive gains yield zero tax before cess, zero cess, and zero estimated tax. -/
theorem calculateGain_zero_tax_on_nonpositive
    (isEquity : Bool) (buyDate sellDate : CivilDate) (units actualNav sellNav : Int)
    (taxSlab : Rate) (grandfatherNav : Option Int) (transferExpenses : Int)
    (isAnchor : Bool)
    (hnonpos : (calculateGain isEquity buyDate sellDate units actualNav sellNav
      taxSlab grandfatherNav transferExpenses isAnchor).gain ≤ 0) :
    (calculateGain isEquity buyDate sellDate units actualNav sellNav taxSlab
        grandfatherNav transferExpenses isAnchor).taxBeforeCess = 0 ∧
      (calculateGain isEquity buyDate sellDate units actualNav sellNav taxSlab
        grandfatherNav transferExpenses isAnchor).cess = 0 ∧
      (calculateGain isEquity buyDate sellDate units actualNav sellNav taxSlab
        grandfatherNav transferExpenses isAnchor).estimatedTax = 0 := by
  unfold calculateGain at hnonpos ⊢
  dsimp only at hnonpos ⊢
  split
  · rename_i hden
    have hzero := taxOnGain_nonpositive_zero _ _ hden hnonpos
    rw [hzero, cessOnTax_zero]
    exact ⟨rfl, rfl, by decide⟩
  · rw [cessOnTax_zero]
    exact ⟨rfl, rfl, by decide⟩

theorem calculateGain_positive_tax_formulas
    (isEquity : Bool) (buyDate sellDate : CivilDate) (units actualNav sellNav : Int)
    (taxSlab : Rate) (grandfatherNav : Option Int) (transferExpenses : Int)
    (isAnchor : Bool)
    (hden : 0 < (classify isEquity buyDate sellDate taxSlab).rate.den)
    (hpos : 0 < (calculateGain isEquity buyDate sellDate units actualNav sellNav
      taxSlab grandfatherNav transferExpenses isAnchor).gain) :
    (calculateGain isEquity buyDate sellDate units actualNav sellNav taxSlab
        grandfatherNav transferExpenses isAnchor).taxBeforeCess =
        roundDivEven
          ((calculateGain isEquity buyDate sellDate units actualNav sellNav taxSlab
              grandfatherNav transferExpenses isAnchor).gain *
            (classify isEquity buyDate sellDate taxSlab).rate.num)
          (classify isEquity buyDate sellDate taxSlab).rate.den hden ∧
      (calculateGain isEquity buyDate sellDate units actualNav sellNav taxSlab
          grandfatherNav transferExpenses isAnchor).cess =
        roundDivEven
          ((calculateGain isEquity buyDate sellDate units actualNav sellNav taxSlab
              grandfatherNav transferExpenses isAnchor).taxBeforeCess * 1)
          25 (by decide) ∧
      (calculateGain isEquity buyDate sellDate units actualNav sellNav taxSlab
          grandfatherNav transferExpenses isAnchor).estimatedTax =
        (calculateGain isEquity buyDate sellDate units actualNav sellNav taxSlab
            grandfatherNav transferExpenses isAnchor).taxBeforeCess +
          (calculateGain isEquity buyDate sellDate units actualNav sellNav taxSlab
            grandfatherNav transferExpenses isAnchor).cess := by
  unfold calculateGain at hpos ⊢
  dsimp only at hpos ⊢
  rw [dite_eq_left hden]
  unfold taxOnGain
  rw [ite_eq_left hpos]
  refine ⟨rfl, ?_, rfl⟩
  unfold cessOnTax applyRate
  rfl

-- #guard certificates for all 10 golden grandfathering vectors.
#guard certifyGrandfatheringCase {
  buyDate := { year := 2017, month := 1, day := 10 }
  sellDate := { year := 2024, month := 8, day := 1 }
  units := 1000000
  buyNav := 1000000
  sellNav := 3000000
  fmvNav := 2000000
  transferExpenses := 0
  isBonus := false
  expectedIsGrandfathered := true
  expectedDeemedCost := 2000000
  expectedGain := 1000000
  expectedTaxKind := TaxKind.Ltcg
  expectedSectionKind := TaxSectionKind.Sec112A12_5
  expectedTaxRate := { num := 1, den := 8 } } == true

#guard certifyGrandfatheringCase {
  buyDate := { year := 2016, month := 5, day := 12 }
  sellDate := { year := 2024, month := 8, day := 1 }
  units := 1000000
  buyNav := 1000000
  sellNav := 1800000
  fmvNav := 2500000
  transferExpenses := 0
  isBonus := false
  expectedIsGrandfathered := true
  expectedDeemedCost := 1800000
  expectedGain := 0
  expectedTaxKind := TaxKind.Ltcg
  expectedSectionKind := TaxSectionKind.Sec112A12_5
  expectedTaxRate := { num := 1, den := 8 } } == true

#guard certifyGrandfatheringCase {
  buyDate := { year := 2017, month := 6, day := 1 }
  sellDate := { year := 2024, month := 8, day := 1 }
  units := 1000000
  buyNav := 1500000
  sellNav := 1200000
  fmvNav := 1800000
  transferExpenses := 0
  isBonus := false
  expectedIsGrandfathered := true
  expectedDeemedCost := 1500000
  expectedGain := -300000
  expectedTaxKind := TaxKind.Ltcg
  expectedSectionKind := TaxSectionKind.Sec112A12_5
  expectedTaxRate := { num := 1, den := 8 } } == true

#guard certifyGrandfatheringCase {
  buyDate := { year := 2017, month := 3, day := 1 }
  sellDate := { year := 2024, month := 8, day := 1 }
  units := 500000
  buyNav := 2000000
  sellNav := 1000000
  fmvNav := 1500000
  transferExpenses := 0
  isBonus := false
  expectedIsGrandfathered := true
  expectedDeemedCost := 1000000
  expectedGain := -500000
  expectedTaxKind := TaxKind.Ltcg
  expectedSectionKind := TaxSectionKind.Sec112A12_5
  expectedTaxRate := { num := 1, den := 8 } } == true

#guard certifyGrandfatheringCase {
  buyDate := { year := 2017, month := 4, day := 1 }
  sellDate := { year := 2024, month := 8, day := 1 }
  units := 1000000
  buyNav := 1500000
  sellNav := 2200000
  fmvNav := 1200000
  transferExpenses := 0
  isBonus := false
  expectedIsGrandfathered := true
  expectedDeemedCost := 1500000
  expectedGain := 700000
  expectedTaxKind := TaxKind.Ltcg
  expectedSectionKind := TaxSectionKind.Sec112A12_5
  expectedTaxRate := { num := 1, den := 8 } } == true

#guard certifyGrandfatheringCase {
  buyDate := { year := 2017, month := 1, day := 1 }
  sellDate := { year := 2024, month := 8, day := 1 }
  units := 1000000
  buyNav := 1000000
  sellNav := 1000000
  fmvNav := 1000000
  transferExpenses := 0
  isBonus := false
  expectedIsGrandfathered := true
  expectedDeemedCost := 1000000
  expectedGain := 0
  expectedTaxKind := TaxKind.Ltcg
  expectedSectionKind := TaxSectionKind.Sec112A12_5
  expectedTaxRate := { num := 1, den := 8 } } == true

#guard certifyGrandfatheringCase {
  buyDate := { year := 2018, month := 1, day := 15 }
  sellDate := { year := 2018, month := 6, day := 15 }
  units := 1000000
  buyNav := 1000000
  sellNav := 1200000
  fmvNav := 1100000
  transferExpenses := 0
  isBonus := false
  expectedIsGrandfathered := false
  expectedDeemedCost := 1000000
  expectedGain := 200000
  expectedTaxKind := TaxKind.Stcg
  expectedSectionKind := TaxSectionKind.Sec111A15
  expectedTaxRate := { num := 3, den := 20 } } == true

#guard certifyGrandfatheringCase {
  buyDate := { year := 2018, month := 2, day := 1 }
  sellDate := { year := 2024, month := 8, day := 1 }
  units := 500000
  buyNav := 1000000
  sellNav := 2000000
  fmvNav := 1200000
  transferExpenses := 0
  isBonus := false
  expectedIsGrandfathered := false
  expectedDeemedCost := 500000
  expectedGain := 500000
  expectedTaxKind := TaxKind.Ltcg
  expectedSectionKind := TaxSectionKind.Sec112A12_5
  expectedTaxRate := { num := 1, den := 8 } } == true

#guard certifyGrandfatheringCase {
  buyDate := { year := 2017, month := 5, day := 1 }
  sellDate := { year := 2024, month := 8, day := 1 }
  units := 1000000
  buyNav := 0
  sellNav := 1500000
  fmvNav := 1000000
  transferExpenses := 0
  isBonus := true
  expectedIsGrandfathered := true
  expectedDeemedCost := 1000000
  expectedGain := 500000
  expectedTaxKind := TaxKind.Ltcg
  expectedSectionKind := TaxSectionKind.Sec112A12_5
  expectedTaxRate := { num := 1, den := 8 } } == true

#guard certifyGrandfatheringCase {
  buyDate := { year := 2017, month := 1, day := 10 }
  sellDate := { year := 2024, month := 8, day := 1 }
  units := 1000000
  buyNav := 1000000
  sellNav := 3000000
  fmvNav := 2000000
  transferExpenses := 50000
  isBonus := false
  expectedIsGrandfathered := true
  expectedDeemedCost := 2000000
  expectedGain := 950000
  expectedTaxKind := TaxKind.Ltcg
  expectedSectionKind := TaxSectionKind.Sec112A12_5
  expectedTaxRate := { num := 1, den := 8 } } == true

end PortfolioSpec.Tax.Grandfathering
