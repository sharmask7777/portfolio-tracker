namespace PortfolioSpec

/-- Exact rational rate with an integer numerator and positive denominator. -/
structure Rate where
  num : Int
  den : Int

/-- Absolute value on `Int`, returned as an `Int` for error-bound inequalities.
Lean core exposes only `Int.natAbs` without Mathlib. -/
def intAbs (x : Int) : Int :=
  if x < 0 then -x else x

theorem intAbs_of_nonneg {x : Int} (hx : 0 ≤ x) : intAbs x = x := by
  unfold intAbs
  split <;> omega

theorem intAbs_of_nonpos {x : Int} (hx : x ≤ 0) : intAbs x = -x := by
  unfold intAbs
  split <;> omega

/-- Round `num / den` to the nearest integer with exact halves resolved to the
even quotient. Requires a positive denominator. -/
def roundDivEven (num den : Int) (_h : 0 < den) : Int :=
  let q := num / den
  let r := num % den
  let twice := 2 * r
  if twice < den then q
  else if twice > den then q + 1
  else if q % 2 = 0 then q else q + 1

/-- Multiply scaled units and NAV (`10^4` each) into paise with banker's rounding. -/
def navTimesUnits (units nav : Int) : Int :=
  roundDivEven (units * nav) 1_000_000 (by decide)

/-- Apply a rational rate to a paise amount with banker's rounding. -/
def applyRate (amount : Int) (rate : Rate) (h : 0 < rate.den) : Int :=
  roundDivEven (amount * rate.num) rate.den h

/-- The banker's-rounded result differs from the exact quotient by at most half
a unit. -/
theorem roundDivEven_error_le_half (num den : Int) (h : 0 < den) :
    intAbs (num - den * roundDivEven num den h) * 2 ≤ den := by
  unfold roundDivEven
  dsimp only
  have hdecomp : den * (num / den) + num % den = num :=
    Int.mul_ediv_add_emod num den
  have hr0 : 0 ≤ num % den := Int.emod_nonneg num (Int.ne_of_gt h)
  have hrlt : num % den < den := Int.emod_lt_of_pos num h
  split
  · rename_i _hlt
    have hdiff : num - den * (num / den) = num % den := by omega
    rw [hdiff, intAbs_of_nonneg hr0]
    omega
  · rename_i _hnotlt
    split
    · rename_i _hgt
      have hdiff : num - den * (num / den + 1) = num % den - den := by
        rw [Int.mul_add, Int.mul_one]
        omega
      rw [hdiff]
      have hnonpos : num % den - den ≤ 0 := by omega
      rw [intAbs_of_nonpos hnonpos]
      omega
    · rename_i _hnotgt
      have htie : 2 * (num % den) = den := by omega
      split
      · have hdiff : num - den * (num / den) = num % den := by omega
        rw [hdiff, intAbs_of_nonneg hr0]
        omega
      · have hdiff : num - den * (num / den + 1) = num % den - den := by
          rw [Int.mul_add, Int.mul_one]
          omega
        rw [hdiff]
        have hnonpos : num % den - den ≤ 0 := by omega
        rw [intAbs_of_nonpos hnonpos]
        omega

-- #guard checks for 5/2=2, 7/2=4, -5/2=-2, -7/2=-4, 25/10=2
#guard roundDivEven 5 2 (by decide) == 2
#guard roundDivEven 7 2 (by decide) == 4
#guard roundDivEven (-5) 2 (by decide) == -2
#guard roundDivEven (-7) 2 (by decide) == -4
#guard roundDivEven 25 10 (by decide) == 2
#guard roundDivEven 15 10 (by decide) == 2

end PortfolioSpec
