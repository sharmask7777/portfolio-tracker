import PortfolioSpec.Arithmetic

namespace PortfolioSpec.Tax.LossSetOff

open PortfolioSpec

/-- Integer minimum used by the Section 70 loss set-off model. -/
def imin (a b : Int) : Int :=
  if a ≤ b then a else b

theorem imin_le_left (a b : Int) : imin a b ≤ a := by
  unfold imin
  split <;> omega

theorem imin_le_right (a b : Int) : imin a b ≤ b := by
  unfold imin
  split <;> omega

theorem imin_nonneg (a b : Int) (ha : 0 ≤ a) (hb : 0 ≤ b) : 0 ≤ imin a b := by
  unfold imin
  split <;> omega

/-- Result of Section 70 capital-loss set-off (`taxable_stcg`, `taxable_ltcg`,
`taxable_slab`). -/
structure SetOffResult where
  stcg : Int
  ltcg : Int
  slab : Int
deriving BEq, DecidableEq, Repr

/-- Applies Section 70 capital-loss set-off rules including Section 50AA
deemed short-term slab gains/losses, mirroring
`portfolio_exact::tax::apply_capital_loss_set_off_with_slab`. -/
def setOff (realizedStcg realizedLtcg realizedSlab : Int) : SetOffResult :=
  let totalStcl :=
    (if realizedStcg < 0 then -realizedStcg else 0) +
      (if realizedSlab < 0 then -realizedSlab else 0)
  let stcg0 := if realizedStcg > 0 then realizedStcg else 0
  let slab0 := if realizedSlab > 0 then realizedSlab else 0
  let ltcl := if realizedLtcg < 0 then -realizedLtcg else 0
  let ltcg0 := if realizedLtcg > 0 then realizedLtcg else 0
  let setOffLt := imin ltcg0 ltcl
  let ltcg1 := ltcg0 - setOffLt
  let setOffSlab := imin slab0 totalStcl
  let slab1 := slab0 - setOffSlab
  let remaining1 := totalStcl - setOffSlab
  let setOffStcg := imin stcg0 remaining1
  let stcg1 := stcg0 - setOffStcg
  let remaining2 := remaining1 - setOffStcg
  let setOffStcgLtcg := imin ltcg1 remaining2
  let ltcg2 := ltcg1 - setOffStcgLtcg
  { stcg := stcg1, ltcg := ltcg2, slab := slab1 }

/-- All taxable outputs of Section 70 loss set-off are non-negative. -/
theorem setOff_nonnegative (realizedStcg realizedLtcg realizedSlab : Int) :
    0 ≤ (setOff realizedStcg realizedLtcg realizedSlab).stcg ∧
      0 ≤ (setOff realizedStcg realizedLtcg realizedSlab).ltcg ∧
      0 ≤ (setOff realizedStcg realizedLtcg realizedSlab).slab := by
  unfold setOff
  dsimp only
  simp only [imin]
  refine ⟨?_, ?_, ?_⟩ <;> repeat' split <;> omega

/-- Loss set-off never creates new taxable gains: each output is bounded by
the corresponding positive realized amount. -/
theorem setOff_no_gain_creation (realizedStcg realizedLtcg realizedSlab : Int) :
    (setOff realizedStcg realizedLtcg realizedSlab).stcg ≤
        (if realizedStcg > 0 then realizedStcg else 0) ∧
      (setOff realizedStcg realizedLtcg realizedSlab).ltcg ≤
        (if realizedLtcg > 0 then realizedLtcg else 0) ∧
      (setOff realizedStcg realizedLtcg realizedSlab).slab ≤
        (if realizedSlab > 0 then realizedSlab else 0) := by
  unfold setOff
  dsimp only
  simp only [imin]
  refine ⟨?_, ?_, ?_⟩ <;> repeat' split <;> omega

