import PortfolioSpec.Arithmetic

namespace PortfolioSpec.Xray

open PortfolioSpec

/-- Integer minimum helper for weighted overlap terms. -/
def imin (a b : Int) : Int :=
  if a ≤ b then a else b

/-- Integer maximum helper for remainder tie-breaking. -/
def imax (a b : Int) : Int :=
  if a ≤ b then b else a

theorem imin_le_left (a b : Int) : imin a b ≤ a := by
  unfold imin
  split <;> omega

theorem imin_le_right (a b : Int) : imin a b ≤ b := by
  unfold imin
  split <;> omega

theorem imin_nonneg (a b : Int) (ha : 0 ≤ a) (hb : 0 ≤ b) : 0 ≤ imin a b := by
  unfold imin
  split <;> omega

theorem imin_self (a : Int) : imin a a = a := by
  unfold imin
  split <;> omega

theorem imin_comm (a b : Int) : imin a b = imin b a := by
  unfold imin
  split <;> split <;> omega

theorem le_imax_left (a b : Int) : a ≤ imax a b := by
  unfold imax
  split <;> omega

theorem le_imax_right (a b : Int) : b ≤ imax a b := by
  unfold imax
  split <;> omega

theorem imax_comm (a b : Int) : imax a b = imax b a := by
  unfold imax
  split <;> split <;> omega

/-- Sum of an integer list, used by the list-based X-Ray kernels. -/
def sumInts : List Int → Int
  | [] => 0
  | value :: rest => value + sumInts rest

theorem sumInts_nonneg (values : List Int) (h : ∀ value ∈ values, 0 ≤ value) :
    0 ≤ sumInts values := by
  induction values with
  | nil => simp [sumInts]
  | cons value rest ih =>
    simp only [sumInts]
    have hvalue : 0 ≤ value := h value (by simp)
    have hrest : ∀ item ∈ rest, 0 ≤ item := by
      intro item hmem
      exact h item (by simp [hmem])
    have hsum := ih hrest
    omega

theorem sumInts_map_nonneg {α : Type} (f : α → Int) (values : List α)
    (h : ∀ value ∈ values, 0 ≤ f value) :
    0 ≤ sumInts (values.map f) := by
  induction values with
  | nil => simp [sumInts]
  | cons value rest ih =>
    simp only [List.map_cons, sumInts]
    have hhead := h value (by simp)
    have htail : ∀ item ∈ rest, 0 ≤ f item := by
      intro item hmem
      exact h item (by simp [hmem])
    have hrest := ih htail
    omega

/-- Market-cap tier of a generated security catalog entry. -/
inductive CatalogTier where
  | large
  | mid
  | small
  | other
deriving BEq, DecidableEq, Repr

/-- Text identifier for a catalog tier, matching `MarketCapTier::as_str`. -/
def CatalogTier.asText : CatalogTier → String
  | .large => "large"
  | .mid => "mid"
  | .small => "small"
  | .other => "other"

/-- One security metadata entry in the generated catalog. -/
structure CatalogEntry where
  name : String
  isin : String
  symbol : String
  sector : String
  tier : CatalogTier
  rank : Option Int
deriving BEq, DecidableEq, Repr

/-- Per-pass catalog match indices in resolver precedence order. -/
structure CatalogCandidates where
  isin : Option Nat := none
  symbol : Option Nat := none
  exactName : Option Nat := none
  normalizedName : Option Nat := none
  symbolWord : Option Nat := none
  nameToken : Option Nat := none
deriving BEq, DecidableEq, Repr

/-- Pure resolver selecting the winning catalog index in precedence order. -/
def resolveCatalogIndex (candidates : CatalogCandidates) : Option Nat :=
  match candidates.isin with
  | some index => some index
  | none =>
    match candidates.symbol with
    | some index => some index
    | none =>
      match candidates.exactName with
      | some index => some index
      | none =>
        match candidates.normalizedName with
        | some index => some index
        | none =>
          match candidates.symbolWord with
          | some index => some index
          | none => candidates.nameToken

/-- Safe list indexing helper for catalog lookup certificates. -/
def listGet? {α : Type} : List α → Nat → Option α
  | [], _ => none
  | value :: _, 0 => some value
  | _ :: rest, index + 1 => listGet? rest index

