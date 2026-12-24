import PortfolioSpec.Arithmetic
import PortfolioSpec.Dates
import PortfolioSpec.Generated.Statutory

namespace PortfolioSpec.Tax.Regimes

open PortfolioSpec
open PortfolioSpec.Dates
open PortfolioSpec.Generated.Statutory

/-- Effective-date-versioned Indian capital-gains statutory regime pack. -/
structure RegimePack where
  id : String
  effectiveFrom : CivilDate
  effectiveTo : Option CivilDate
  equityStcgRate : Rate
  equityLtcgRate : Rate
  debtLtcgRate : Rate
  debtIndexation : Bool
  section112aExemptionPaise : Int
  holdingMonthsEquity : Int
  holdingMonthsDebt : Int

/-- Lift a generated tuple-encoded regime pack into typed `CivilDate`/`Rate` fields. -/
def fromGenerated (raw : GeneratedRegimePack) : RegimePack :=
  let (fy, fm, fd) := raw.effectiveFrom
  let endDate := raw.effectiveTo.map fun (ey, em, ed) => { year := ey, month := em, day := ed }
  let (esN, esD) := raw.equityStcgRate
  let (elN, elD) := raw.equityLtcgRate
  let (dlN, dlD) := raw.debtLtcgRate
  { id := raw.id
    effectiveFrom := { year := fy, month := fm, day := fd }
    effectiveTo := endDate
    equityStcgRate := { num := esN, den := esD }
    equityLtcgRate := { num := elN, den := elD }
    debtLtcgRate := { num := dlN, den := dlD }
    debtIndexation := raw.debtIndexation
    section112aExemptionPaise := raw.section112aExemptionPaise
    holdingMonthsEquity := raw.holdingMonthsEquity
    holdingMonthsDebt := raw.holdingMonthsDebt }

/-- Statutory regime packs loaded directly from `Generated.Statutory.regimePacks`. -/
def regimePacks : List RegimePack :=
  PortfolioSpec.Generated.Statutory.regimePacks.map fromGenerated

/-- Valid Gregorian calendar date predicate (`1 ≤ month ≤ 12` and `1 ≤ day ≤ daysInMonth`). -/
def isValidDate (d : CivilDate) : Bool :=
  1 ≤ d.month && d.month ≤ 12 && 1 ≤ d.day && d.day ≤ daysInMonth d.year d.month

/-- Predicate asserting whether a civil date falls inside a regime pack's inclusive span. -/
def regimeCovers (pack : RegimePack) (d : CivilDate) : Bool :=
  CivilDate.leq pack.effectiveFrom d &&
    match pack.effectiveTo with
    | some endDate => CivilDate.leq d endDate
    | none => true

private theorem leq_iff (a b : CivilDate) :
    CivilDate.leq a b = true ↔
      a.year < b.year ∨ (a.year = b.year ∧ a.month < b.month) ∨
        (a.year = b.year ∧ a.month = b.month ∧ a.day ≤ b.day) := by
  simp [CivilDate.leq, Bool.or_eq_true, Bool.and_eq_true, beq_iff_eq, decide_eq_true_eq,
    and_assoc, or_assoc]

private theorem leq_false_iff (a b : CivilDate) :
    CivilDate.leq a b = false ↔
      ¬(a.year < b.year ∨ (a.year = b.year ∧ a.month < b.month) ∨
        (a.year = b.year ∧ a.month = b.month ∧ a.day ≤ b.day)) := by
  rw [← Bool.not_eq_true, leq_iff]

/-- The generated statutory regime table is non-empty. -/
theorem regime_packs_nonempty : regimePacks ≠ [] := by
  simp [regimePacks, PortfolioSpec.Generated.Statutory.regimePacks]

/-- No two distinct regime packs overlap on any `CivilDate` key. -/
theorem regime_packs_disjoint (p q : RegimePack)
    (hp : p ∈ regimePacks) (hq : q ∈ regimePacks) (d : CivilDate)
    (hcp : regimeCovers p d = true) (hcq : regimeCovers q d = true) :
    p = q := by
  simp only [regimePacks, PortfolioSpec.Generated.Statutory.regimePacks, List.map_cons,
    List.map_nil, List.mem_cons, List.not_mem_nil, or_false] at hp hq
  rcases hp with rfl | rfl | rfl <;> rcases hq with rfl | rfl | rfl
  · rfl
  · exfalso
    simp only [fromGenerated, regimeCovers, Option.map_some, Bool.and_eq_true, leq_iff] at hcp hcq
    omega
  · exfalso
    simp only [fromGenerated, regimeCovers, Option.map_some, Option.map_none, Bool.and_eq_true,
      leq_iff] at hcp hcq
    omega
  · exfalso
    simp only [fromGenerated, regimeCovers, Option.map_some, Bool.and_eq_true, leq_iff] at hcp hcq
    omega
  · rfl
  · exfalso
    simp only [fromGenerated, regimeCovers, Option.map_some, Option.map_none, Bool.and_eq_true,
      leq_iff] at hcp hcq
    omega
  · exfalso
    simp only [fromGenerated, regimeCovers, Option.map_some, Option.map_none, Bool.and_eq_true,
      leq_iff] at hcp hcq
    omega
  · exfalso
    simp only [fromGenerated, regimeCovers, Option.map_some, Option.map_none, Bool.and_eq_true,
      leq_iff] at hcp hcq
    omega
  · rfl