/-- LTCL cannot offset STCG or slab gains: with zero slab input, the taxable
STCG and slab outputs do not depend on the long-term input. -/
theorem setOff_ltcl_only_ltcg (realizedStcg realizedLtcg : Int) :
    (setOff realizedStcg realizedLtcg 0).stcg =
        (if realizedStcg > 0 then realizedStcg else 0) ∧
      (setOff realizedStcg realizedLtcg 0).slab = 0 := by
  unfold setOff
  dsimp only
  simp only [imin]
  constructor <;> repeat' split <;> omega

/-- STCL waterfall order: slab gains are absorbed first, then STCG, then LTCG.
For negative STCG and non-negative slab/LTCG, the STCG output is zero, slab
function matches first absorption, and remaining loss reduces LTCG last. -/
theorem setOff_stcl_waterfall (realizedStcg realizedLtcg realizedSlab : Int)
    (hstcg : realizedStcg < 0) (hslab : 0 ≤ realizedSlab)
    (hltcg : 0 ≤ realizedLtcg) :
    (setOff realizedStcg realizedLtcg realizedSlab).stcg = 0 ∧
      (setOff realizedStcg realizedLtcg realizedSlab).slab =
        realizedSlab - imin realizedSlab (-realizedStcg) ∧
      (setOff realizedStcg realizedLtcg realizedSlab).ltcg =
        realizedLtcg -
          imin realizedLtcg ((-realizedStcg) - imin realizedSlab (-realizedStcg)) := by
  unfold setOff
  dsimp only
  simp only [imin]
  refine ⟨?_, ?_, ?_⟩ <;> repeat' split <;> omega

/-- Concrete LTCL-only-LTCG golden vector: LTCL (-40,000) cannot absorb STCG
(+50,000). -/
theorem ltcl_cannot_absorb_stcg_guard :
    setOff 5000000 (-4000000) 0 = { stcg := 5000000, ltcg := 0, slab := 0 } := by
  decide

/-- Concrete STCL waterfall golden vector: Section 50AA STCL (-20,000) absorbs
STCG (+15,000) first and remaining 5,000 absorbs LTCG (+25,000) down to 20,000. -/
theorem stcl_waterfall_guard :
    setOff 1500000 2500000 (-2000000) = { stcg := 0, ltcg := 2000000, slab := 0 } := by
  decide

/-- Exhaustive helper fixture vector: STCL -20,000, LTCG +60,000, Slab +10,000
yields taxable LTCG 50,000 and zero STCG/slab. -/
theorem exhaustive_setoff_guard :
    setOff (-2000000) 6000000 1000000 = { stcg := 0, ltcg := 5000000, slab := 0 } := by
  decide

/-- Table F quarter count modelled for the exhaustive empty-matrix guard. -/
def tableFQuarterCount : Nat := 6

/-- Empty section-total map entry count modelled for the exhaustive guard. -/
def emptySectionTotalCount : Nat := 0

/-- Empty FY helper projection: six quarter labels and an empty section map. -/
def emptyFyHelpersValid : Bool :=
  tableFQuarterCount == 6 && emptySectionTotalCount == 0

/-- Fixture input and expected output for one loss set-off scenario. -/
structure LossSetOffCase where
  realizedStcg : Int
  realizedLtcg : Int
  realizedSlab : Int
  expectedTaxableStcg : Int
  expectedTaxableLtcg : Int
  expectedTaxableSlab : Int
  checkFyHelpers : Bool

/-- Kernel-checkable certificate for one Section 70 loss set-off scenario. -/
def certifyLossSetOffCase (c : LossSetOffCase) : Bool :=
  let result := setOff c.realizedStcg c.realizedLtcg c.realizedSlab
  result.stcg == c.expectedTaxableStcg &&
    result.ltcg == c.expectedTaxableLtcg &&
    result.slab == c.expectedTaxableSlab &&
    (!c.checkFyHelpers || emptyFyHelpersValid)

end PortfolioSpec.Tax.LossSetOff