/-- Resolves a catalog entry from generated data using candidate precedence. -/
def resolveCatalog (catalog : List CatalogEntry)
    (candidates : CatalogCandidates) : Option CatalogEntry :=
  match resolveCatalogIndex candidates with
  | some index => listGet? catalog index
  | none => none

theorem resolveCatalogIndex_isin (candidates : CatalogCandidates) (index : Nat)
    (h : candidates.isin = some index) :
    resolveCatalogIndex candidates = some index := by
  simp [resolveCatalogIndex, h]

theorem resolveCatalogIndex_symbol (candidates : CatalogCandidates) (index : Nat)
    (hisin : candidates.isin = none) (hsymbol : candidates.symbol = some index) :
    resolveCatalogIndex candidates = some index := by
  simp [resolveCatalogIndex, hisin, hsymbol]

theorem resolveCatalogIndex_exactName (candidates : CatalogCandidates) (index : Nat)
    (hisin : candidates.isin = none) (hsymbol : candidates.symbol = none)
    (hexact : candidates.exactName = some index) :
    resolveCatalogIndex candidates = some index := by
  simp [resolveCatalogIndex, hisin, hsymbol, hexact]

theorem resolveCatalogIndex_none (candidates : CatalogCandidates)
    (hisin : candidates.isin = none) (hsymbol : candidates.symbol = none)
    (hexact : candidates.exactName = none) (hnorm : candidates.normalizedName = none)
    (hword : candidates.symbolWord = none) (htoken : candidates.nameToken = none) :
    resolveCatalogIndex candidates = none := by
  simp [resolveCatalogIndex, hisin, hsymbol, hexact, hnorm, hword, htoken]

/-- Unique list check used by catalog integrity certificates. -/
def hasUniqueValues (values : List String) : Bool :=
  values.eraseDups.length == values.length

/-- Checks generated catalog size, non-empty fields, and unique identifiers. -/
def catalogIntegrity (catalog : List CatalogEntry) (minCount : Nat) : Bool :=
  catalog.length >= minCount &&
    catalog.all (fun entry =>
      !entry.isin.isEmpty && !entry.symbol.isEmpty &&
        !entry.name.isEmpty && !entry.sector.isEmpty) &&
    hasUniqueValues (catalog.map (fun entry => entry.isin)) &&
    hasUniqueValues (catalog.map (fun entry => entry.symbol)) &&
    hasUniqueValues (catalog.map (fun entry => entry.name))

def resolvedSector? : Option CatalogEntry → Option String
  | none => none
  | some entry => some entry.sector

def resolvedTier : Option CatalogEntry → CatalogTier
  | none => .other
  | some entry => entry.tier

def resolvedSectorOrOther : Option CatalogEntry → String
  | none => "Other"
  | some entry => entry.sector

/-- Scenario check variant for security-master resolution scenarios. -/
inductive CatalogCheck where
  | resolve (candidates : CatalogCandidates) (expectedSector : Option String)
      (expectedTier : CatalogTier) (expectedTierText : String)
  | marketCap (candidates : CatalogCandidates) (expectedTier : CatalogTier)
  | sector (candidates : CatalogCandidates) (expectedSector : String)
  | integrity (minCount : Nat)
  | notSector (candidates : CatalogCandidates) (forbiddenSector : String)

/-- Certifies one security-master catalog lookup or integrity check. -/
def certifyCatalogCheck (catalog : List CatalogEntry) : CatalogCheck → Bool
  | .resolve candidates expectedSector expectedTier expectedTierText =>
    let entry := resolveCatalog catalog candidates
    resolvedSector? entry == expectedSector &&
      resolvedTier entry == expectedTier &&
      (resolvedTier entry).asText == expectedTierText
  | .marketCap candidates expectedTier =>
    resolvedTier (resolveCatalog catalog candidates) == expectedTier
  | .sector candidates expectedSector =>
    resolvedSectorOrOther (resolveCatalog catalog candidates) == expectedSector
  | .integrity minCount => catalogIntegrity catalog minCount
  | .notSector candidates forbiddenSector =>
    resolvedSector? (resolveCatalog catalog candidates) != some forbiddenSector

/-- Certifies all checks for one registered security-master scenario. -/
def certifyCatalogCase (catalog : List CatalogEntry)
    (checks : List CatalogCheck) : Bool :=
  checks.all (certifyCatalogCheck catalog)

