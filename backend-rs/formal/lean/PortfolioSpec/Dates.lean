import PortfolioSpec.Arithmetic
import PortfolioSpec.Generated.Statutory

namespace PortfolioSpec.Dates

/-- Proleptic Gregorian civil date with integer calendar components. -/
structure CivilDate where
  year : Int
  month : Int
  day : Int
deriving DecidableEq, Repr

/-- Lexicographic date ordering as a Bool-valued predicate. -/
def CivilDate.leq (a b : CivilDate) : Bool :=
  a.year < b.year ||
    (a.year == b.year && a.month < b.month) ||
    (a.year == b.year && a.month == b.month && a.day <= b.day)

/-- Strict lexicographic date ordering as a Bool-valued predicate. -/
def CivilDate.lt (a b : CivilDate) : Bool :=
  CivilDate.leq a b && !CivilDate.leq b a

/-- Gregorian leap-year predicate. -/
def isLeapYear (year : Int) : Bool :=
  (year % 4 == 0 && year % 100 != 0) || year % 400 == 0

/-- Days in a calendar month (zero for an invalid month). -/
def daysInMonth (year month : Int) : Int :=
  if month == 2 then
    if isLeapYear year then 29 else 28
  else if month == 4 || month == 6 || month == 9 || month == 11 then 30
  else if 1 ≤ month && month ≤ 12 then 31
  else 0

/-- Add calendar months, clamping the day to the target month end like
`chrono::Months` (`2016-02-29 + 12 months = 2017-02-28`). -/
def addMonths (d : CivilDate) (months : Int) : CivilDate :=
  let total := d.year * 12 + (d.month - 1) + months
  let newYear := total / 12
  let newMonth := total % 12 + 1
  let maxDay := daysInMonth newYear newMonth
  let newDay := if d.day > maxDay then maxDay else d.day
  { year := newYear, month := newMonth, day := newDay }

/-- Day number relative to the proleptic Gregorian epoch (Howard Hinnant's
civil-from-days algorithm). -/
def daysFromCivil (d : CivilDate) : Int :=
  let y := d.year - (if d.month <= 2 then 1 else 0)
  let era := (if y ≥ 0 then y else y - 399) / 400
  let yoe := y - era * 400
  let mp := d.month + (if d.month > 2 then -3 else 9)
  let doy := (153 * mp + 2) / 5 + d.day - 1
  let doe := yoe * 365 + yoe / 4 - yoe / 100 + doy
  era * 146097 + doe - 719468

/-- Calendar days elapsed between two civil dates. -/
def daysBetween (start finish : CivilDate) : Int :=
  daysFromCivil finish - daysFromCivil start

/-- Indian Financial Year start year containing a date. -/
def financialYearStartYear (date : CivilDate) : Int :=
  if date.month ≥ 4 then date.year else date.year - 1

/-- Published CBDT Cost Inflation Index table by Financial Year start year.
Sourced from `backend-rs/formal/data/statutory_constants.json`. -/
def costInflationIndex (fyStartYear : Int) : Option Int :=
  PortfolioSpec.Generated.Statutory.costInflationIndex fyStartYear

/-- Statutory advance-tax quarter, splitting Q2 on the 23-Jul-2024 Budget
cutoff into Q2A (pre-Budget) and Q2B (post-Budget). -/
inductive AdvanceTaxQuarter where
  | Q1
  | Q2A
  | Q2B
  | Q3
  | Q4
  | Q5
deriving DecidableEq, Repr

/-- Resolve the advance-tax quarter for a civil date. -/
def advanceTaxQuarter (date : CivilDate) : AdvanceTaxQuarter :=
  let m := date.month
  let d := date.day
  if m == 4 || m == 5 || (m == 6 && d <= 15) then AdvanceTaxQuarter.Q1
  else if (m == 6 && d >= 16) || (m == 7 && d <= 22) then AdvanceTaxQuarter.Q2A
  else if (m == 7 && d >= 23) || m == 8 || (m == 9 && d <= 15) then AdvanceTaxQuarter.Q2B
  else if (m == 9 && d >= 16) || m == 10 || m == 11 || (m == 12 && d <= 15) then
    AdvanceTaxQuarter.Q3
  else if (m == 12 && d >= 16) || m == 1 || m == 2 || (m == 3 && d <= 15) then
    AdvanceTaxQuarter.Q4
  else AdvanceTaxQuarter.Q5

