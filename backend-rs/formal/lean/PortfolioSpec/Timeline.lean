import PortfolioSpec.Dates

namespace PortfolioSpec.Timeline

open PortfolioSpec.Dates

/-- Days in the recent-daily granularity window. -/
def recentWindowDays : Int := 90

/-- Weekday index for Friday when Monday is index 0. -/
def fridayIndex : Int := 4

/-- Whether all calendar components describe a valid proleptic Gregorian date. -/
def isValidDate (d : CivilDate) : Bool :=
  1 ≤ d.month && d.month ≤ 12 &&
    1 ≤ d.day && d.day ≤ daysInMonth d.year d.month

/-- Monday-based weekday index (`0..=6`) for a valid civil date. -/
def weekdayIndex (d : CivilDate) : Int :=
  -- 1970-01-01 was a Thursday, index 3 when Monday = 0.
  let raw := (daysFromCivil d + 3) % 7
  if raw < 0 then raw + 7 else raw

/-- Weekday enum matching Chrono's `Weekday` display names. -/
inductive Weekday where
  | Mon
  | Tue
  | Wed
  | Thu
  | Fri
  | Sat
  | Sun
deriving BEq, DecidableEq, Repr

/-- Resolves the weekday for a valid civil date. -/
def weekdayOf (d : CivilDate) : Option Weekday :=
  match weekdayIndex d with
  | 0 => some Weekday.Mon
  | 1 => some Weekday.Tue
  | 2 => some Weekday.Wed
  | 3 => some Weekday.Thu
  | 4 => some Weekday.Fri
  | 5 => some Weekday.Sat
  | 6 => some Weekday.Sun
  | _ => none

/-- First calendar day of a month (day == 1) for a valid date. -/
def isFirstDayOfMonth (d : CivilDate) : Bool :=
  isValidDate d && d.day == 1

/-- Last calendar day of a month, including leap-year February 29. -/
def isLastDayOfMonth (d : CivilDate) : Bool :=
  isValidDate d && d.day == daysInMonth d.year d.month

/-- Granular timeline checkpoint predicate mirroring
`portfolio_exact::timeline::is_checkpoint_date`. -/
def isCheckpointDate (date today : CivilDate) (hasTransaction : Bool) : Bool :=
  if !isValidDate date || !isValidDate today then
    false
  else if hasTransaction then
    true
  else if isFirstDayOfMonth date || isLastDayOfMonth date then
    true
  else
    let dateDay := daysFromCivil date
    let todayDay := daysFromCivil today
    if todayDay - recentWindowDays ≤ dateDay && dateDay ≤ todayDay then
      true
    else
      weekdayIndex date == fridayIndex

/-- Transaction dates are always checkpoints regardless of date rules. -/
theorem isCheckpointDate_transaction (date today : CivilDate)
    (hDate : isValidDate date = true) (hToday : isValidDate today = true) :
    isCheckpointDate date today true = true := by
  unfold isCheckpointDate
  simp [hDate, hToday]

/-- Month first days are always checkpoints. -/
theorem isCheckpointDate_firstDay (date today : CivilDate)
    (hDate : isValidDate date = true) (hToday : isValidDate today = true)
    (hFirst : isFirstDayOfMonth date = true) :
    isCheckpointDate date today false = true := by
  unfold isCheckpointDate
  simp [hDate, hToday, hFirst]

/-- Month last days are always checkpoints (including leap-day February 29). -/
theorem isCheckpointDate_lastDay (date today : CivilDate)
    (hDate : isValidDate date = true) (hToday : isValidDate today = true)
    (hLast : isLastDayOfMonth date = true) :
    isCheckpointDate date today false = true := by
  unfold isCheckpointDate
  simp [hDate, hToday, hLast]

/-- Every date in the inclusive `[today - 90, today]` window is a checkpoint. -/
theorem isCheckpointDate_recentWindow (date today : CivilDate)
    (hDate : isValidDate date = true) (hToday : isValidDate today = true)
    (hLower : daysFromCivil today - recentWindowDays ≤ daysFromCivil date)
    (hUpper : daysFromCivil date ≤ daysFromCivil today)
    (hFirst : isFirstDayOfMonth date = false)
    (hLast : isLastDayOfMonth date = false) :
    isCheckpointDate date today false = true := by
  unfold isCheckpointDate
  simp [hDate, hToday, hFirst, hLast, hLower, hUpper]

/-- Fridays outside the recent window remain checkpoints. -/
theorem isCheckpointDate_friday (date today : CivilDate)
    (hDate : isValidDate date = true) (hToday : isValidDate today = true)
    (hFriday : weekdayIndex date = fridayIndex)
    (hFirst : isFirstDayOfMonth date = false)
    (hLast : isLastDayOfMonth date = false)
    (hOutside : (daysFromCivil today - recentWindowDays ≤ daysFromCivil date &&
      daysFromCivil date ≤ daysFromCivil today) = false) :
    isCheckpointDate date today false = true := by
  unfold isCheckpointDate
  simp [hDate, hToday, hFirst, hLast, hOutside, hFriday]

/-- Non-transaction, non-month-boundary, non-Friday dates outside the recent
window are not checkpoints. -/
theorem isCheckpointDate_notCheckpoint (date today : CivilDate)
    (hDate : isValidDate date = true) (hToday : isValidDate today = true)
    (hFirst : isFirstDayOfMonth date = false)
    (hLast : isLastDayOfMonth date = false)
    (hOutside : (daysFromCivil today - recentWindowDays ≤ daysFromCivil date &&
      daysFromCivil date ≤ daysFromCivil today) = false)
    (hNotFriday : weekdayIndex date ≠ fridayIndex) :
    isCheckpointDate date today false = false := by
  unfold isCheckpointDate
  simp [hDate, hToday, hFirst, hLast, hOutside, hNotFriday]

/-- Concrete boundary sanity checks mirroring the worker scenario test. -/
theorem checkpoint_old_wednesday :
    isCheckpointDate { year := 2024, month := 5, day := 15 }
      { year := 2026, month := 11, day := 18 } false = false := by decide

theorem checkpoint_old_friday :
    isCheckpointDate { year := 2024, month := 5, day := 17 }
      { year := 2026, month := 11, day := 18 } false = true := by decide

theorem checkpoint_leap_day_end :
    isCheckpointDate { year := 2024, month := 2, day := 29 }
      { year := 2026, month := 11, day := 18 } false = true := by decide

theorem checkpoint_recent_window_edges :
    isCheckpointDate { year := 2026, month := 8, day := 20 }
      { year := 2026, month := 11, day := 18 } false = true ∧
    isCheckpointDate { year := 2026, month := 8, day := 19 }
      { year := 2026, month := 11, day := 18 } false = false := by decide

/-- Fixture certificate input for one registered timeline scenario check. -/
structure CheckpointCase where
  date : CivilDate
  today : CivilDate
  expectedWithoutTransaction : Bool
  expectedWithTransaction : Bool
  expectedIsFirst : Bool
  expectedIsLast : Bool
  expectedWeekday : Weekday

/-- Kernel-checkable certificate for one timeline checkpoint scenario case. -/
def certifyCheckpointCase (c : CheckpointCase) : Bool :=
  isCheckpointDate c.date c.today false == c.expectedWithoutTransaction &&
    isCheckpointDate c.date c.today true == c.expectedWithTransaction &&
    isFirstDayOfMonth c.date == c.expectedIsFirst &&
    isLastDayOfMonth c.date == c.expectedIsLast &&
    weekdayOf c.date == some c.expectedWeekday

end PortfolioSpec.Timeline