/-- A stock identifier paired with a scaled portfolio weight. -/
structure WeightEntry where
  stockId : Nat
  weight : Int
deriving BEq, DecidableEq, Repr

/-- One expected common-stock overlap row. -/
structure OverlapRow where
  stockId : Nat
  weightA : Int
  weightB : Int
deriving BEq, DecidableEq, Repr

def positiveWeight (weight : Int) : Int :=
  if weight > 0 then weight else 0

theorem positiveWeight_nonneg (weight : Int) : 0 ≤ positiveWeight weight := by
  unfold positiveWeight
  split <;> omega

/-- Sums positive weights matching a stock identifier, aggregating duplicates. -/
def weightOfFrom (entries : List WeightEntry) (id : Nat) (acc : Int) : Int :=
  match entries with
  | [] => acc
  | entry :: rest =>
    let next :=
      if entry.stockId == id then acc + positiveWeight entry.weight else acc
    weightOfFrom rest id next

/-- Weighs a stock identifier over an entry list. -/
def weightOf (entries : List WeightEntry) (id : Nat) : Int :=
  weightOfFrom entries id 0

theorem weightOfFrom_nonneg (entries : List WeightEntry) (id : Nat) (acc : Int)
    (hacc : 0 ≤ acc) : 0 ≤ weightOfFrom entries id acc := by
  induction entries generalizing acc with
  | nil => simpa [weightOfFrom] using hacc
  | cons entry rest ih =>
    unfold weightOfFrom
    dsimp only
    split
    · apply ih (acc + positiveWeight entry.weight)
      have hpositive := positiveWeight_nonneg entry.weight
      omega
    · exact ih acc hacc

theorem weightOf_nonneg (entries : List WeightEntry) (id : Nat) :
    0 ≤ weightOf entries id := by
  unfold weightOf
  exact weightOfFrom_nonneg entries id 0 (by omega)

/-- Total positive weight over a canonical universe of stock identifiers. -/
def weightTotal (entries : List WeightEntry) (ids : List Nat) : Int :=
  sumInts (ids.map (fun id => weightOf entries id))

/-- Weighted overlap sum over a canonical universe of stock identifiers. -/
def weightedOverlap (ids : List Nat) (entriesA entriesB : List WeightEntry) : Int :=
  sumInts (ids.map (fun id => imin (weightOf entriesA id) (weightOf entriesB id)))

theorem weightTotal_nonneg (entries : List WeightEntry) (ids : List Nat) :
    0 ≤ weightTotal entries ids := by
  unfold weightTotal
  apply sumInts_map_nonneg
  intro id _hid
  exact weightOf_nonneg entries id

theorem weightedOverlap_nonneg (ids : List Nat) (entriesA entriesB : List WeightEntry) :
    0 ≤ weightedOverlap ids entriesA entriesB := by
  unfold weightedOverlap
  apply sumInts_map_nonneg
  intro id _hid
  exact imin_nonneg _ _ (weightOf_nonneg entriesA id) (weightOf_nonneg entriesB id)

/-- Weighted overlap is symmetric in the two funds. -/
theorem weightedOverlap_symmetry (ids : List Nat)
    (entriesA entriesB : List WeightEntry) :
    weightedOverlap ids entriesA entriesB =
      weightedOverlap ids entriesB entriesA := by
  unfold weightedOverlap
  induction ids with
  | nil => rfl
  | cons id rest ih =>
    simp only [List.map_cons, sumInts]
    rw [imin_comm, ih]

/-- Self-overlap equals the sum of positive fund weights over the universe. -/
theorem weightedOverlap_self (ids : List Nat) (entries : List WeightEntry) :
    weightedOverlap ids entries entries = weightTotal entries ids := by
  unfold weightedOverlap weightTotal
  induction ids with
  | nil => rfl
  | cons id rest ih =>
    simp only [List.map_cons, sumInts]
    rw [imin_self, ih]

/-- Overlap never exceeds either fund's total positive weight. -/
theorem weightedOverlap_le_left (ids : List Nat)
    (entriesA entriesB : List WeightEntry) :
    weightedOverlap ids entriesA entriesB ≤ weightTotal entriesA ids := by
  unfold weightedOverlap weightTotal
  induction ids with
  | nil => simp [sumInts]
  | cons id rest ih =>
    simp only [List.map_cons, sumInts]
    have hle := imin_le_left (weightOf entriesA id) (weightOf entriesB id)
    omega

