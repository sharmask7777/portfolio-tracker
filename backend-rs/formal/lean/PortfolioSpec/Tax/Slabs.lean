import PortfolioSpec.Arithmetic
import PortfolioSpec.Generated.Statutory

namespace PortfolioSpec.Tax.Slabs

open PortfolioSpec
open PortfolioSpec.Generated.Statutory

private def imin (a b : Int) : Int :=
  if a ≤ b then a else b

private theorem roundDivEven_nonneg (num den : Int) (hnum : 0 ≤ num) (hden : 0 < den) :
    0 ≤ roundDivEven num den hden := by
  unfold roundDivEven
  dsimp only
  have hq : 0 ≤ num / den := Int.ediv_nonneg hnum (Int.le_of_lt hden)
  repeat' split <;> omega

/-- FY 2024-25 Indian new-regime (Section 115BAC(1A)) progressive slab tax in
paise before rebate, surcharge, and cess, mirroring
`portfolio_exact::tax::slabs::compute_new_regime_slab_tax_paise`. -/
def slabTax (taxableIncome : Int) : Int :=
  if taxableIncome ≤ 30000000 then
    0
  else
    let b1 := imin (taxableIncome - 30000000) 40000000
    let b2 := if taxableIncome > 70000000 then imin (taxableIncome - 70000000) 30000000 else 0
    let b3 := if taxableIncome > 100000000 then imin (taxableIncome - 100000000) 20000000 else 0
    let b4 := if taxableIncome > 120000000 then imin (taxableIncome - 120000000) 30000000 else 0
    let b5 := if taxableIncome > 150000000 then taxableIncome - 150000000 else 0
    roundDivEven (b1 * 5 + b2 * 10 + b3 * 15 + b4 * 20 + b5 * 30) 100 (by decide)

/-- New-regime slab tax is zero for any income up to ₹3,00,000 (including
zero and negative income). -/
theorem slabTax_zero_below_3l (taxableIncome : Int) (h : taxableIncome ≤ 30000000) :
    slabTax taxableIncome = 0 := by
  unfold slabTax
  simp [h]

/-- New-regime slab tax is non-negative for every integer income. -/
theorem slabTax_nonneg (taxableIncome : Int) : 0 ≤ slabTax taxableIncome := by
  unfold slabTax
  split
  · omega
  · apply roundDivEven_nonneg
    · simp only [imin]
      repeat' split <;> omega

/-- Section 87A rebate and marginal relief for the FY 2024-25 new regime in
paise, mirroring `portfolio_exact::tax::slabs::apply_section_87a_rebate_paise`. -/
def rebate87a (taxableIncome baseTax : Int) : Int :=
  if baseTax ≤ 0 then
    0
  else if taxableIncome ≤ 70000000 then
    0
  else
    imin baseTax (taxableIncome - 70000000)

/-- Tax after Section 87A rebate is zero when taxable income does not exceed
₹7,00,000. -/
theorem rebate87a_zero_le_7l (taxableIncome baseTax : Int) (h : taxableIncome ≤ 70000000) :
    rebate87a taxableIncome baseTax = 0 := by
  unfold rebate87a
  repeat' split <;> omega

/-- Tax after Section 87A rebate is always non-negative. -/
theorem rebate87a_nonneg (taxableIncome baseTax : Int) :
    0 ≤ rebate87a taxableIncome baseTax := by
  unfold rebate87a
  simp only [imin]
  repeat' split <;> omega

/-- Above ₹7,00,000, Section 87A marginal relief caps tax at the excess income
over ₹7,00,000. -/
theorem rebate87a_marginal_relief_bound (taxableIncome baseTax : Int)
    (h : 70000000 < taxableIncome) :
    rebate87a taxableIncome baseTax ≤ taxableIncome - 70000000 := by
  unfold rebate87a
  simp only [imin]
  repeat' split <;> omega

/-- Statutory surcharge rate in basis points (`10_000` bps = 100%), capped at
`1500` bps (15%) for equity capital gains, mirroring
`portfolio_exact::tax::slabs::compute_surcharge_rate_bps`. -/
def surchargeRateBps (totalIncome : Int) (isEquityCg : Bool) : Int :=
  let rawBps :=
    if totalIncome ≤ 500000000 then 0
    else if totalIncome ≤ 1000000000 then 1000
    else if totalIncome ≤ 2000000000 then 1500
    else if totalIncome ≤ 5000000000 then 2500
    else 3700
  if isEquityCg then imin rawBps 1500 else rawBps

