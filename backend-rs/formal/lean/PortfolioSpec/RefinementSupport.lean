import PortfolioSpec.Arithmetic

namespace PortfolioSpec.RefinementSupport

open PortfolioSpec

/-- Total rounding wrapper: `none` for a non-positive denominator, so
refinement vectors can be encoded without carrying a positivity proof. -/
def roundOption (num den : Int) : Option Int :=
  if h : 0 < den then some (roundDivEven num den h) else none

end PortfolioSpec.RefinementSupport