/-- Overlap never exceeds the second fund's total positive weight. -/
theorem weightedOverlap_le_right (ids : List Nat)
    (entriesA entriesB : List WeightEntry) :
    weightedOverlap ids entriesA entriesB ≤ weightTotal entriesB ids := by
  rw [weightedOverlap_symmetry]
  exact weightedOverlap_le_left ids entriesB entriesA

/-- State of one allocation bucket: floor share and exact remainder numerator. -/
structure AllocationState where
  floor : Int
  remainder : Int
deriving BEq, DecidableEq, Repr

/-- Sum of floors over an allocation state list. -/
def stateFloorSum : List AllocationState → Int
  | [] => 0
  | state :: rest => state.floor + stateFloorSum rest

def floorsOf (states : List AllocationState) : List Int :=
  states.map (fun state => state.floor)

theorem floorsOf_sum (states : List AllocationState) :
    sumInts (floorsOf states) = stateFloorSum states := by
  induction states with
  | nil => rfl
  | cons state rest ih =>
    change state.floor + sumInts (floorsOf rest) =
      state.floor + stateFloorSum rest
    rw [ih]

def maxRemainderFrom (best : Int) (states : List AllocationState) : Int :=
  match states with
  | [] => best
  | state :: rest =>
    maxRemainderFrom (imax best state.remainder) rest

def maxRemainder : List AllocationState → Int
  | [] => 0
  | state :: rest => maxRemainderFrom state.remainder rest

theorem maxRemainderFrom_is_best (best : Int) (states : List AllocationState) :
    maxRemainderFrom best states = best ∨
      ∃ state ∈ states, state.remainder = maxRemainderFrom best states := by
  induction states generalizing best with
  | nil => left; rfl
  | cons state rest ih =>
    have hrec := ih (imax best state.remainder)
    unfold maxRemainderFrom
    cases hrec with
    | inl hleft =>
      by_cases hle : best ≤ state.remainder
      · have himax : imax best state.remainder = state.remainder := by
          unfold imax
          simp [hle]
        right
        refine ⟨state, by simp, ?_⟩
        simpa [himax] using hleft.symm
      · have himax : imax best state.remainder = best := by
          unfold imax
          simp [hle]
        left
        simpa [himax] using hleft
    | inr hright =>
      right
      rcases hright with ⟨found, hmem, hrem⟩
      exact ⟨found, by simp [hmem], hrem⟩

theorem maxRemainder_mem (state : AllocationState) (rest : List AllocationState) :
    ∃ found ∈ state :: rest,
      found.remainder = maxRemainder (state :: rest) := by
  have hbest := maxRemainderFrom_is_best state.remainder rest
  unfold maxRemainder
  dsimp only
  cases hbest with
  | inl hleft =>
    exact ⟨state, by simp, hleft.symm⟩
  | inr hright =>
    rcases hright with ⟨found, hmem, hrem⟩
    exact ⟨found, by simp [hmem], hrem⟩

/-- Increments the first state with the target remainder and subtracts the
denominator from its remainder numerator. -/
def bumpFirst (sum target : Int) : List AllocationState → List AllocationState
  | [] => []
  | state :: rest =>
    if state.remainder == target then
      { floor := state.floor + 1, remainder := state.remainder - sum } :: rest
    else
      state :: bumpFirst sum target rest

theorem bumpFirst_length (sum target : Int) (states : List AllocationState) :
    (bumpFirst sum target states).length = states.length := by
  induction states with
  | nil => rfl
  | cons state rest ih =>
    unfold bumpFirst
    split <;> simp [ih]

theorem bumpFirst_floorSum (sum target : Int) (states : List AllocationState)
    (hexists : ∃ state ∈ states, state.remainder = target) :
    stateFloorSum (bumpFirst sum target states) = stateFloorSum states + 1 := by
  induction states with
  | nil =>
    rcases hexists with ⟨state, hmem, _⟩
    cases hmem
  | cons state rest ih =>
    unfold bumpFirst
    split
    · rename_i hbeq
      have hEq : state.remainder = target := by simpa using hbeq
      simp [stateFloorSum]
      omega
    · rename_i hneq
      have hNe : state.remainder ≠ target := by simpa using hneq
      have hrest : ∃ found ∈ rest, found.remainder = target := by
        rcases hexists with ⟨found, hmem, hrem⟩
        rcases List.mem_cons.mp hmem with rfl | htail
        · omega
        · exact ⟨found, htail, hrem⟩
      have hih := ih hrest
      simp only [stateFloorSum]
      rw [hih]
      omega