/-- Every valid Gregorian calendar date on or after `2001-04-01` is covered by exactly one pack. -/
theorem regime_packs_contiguous_from_2001 (d : CivilDate)
    (hvalid : isValidDate d = true)
    (hfrom : CivilDate.leq { year := 2001, month := 4, day := 1 } d = true) :
    (regimePacks.filter (fun p => regimeCovers p d)).length = 1 := by
  by_cases h1 : CivilDate.leq d { year := 2018, month := 1, day := 31 } = true
  · have h1' := (leq_iff _ _).mp h1
    dsimp only at h1'
    have hcov1 : regimeCovers (fromGenerated ⟨"pre_budget_2018", (2001, 4, 1),
        some (2018, 1, 31), (3, 20), (0, 1), (1, 5), true, 0, 12, 36⟩) d = true := by
      simp [fromGenerated, regimeCovers, hfrom, h1]
    have hcov2 : regimeCovers (fromGenerated ⟨"post_gf_pre_budget_2024", (2018, 2, 1),
        some (2024, 7, 22), (3, 20), (1, 10), (1, 5), true, 10000000, 12, 36⟩) d = false := by
      have hf : CivilDate.leq { year := 2018, month := 2, day := 1 } d = false := by
        rw [leq_false_iff]; dsimp only; omega
      simp [fromGenerated, regimeCovers, hf]
    have hcov3 : regimeCovers (fromGenerated ⟨"budget_2024_current", (2024, 7, 23),
        none, (1, 5), (1, 8), (1, 8), false, 12500000, 12, 24⟩) d = false := by
      have hf : CivilDate.leq { year := 2024, month := 7, day := 23 } d = false := by
        rw [leq_false_iff]; dsimp only; omega
      simp [fromGenerated, regimeCovers, hf]
    simp [regimePacks, PortfolioSpec.Generated.Statutory.regimePacks, hcov1, hcov2, hcov3]
  · have h1f : CivilDate.leq d { year := 2018, month := 1, day := 31 } = false :=
      Bool.eq_false_iff.mpr h1
    have h1' := (leq_false_iff _ _).mp h1f
    dsimp only at h1'
    have hgt1 : CivilDate.leq { year := 2018, month := 2, day := 1 } d = true := by
      rw [leq_iff]; dsimp only
      simp only [isValidDate, Bool.and_eq_true, decide_eq_true_eq] at hvalid
      by_cases hy : d.year = 2018
      · by_cases hm : d.month = 1
        · have hdim : daysInMonth d.year d.month = 31 := by simp [hm, daysInMonth]
          omega
        · omega
      · omega
    have hcov1 : regimeCovers (fromGenerated ⟨"pre_budget_2018", (2001, 4, 1),
        some (2018, 1, 31), (3, 20), (0, 1), (1, 5), true, 0, 12, 36⟩) d = false := by
      simp [fromGenerated, regimeCovers, h1f]
    by_cases h2 : CivilDate.leq d { year := 2024, month := 7, day := 22 } = true
    · have h2' := (leq_iff _ _).mp h2
      dsimp only at h2'
      have hcov2 : regimeCovers (fromGenerated ⟨"post_gf_pre_budget_2024", (2018, 2, 1),
          some (2024, 7, 22), (3, 20), (1, 10), (1, 5), true, 10000000, 12, 36⟩) d = true := by
        simp [fromGenerated, regimeCovers, hgt1, h2]
      have hcov3 : regimeCovers (fromGenerated ⟨"budget_2024_current", (2024, 7, 23),
          none, (1, 5), (1, 8), (1, 8), false, 12500000, 12, 24⟩) d = false := by
        have hf : CivilDate.leq { year := 2024, month := 7, day := 23 } d = false := by
          rw [leq_false_iff]; dsimp only; omega
        simp [fromGenerated, regimeCovers, hf]
      simp [regimePacks, PortfolioSpec.Generated.Statutory.regimePacks, hcov1, hcov2, hcov3]
    · have h2f : CivilDate.leq d { year := 2024, month := 7, day := 22 } = false :=
        Bool.eq_false_iff.mpr h2
      have h2' := (leq_false_iff _ _).mp h2f
      dsimp only at h2'
      have hcov2 : regimeCovers (fromGenerated ⟨"post_gf_pre_budget_2024", (2018, 2, 1),
          some (2024, 7, 22), (3, 20), (1, 10), (1, 5), true, 10000000, 12, 36⟩) d = false := by
        simp [fromGenerated, regimeCovers, h2f]
      have hcov3 : regimeCovers (fromGenerated ⟨"budget_2024_current", (2024, 7, 23),
          none, (1, 5), (1, 8), (1, 8), false, 12500000, 12, 24⟩) d = true := by
        have ht : CivilDate.leq { year := 2024, month := 7, day := 23 } d = true := by
          rw [leq_iff]; dsimp only; omega
        simp [fromGenerated, regimeCovers, ht]
      simp [regimePacks, PortfolioSpec.Generated.Statutory.regimePacks, hcov1, hcov2, hcov3]

end PortfolioSpec.Tax.Regimes