/-- Statutory Section 55(2)(ac) grandfathering cutoff date. -/
def grandfatherDate : CivilDate :=
  { year := PortfolioSpec.Generated.Statutory.grandfatherYear,
    month := PortfolioSpec.Generated.Statutory.grandfatherMonth,
    day := PortfolioSpec.Generated.Statutory.grandfatherDay }

/-- Budget 2024 statutory rate cutoff date. -/
def budget2024Date : CivilDate :=
  { year := PortfolioSpec.Generated.Statutory.budget2024Year,
    month := PortfolioSpec.Generated.Statutory.budget2024Month,
    day := PortfolioSpec.Generated.Statutory.budget2024Day }

/-- Finance Act 2023 Section 50AA debt-regime purchase cutoff. -/
def debtNewRegimeDate : CivilDate :=
  { year := PortfolioSpec.Generated.Statutory.debtNewRegimeYear,
    month := PortfolioSpec.Generated.Statutory.debtNewRegimeMonth,
    day := PortfolioSpec.Generated.Statutory.debtNewRegimeDay }

theorem leapYear_2016 : isLeapYear 2016 = true := by decide
theorem nonLeapYear_2017 : isLeapYear 2017 = false := by decide

/-- Leap-day Anniversary: 29-Feb-2016 plus 12 months clamps to 28-Feb-2017. -/
theorem addMonths_leapDay_anniversary :
    addMonths { year := 2016, month := 2, day := 29 } 12 =
      { year := 2017, month := 2, day := 28 } := by decide

/-- Adding 12 months preserves the month for any civil date. -/
theorem addMonths_12_month (d : CivilDate) (h1 : 1 ≤ d.month) (h2 : d.month ≤ 12) :
    (addMonths d 12).month = d.month := by
  unfold addMonths
  dsimp only
  have hEq : d.year * 12 + (d.month - 1) + 12 = d.year * 12 + (d.month + 11) := by
    omega
  rw [hEq]
  have hmod : (d.year * 12 + (d.month + 11)) % 12 = d.month - 1 := by
    have hdecomp := Int.mul_ediv_add_emod (d.year * 12 + (d.month + 11)) 12
    have hr0 : 0 ≤ (d.year * 12 + (d.month + 11)) % 12 :=
      Int.emod_nonneg _ (by decide)
    have hrlt : (d.year * 12 + (d.month + 11)) % 12 < 12 :=
      Int.emod_lt_of_pos _ (by decide)
    omega
  rw [hmod]
  omega

/-- Budget cutoff boundaries: day before is pre-Budget and cutoff day is post. -/
theorem day_before_budget_is_pre_budget :
    CivilDate.leq budget2024Date { year := 2024, month := 7, day := 22 } = false := by
  decide

theorem budget_cutoff_is_post_budget :
    CivilDate.leq budget2024Date budget2024Date = true := by
  decide

/-- Section 50AA purchase cutoff boundaries. -/
theorem debt_cutoff_day_before_is_pre_regime :
    CivilDate.leq debtNewRegimeDate { year := 2023, month := 3, day := 31 } = false := by
  decide

theorem debt_cutoff_day_is_post_regime :
    CivilDate.leq debtNewRegimeDate debtNewRegimeDate = true := by
  decide

-- Golden calendar/statutory helpers.
#guard daysBetween { year := 2024, month := 1, day := 10 } { year := 2024, month := 5, day := 15 } == 126
#guard financialYearStartYear { year := 2024, month := 3, day := 31 } == 2023
#guard financialYearStartYear { year := 2024, month := 4, day := 1 } == 2024
#guard costInflationIndex 2024 == some 363
#guard advanceTaxQuarter { year := 2024, month := 7, day := 22 } == AdvanceTaxQuarter.Q2A
#guard advanceTaxQuarter { year := 2024, month := 7, day := 23 } == AdvanceTaxQuarter.Q2B

end PortfolioSpec.Dates