/-- Bumps the state with the maximum remainder, breaking ties by first index. -/
def bumpMax (sum : Int) (states : List AllocationState) : List AllocationState :=
  match states with
  | [] => []
  | state :: rest =>
    let target := maxRemainder (state :: rest)
    bumpFirst sum target (state :: rest)

theorem bumpMax_nonempty (sum : Int) (state : AllocationState)
    (rest : List AllocationState) :
    bumpMax sum (state :: rest) ≠ [] := by
  unfold bumpMax
  dsimp only
  unfold bumpFirst
  split <;> simp

theorem bumpMax_floorSum (sum : Int) (state : AllocationState)
    (rest : List AllocationState) :
    stateFloorSum (bumpMax sum (state :: rest)) =
      stateFloorSum (state :: rest) + 1 := by
  unfold bumpMax
  dsimp only
  apply bumpFirst_floorSum
  exact maxRemainder_mem state rest

/-- Distributes `fuel` largest-remainder increments. -/
def distributeRemaining : Nat → Int → List AllocationState → List AllocationState
  | 0, _, states => states
  | _ + 1, _, [] => []
  | fuel + 1, sum, states => distributeRemaining fuel sum (bumpMax sum states)

theorem distributeRemaining_floorSum (fuel : Nat) (sum : Int)
    (states : List AllocationState) (hne : states ≠ []) :
    stateFloorSum (distributeRemaining fuel sum states) =
      stateFloorSum states + Int.ofNat fuel := by
  induction fuel generalizing states with
  | zero => simp [distributeRemaining]
  | succ fuel ih =>
    cases states with
    | nil => contradiction
    | cons state rest =>
      unfold distributeRemaining
      have hbumped := bumpMax_floorSum sum state rest
      have hneBumped := bumpMax_nonempty sum state rest
      have hrest := ih (bumpMax sum (state :: rest)) hneBumped
      rw [hrest, hbumped]
      have hsucc : Int.ofNat fuel.succ = Int.ofNat fuel + 1 := by
        change ((fuel.succ : Nat) : Int) = ((fuel : Nat) : Int) + 1
        exact Int.natCast_succ fuel
      rw [hsucc]
      omega

def baseAllocationState (weight total sum : Int) : AllocationState :=
  let numerator := weight * total
  let floor := numerator / sum
  { floor := floor, remainder := numerator - floor * sum }

def baseStates (weights : List Int) (total sum : Int) : List AllocationState :=
  weights.map (fun weight => baseAllocationState weight total sum)

/-- Hare-Niemeyer basis-point allocation mirroring the exact Rust kernel. -/
def distributeBasisPoints (weights : List Int) (total : Int) : List Int :=
  if weights.isEmpty then []
  else if total ≤ 0 then weights.map (fun _ => 0)
  else
    let sum := sumInts weights
    if sum ≤ 0 then weights.map (fun _ => 0)
    else
      let states := baseStates weights total sum
      let base := stateFloorSum states
      let remaining := total - base
      let finalStates :=
        if remaining > 0 then
          distributeRemaining (Int.toNat remaining) sum states
        else states
      floorsOf finalStates