/-- Equity capital gains surcharge is universally capped at 15% (`1500` bps). -/
theorem surchargeRate_equity_cg_cap (totalIncome : Int) :
    surchargeRateBps totalIncome true ≤ 1500 := by
  unfold surchargeRateBps
  dsimp only
  simp only [imin, ↓reduceIte]
  repeat' split <;> omega

/-- Statutory surcharge rate is always non-negative. -/
theorem surchargeRate_nonneg (totalIncome : Int) (isEquityCg : Bool) :
    0 ≤ surchargeRateBps totalIncome isEquityCg := by
  unfold surchargeRateBps
  dsimp only
  simp only [imin]
  repeat' split <;> omega

/-- Applies statutory surcharge and Health & Education Cess (`cessNumerator /
cessDenominator` = 4% from `Generated.Statutory`) in paise, mirroring
`portfolio_exact::tax::slabs::apply_surcharge_and_cess_paise`. -/
def applySurchargeAndCess (baseTax totalIncome : Int) (isEquityCg : Bool) : Int :=
  if baseTax ≤ 0 then
    0
  else
    let bps := surchargeRateBps totalIncome isEquityCg
    let surcharge := roundDivEven (baseTax * bps) 10000 (by decide)
    let taxWithSurcharge := baseTax + surcharge
    let cess := roundDivEven (taxWithSurcharge * cessNumerator) cessDenominator (by decide)
    taxWithSurcharge + cess

/-- Non-positive base tax produces zero total tax after surcharge and cess. -/
theorem surchargeAndCess_zero_nonpos (baseTax totalIncome : Int) (isEquityCg : Bool)
    (h : baseTax ≤ 0) :
    applySurchargeAndCess baseTax totalIncome isEquityCg = 0 := by
  unfold applySurchargeAndCess
  simp [h]

/-- Total tax after surcharge and cess is always non-negative. -/
theorem surchargeAndCess_nonneg (baseTax totalIncome : Int) (isEquityCg : Bool) :
    0 ≤ applySurchargeAndCess baseTax totalIncome isEquityCg := by
  unfold applySurchargeAndCess
  dsimp only
  split
  · omega
  · rename_i hpos
    have hbase : 0 ≤ baseTax := by omega
    have hbps : 0 ≤ surchargeRateBps totalIncome isEquityCg :=
      surchargeRate_nonneg totalIncome isEquityCg
    have hsurcharge :
        0 ≤ roundDivEven (baseTax * surchargeRateBps totalIncome isEquityCg) 10000 (by decide) :=
      roundDivEven_nonneg _ 10000 (Int.mul_nonneg hbase hbps) (by decide)
    have hwith :
        0 ≤ baseTax + roundDivEven (baseTax * surchargeRateBps totalIncome isEquityCg) 10000 (by decide) :=
      by omega
    have hcess_num :
        0 ≤ (baseTax + roundDivEven (baseTax * surchargeRateBps totalIncome isEquityCg) 10000 (by decide)) *
              cessNumerator :=
      Int.mul_nonneg hwith (by decide)
    have hcess :
        0 ≤ roundDivEven
              ((baseTax + roundDivEven (baseTax * surchargeRateBps totalIncome isEquityCg) 10000 (by decide)) *
                cessNumerator)
              cessDenominator (by decide) :=
      roundDivEven_nonneg _ cessDenominator hcess_num (by decide)
    omega

-- Sanity guards matching unit-test golden points.
#guard slabTax 30000000 == 0
#guard slabTax 70000000 == 2000000
#guard slabTax 150000000 == 14000000
#guard slabTax 200000000 == 29000000
#guard rebate87a 71000000 2100000 == 1000000
#guard applySurchargeAndCess 10000000 6000000000 false == 14248000
#guard applySurchargeAndCess 10000000 6000000000 true == 11960000

end PortfolioSpec.Tax.Slabs
