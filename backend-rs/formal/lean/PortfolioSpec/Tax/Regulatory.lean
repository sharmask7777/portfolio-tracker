import PortfolioSpec.Arithmetic

namespace PortfolioSpec.Tax.Regulatory

open PortfolioSpec

private def imin (a b : Int) : Int :=
  if a ≤ b then a else b

private theorem roundDivEven_nonneg (num den : Int) (hnum : 0 ≤ num) (hden : 0 < den) :
    0 ≤ roundDivEven num den hden := by
  unfold roundDivEven
  dsimp only
  have hq : 0 ≤ num / den := Int.ediv_nonneg hnum (Int.le_of_lt hden)
  repeat' split <;> omega

/-- Taxable capital gain in paise for Sovereign Gold Bond (SGB) redemptions,
mirroring `portfolio_exact::tax::regulatory::sgb_redemption_taxable_gain_paise`. -/
def sgbTaxableGain (gain : Int) (isRbiMaturityRedemption : Bool) : Int :=
  if isRbiMaturityRedemption then 0
  else if gain ≤ 0 then 0
  else gain

/-- RBI maturity redemption of Sovereign Gold Bonds is fully tax-exempt under
Section 47(viic). -/
theorem sgb_maturity_is_exempt (gain : Int) : sgbTaxableGain gain true = 0 := by
  unfold sgbTaxableGain
  simp

/-- Taxable SGB gain is always non-negative. -/
theorem sgb_taxable_nonneg (gain : Int) (isRbiMaturity : Bool) :
    0 ≤ sgbTaxableGain gain isRbiMaturity := by
  unfold sgbTaxableGain
  repeat' split <;> omega

/-- RBI/FEMA LRS TCS in paise for remittances above `threshold` at `rateBps`
basis points, mirroring `portfolio_exact::tax::regulatory::lrs_tcs_paise` on
the valid domain (`threshold ≥ 0`, `rateBps ≥ 0`). -/
def lrsTcs (remittance threshold rateBps : Int) : Int :=
  if threshold < 0 || rateBps < 0 || remittance ≤ threshold then
    0
  else
    roundDivEven ((remittance - threshold) * rateBps) 10000 (by decide)

/-- Remittances at or below the threshold incur zero LRS TCS. -/
theorem lrs_tcs_below_threshold_zero (remittance threshold rateBps : Int)
    (h : remittance ≤ threshold) :
    lrsTcs remittance threshold rateBps = 0 := by
  unfold lrsTcs
  simp [h]

/-- LRS TCS is always non-negative for non-negative rate basis points. -/
theorem lrs_tcs_nonneg (remittance threshold rateBps : Int) (hr : 0 ≤ rateBps) :
    0 ≤ lrsTcs remittance threshold rateBps := by
  unfold lrsTcs
  split
  · omega
  · rename_i hnot
    simp only [Bool.or_eq_true, decide_eq_true_eq, not_or] at hnot
    have hexcess : 0 ≤ remittance - threshold := by omega
    exact roundDivEven_nonneg _ 10000 (Int.mul_nonneg hexcess hr) (by decide)

/-- Maximum allowable DTAA foreign tax credit in paise, mirroring
`portfolio_exact::tax::regulatory::dtaa_credit_cap_paise`. -/
def dtaaCreditCap (foreignTaxPaid indianTaxOnForeignIncome : Int) : Int :=
  if foreignTaxPaid ≤ 0 || indianTaxOnForeignIncome ≤ 0 then
    0
  else
    imin foreignTaxPaid indianTaxOnForeignIncome

/-- DTAA credit cap is always non-negative. -/
theorem dtaa_credit_nonneg (foreignTax indianTax : Int) :
    0 ≤ dtaaCreditCap foreignTax indianTax := by
  unfold dtaaCreditCap
  simp only [imin, Bool.or_eq_true, decide_eq_true_eq]
  split
  · omega
  · rename_i hnot
    simp only [not_or] at hnot
    split <;> omega

/-- DTAA credit never exceeds foreign tax paid (when foreign tax is non-negative). -/
theorem dtaa_credit_le_foreign (foreignTax indianTax : Int) (hf : 0 ≤ foreignTax) :
    dtaaCreditCap foreignTax indianTax ≤ foreignTax := by
  unfold dtaaCreditCap
  simp only [imin, Bool.or_eq_true, decide_eq_true_eq]
  split
  · omega
  · rename_i hnot
    simp only [not_or] at hnot
    split <;> omega

/-- DTAA credit never exceeds Indian tax on the foreign income (when non-negative). -/
theorem dtaa_credit_le_indian (foreignTax indianTax : Int) (hi : 0 ≤ indianTax) :
    dtaaCreditCap foreignTax indianTax ≤ indianTax := by
  unfold dtaaCreditCap
  simp only [imin, Bool.or_eq_true, decide_eq_true_eq]
  split
  · omega
  · rename_i hnot
    simp only [not_or] at hnot
    split <;> omega

/-- Equity-category eligibility check in basis points (`10_000` bps = 100%),
mirroring `portfolio_exact::tax::regulatory::equity_category_eligible`. -/
def equityCategoryEligible (equityShareBps thresholdBps : Int) : Bool :=
  equityShareBps ≥ thresholdBps && thresholdBps ≥ 0 && equityShareBps ≤ 10000

/-- Increasing equity share (up to 100% / `10_000` bps) preserves
equity-category eligibility. -/
theorem equityCategory_monotone (shareLow shareHigh thresholdBps : Int)
    (hle : shareLow ≤ shareHigh)
    (hcap : shareHigh ≤ 10000)
    (helig : equityCategoryEligible shareLow thresholdBps = true) :
    equityCategoryEligible shareHigh thresholdBps = true := by
  simp only [equityCategoryEligible, Bool.and_eq_true, decide_eq_true_eq] at helig ⊢
  omega

-- Sanity guards matching unit-test golden points.
#guard sgbTaxableGain 25000000 true == 0
#guard sgbTaxableGain 25000000 false == 25000000
#guard lrsTcs 100000000 70000000 2000 == 6000000
#guard dtaaCreditCap 10000000 6000000 == 6000000
#guard equityCategoryEligible 6500 6500 == true
#guard equityCategoryEligible 6499 6500 == false

end PortfolioSpec.Tax.Regulatory