/-- Sum invariant for the basis-point allocator when the residual is non-negative. -/
theorem distributeBasisPoints_sum (weights : List Int) (total : Int)
    (hnonempty : weights ≠ []) (hpositive : 0 < total)
    (hsumPositive : 0 < sumInts weights)
    (hremaining : 0 ≤ total - stateFloorSum
      (baseStates weights total (sumInts weights))) :
    sumInts (distributeBasisPoints weights total) = total := by
  unfold distributeBasisPoints
  have hempty : weights.isEmpty = false := by
    cases weights with
    | nil => contradiction
    | cons _ _ => rfl
  have htotal : ¬ total ≤ 0 := by omega
  have hsum : ¬ sumInts weights ≤ 0 := by omega
  simp only [hempty, Bool.false_eq_true, ↓reduceIte, htotal, hsum]
  have hstatesNonempty : baseStates weights total (sumInts weights) ≠ [] := by
    intro hstates
    have hmap : (weights.map (fun weight =>
        baseAllocationState weight total (sumInts weights))).length = 0 := by
      simpa [baseStates] using congrArg List.length hstates
    have hlen : weights.length = 0 := by simpa using hmap
    have : weights = [] := List.length_eq_zero_iff.mp hlen
    contradiction
  have hremainingNonneg :
      0 ≤ total - stateFloorSum (baseStates weights total (sumInts weights)) :=
    hremaining
  have htoNat :
      Int.ofNat (Int.toNat (total - stateFloorSum
        (baseStates weights total (sumInts weights)))) =
        total - stateFloorSum (baseStates weights total (sumInts weights)) := by
    exact Int.toNat_of_nonneg hremainingNonneg
  by_cases hgt : total - stateFloorSum
      (baseStates weights total (sumInts weights)) > 0
  · simp only [hgt, ↓reduceIte]
    have hfloor := distributeRemaining_floorSum
      (Int.toNat (total - stateFloorSum
        (baseStates weights total (sumInts weights))))
      (sumInts weights) (baseStates weights total (sumInts weights))
      hstatesNonempty
    rw [htoNat] at hfloor
    rw [floorsOf_sum, hfloor]
    omega
  · simp only [hgt, ↓reduceIte]
    have hzero : total - stateFloorSum
        (baseStates weights total (sumInts weights)) = 0 := by
      omega
    rw [floorsOf_sum]
    omega

/-- Four-way allocation normalization as exact `(numerator, denominator)` pairs. -/
def normalizeAllocation (components : List Int) : List (Int × Int) :=
  let total := sumInts components
  if total == 0 then
    components.map (fun _ => (0, 1))
  else if total > 0 then
    components.map (fun component => (component * 100, total))
  else
    components.map (fun component => (-(component * 100), -total))

theorem normalizeAllocation_zero (components : List Int)
    (hzero : sumInts components = 0) :
    normalizeAllocation components = components.map (fun _ => (0, 1)) := by
  unfold normalizeAllocation
  simp [hzero]

theorem normalizeAllocation_positive (components : List Int)
    (hpos : 0 < sumInts components) :
    normalizeAllocation components =
      components.map (fun component => (component * 100, sumInts components)) := by
  unfold normalizeAllocation
  have hnotzero : (sumInts components == 0) = false := by
    have : sumInts components ≠ 0 := by omega
    simp [this]
  have hgt : sumInts components > 0 := hpos
  simp [hnotzero, hgt]

theorem sumInts_map_mul_right (values : List Int) (factor : Int) :
    sumInts (values.map (fun value => value * factor)) =
      factor * sumInts values := by
  induction values with
  | nil => simp [sumInts]
  | cons value rest ih =>
    simp only [List.map_cons, sumInts]
    rw [ih, Int.mul_add, Int.mul_comm factor value]

theorem map_fst_positive (components : List Int) (total : Int) :
    (components.map (fun component => (component * 100, total))).map
        (fun pair => pair.1) =
      components.map (fun component => component * 100) := by
  induction components with
  | nil => rfl
  | cons component rest ih =>
    simp only [List.map_cons, ih]

theorem all_snd_eq (components : List Int) (total : Int) :
    (components.map (fun component => (component * 100, total))).all
        (fun pair => pair.2 = total) = true := by
  induction components with
  | nil => rfl
  | cons component rest ih =>
    simp only [List.map_cons, List.all_cons, Bool.and_eq_true]
    exact ⟨rfl, ih⟩

theorem normalizeAllocation_ratio_sum (components : List Int)
    (hpos : 0 < sumInts components) :
    sumInts ((normalizeAllocation components).map (fun pair => pair.1)) =
      100 * sumInts components := by
  rw [normalizeAllocation_positive components hpos]
  rw [map_fst_positive components (sumInts components)]
  exact sumInts_map_mul_right components 100

theorem normalizeAllocation_denominators (components : List Int)
    (hpos : 0 < sumInts components) :
    (normalizeAllocation components).all
      (fun pair => pair.2 = sumInts components) = true := by
  rw [normalizeAllocation_positive components hpos]
  exact all_snd_eq components (sumInts components)

/-- Scenario input and expected output for weighted overlap. -/
structure OverlapCase where
  stockIds : List Nat
  entriesA : List WeightEntry
  entriesB : List WeightEntry
  expectedOverlap : Int
  expectedCommon : List OverlapRow
  /-- Expected self-overlap (fund against itself), when the fixture asserts it. -/
  expectedSelf : Option Int := none
deriving BEq, Repr

/-- Expected common-stock row matches the weighted row sums of the two funds. -/
def overlapRowsMatch (case : OverlapCase) : Bool :=
  case.expectedCommon.all (fun row =>
    weightOf case.entriesA row.stockId == row.weightA &&
      weightOf case.entriesB row.stockId == row.weightB)

/-- Adjacent rows are ordered by max weight descending, then stock id ascending. -/
def overlapRowsOrdered : List OverlapRow → Bool
  | [] => true
  | [_] => true
  | first :: second :: rest =>
    let firstMax := imax first.weightA first.weightB
    let secondMax := imax second.weightA second.weightB
    (firstMax > secondMax ||
        (firstMax == secondMax && first.stockId < second.stockId)) &&
      overlapRowsOrdered (second :: rest)

/-- Sum of expected common-stock minimum contributions. -/
def overlapRowsTotal (rows : List OverlapRow) : Int :=
  sumInts (rows.map (fun row => imin row.weightA row.weightB))

/-- Kernel-checkable certificate for one weighted overlap scenario. -/
def certifyOverlapCase (case : OverlapCase) : Bool :=
  let overlap := weightedOverlap case.stockIds case.entriesA case.entriesB
  overlap == case.expectedOverlap &&
    weightedOverlap case.stockIds case.entriesB case.entriesA == case.expectedOverlap &&
    0 ≤ overlap &&
    overlap ≤ weightTotal case.entriesA case.stockIds &&
    overlap ≤ weightTotal case.entriesB case.stockIds &&
    overlapRowsMatch case &&
    overlapRowsOrdered case.expectedCommon &&
    overlapRowsTotal case.expectedCommon == case.expectedOverlap &&
    (match case.expectedSelf with
     | none => true
     | some expected => weightedOverlap case.stockIds case.entriesA case.entriesA == expected)

/-- Scenario input and expected output for hierarchy basis-point projection. -/
structure HierarchyCase where
  activeSchemeWeights : List Int
  expectedRootBps : List Int
  sectorWeights : List Int
  expectedSectorBps : List Int
deriving BEq, Repr

/-- Kernel-checkable certificate for basis-point hierarchy projection. -/
def certifyHierarchyCase (case : HierarchyCase) : Bool :=
  distributeBasisPoints case.activeSchemeWeights 10_000 == case.expectedRootBps &&
    distributeBasisPoints case.sectorWeights 10_000 == case.expectedSectorBps &&
    sumInts case.expectedRootBps == 10_000 &&
    sumInts case.expectedSectorBps == 10_000 &&
    case.activeSchemeWeights.all (fun weight => 0 ≤ weight) &&
    case.sectorWeights.all (fun weight => 0 ≤ weight)

/-- Scenario input and expected output for allocation normalization. -/
structure AllocationCase where
  components : List Int
  expectedNumerators : List Int
  expectedDenominator : Int
deriving BEq, Repr

/-- Kernel-checkable certificate for allocation normalization. -/
def certifyAllocationCase (case : AllocationCase) : Bool :=
  let normalized := normalizeAllocation case.components
  normalized.map (fun pair => pair.1) == case.expectedNumerators &&
    normalized.all (fun pair => pair.2 == case.expectedDenominator) &&
    sumInts case.expectedNumerators == 100 * case.expectedDenominator

/-- One value-weighted allocation entry for aggregate certificates. -/
structure WeightedFour where
  value : Int
  components : List Int
deriving BEq, Repr

/-- Non-negative portfolio value used by the weighted aggregation. -/
def positiveValue (entry : WeightedFour) : Int :=
  if entry.value > 0 then entry.value else 0

/-- Sum of non-negative entry values. -/
def weightedTotal (entries : List WeightedFour) : Int :=
  sumInts (entries.map positiveValue)

theorem weightedTotal_nonneg (entries : List WeightedFour) : 0 ≤ weightedTotal entries := by
  unfold weightedTotal positiveValue
  apply sumInts_nonneg
  intro value member
  obtain ⟨entry, _, rfl⟩ := List.mem_map.mp member
  split <;> omega

/-- Weighted numerator for one allocation component. -/
def weightedComponentTotal (index : Nat) (entries : List WeightedFour) : Int :=
  sumInts (entries.map fun entry =>
    if entry.value > 0 then entry.value * (entry.components.getD index 0) else 0)

/-- Cross-multiplied rational equality with a positive actual denominator. -/
def rateMatches (actualNum actualDen expectedNum expectedDen : Int) : Bool :=
  0 < actualDen && actualNum * expectedDen == expectedNum * actualDen

/-- Certifies value-weighted four-way components against expected percentages
   expressed as 2-decimal values over a denominator of 100. -/
def certifyAggregateComponents (entries : List WeightedFour) (expected : List Int) : Bool :=
  let total := weightedTotal entries
  expected.length == 4 &&
    (if total == 0 then
       expected.all (fun value => value == 0)
     else
       (List.range 4).all fun index =>
         rateMatches (weightedComponentTotal index entries) total (expected.getD index 0) 1)

/-- Scenario input and expected output for weighted allocation aggregation. -/
structure AggregateCase where
  assetFunds : List WeightedFour
  expectedAssetAllocation : List Int
  marketCapFunds : List WeightedFour
  expectedMarketCap : List Int
deriving BEq, Repr

/-- Kernel-checkable certificate for weighted aggregation. -/
def certifyAggregateCase (case : AggregateCase) : Bool :=
  certifyAggregateComponents case.assetFunds case.expectedAssetAllocation &&
    certifyAggregateComponents case.marketCapFunds case.expectedMarketCap

/-- One basis-point distribution expectation. -/
structure BasisPointsCase where
  weights : List Int
  total : Int
  expected : List Int
deriving BEq, Repr

/-- Kernel-checkable certificate for one basis-point distribution. -/
def certifyBasisPointsCase (case : BasisPointsCase) : Bool :=
  distributeBasisPoints case.weights case.total == case.expected &&
    case.expected.length == case.weights.length &&
    (sumInts case.weights == 0 → sumInts case.expected == 0) &&
    (0 < sumInts case.weights → sumInts case.expected == case.total)

/-- Scenario case union for X-Ray certificates. -/
inductive XrayCase where
  | overlap (case : OverlapCase)
  | hierarchy (case : HierarchyCase)
  | allocation (case : AllocationCase)
  | allocations (cases : List AllocationCase)
  | aggregate (case : AggregateCase)
  | basisPoints (cases : List BasisPointsCase)

/-- Kernel-checkable certificate for one X-Ray scenario. -/
def certifyXrayCase : XrayCase → Bool
  | .overlap case => certifyOverlapCase case
  | .hierarchy case => certifyHierarchyCase case
  | .allocation case => certifyAllocationCase case
  | .allocations cases => cases.all certifyAllocationCase
  | .aggregate case => certifyAggregateCase case
  | .basisPoints cases => cases.all certifyBasisPointsCase

-- Concrete kernel sanity checks.
#guard weightedOverlap [0, 1] [⟨0, 100000⟩, ⟨1, 85000⟩] [⟨0, 60000⟩, ⟨1, 90000⟩] == 145000
#guard weightedOverlap [0, 1] [⟨0, 100000⟩, ⟨1, 85000⟩] [⟨0, 60000⟩, ⟨1, 90000⟩] ==
  weightedOverlap [0, 1] [⟨0, 60000⟩, ⟨1, 90000⟩] [⟨0, 100000⟩, ⟨1, 85000⟩]
#guard weightOf [⟨1, 10000⟩, ⟨1, 20000⟩, ⟨2, -5000⟩] 1 == 30000
#guard distributeBasisPoints [10000, 10000, 10000] 10000 == [3334, 3333, 3333]
#guard distributeBasisPoints [10000, 20000] 10000 == [3333, 6667]
#guard sumInts (distributeBasisPoints [10000, 10000, 10000] 10000) == 10000
#guard normalizeAllocation [60, 30, 10, 0] == [(6000, 100), (3000, 100), (1000, 100), (0, 100)]
#guard resolvedTier (some ({ name := "HDFC Bank Limited", isin := "INE040A01034", symbol := "HDFCBANK", sector := "Financial Services", tier := CatalogTier.large, rank := some 3 } : CatalogEntry)) == CatalogTier.large

end PortfolioSpec.Xray
