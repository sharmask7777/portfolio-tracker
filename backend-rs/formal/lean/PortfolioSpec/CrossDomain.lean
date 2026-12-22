import PortfolioSpec.Arithmetic
import PortfolioSpec.Dates
import PortfolioSpec.Fifo
import PortfolioSpec.Performance
import PortfolioSpec.Tax.Classification
import PortfolioSpec.Tax.Grandfathering
import PortfolioSpec.Tax.LossSetOff
import PortfolioSpec.Tax.Rules
import PortfolioSpec.Xray

namespace PortfolioSpec.CrossDomain

open PortfolioSpec
open PortfolioSpec.Dates
open PortfolioSpec.Fifo
open PortfolioSpec.Performance
open PortfolioSpec.Tax.Classification
open PortfolioSpec.Tax.Grandfathering
open PortfolioSpec.Tax.LossSetOff
open PortfolioSpec.Tax.Rules

-- ============================================================================
-- Allocation-free decision model for classification, parser, insights, and
-- tenant-isolated profile deletion.
-- ============================================================================

def bytesOf (s : String) : List Nat := s.toList.map Char.toNat

def asciiLower (c : Nat) : Nat :=
  if 65 ≤ c && c ≤ 90 then c + 32 else c

def asciiUpper (c : Nat) : Nat :=
  if 97 ≤ c && c ≤ 122 then c - 32 else c

def isTrimByte (b : Nat) : Bool :=
  b == 32 || b == 9 || b == 10 || b == 13 || b == 11 || b == 12

def dropLeftTrim (bs : List Nat) : List Nat :=
  match bs with
  | [] => []
  | b :: rest => if isTrimByte b then dropLeftTrim rest else b :: rest

def trimAscii (bs : List Nat) : List Nat :=
  (dropLeftTrim bs.reverse).reverse

def matchAtLower (pat text : List Nat) : Bool :=
  match pat, text with
  | [], _ => true
  | _, [] => false
  | p :: ps, t :: ts =>
      asciiLower p == asciiLower t && matchAtLower ps ts

def containsBytes (pat : List Nat) : List Nat → Bool
  | [] => pat.isEmpty
  | b :: rest =>
      if matchAtLower pat (b :: rest) then true else containsBytes pat rest

def containsAnyBytes (patterns : List (List Nat)) (text : List Nat) : Bool :=
  match patterns with
  | [] => false
  | pat :: rest =>
      if containsBytes pat text then true else containsAnyBytes rest text

def domesticEquityKeywords : List (List Nat) :=
  [ bytesOf "debt", bytesOf "bond", bytesOf "liquid", bytesOf "gilt",
    bytesOf "money market", bytesOf "overnight", bytesOf "floating rate",
    bytesOf "banking & psu", bytesOf "banking and psu", bytesOf "dynamic bond",
    bytesOf "credit risk", bytesOf "conservative", bytesOf "income",
    bytesOf "duration", bytesOf "treasury", bytesOf "multi asset",
    bytesOf "dynamic asset", bytesOf "equity savings", bytesOf "gold",
    bytesOf "silver", bytesOf "commodity", bytesOf "fof", bytesOf "fund of fund",
    bytesOf "fund of funds", bytesOf "international", bytesOf "overseas",
    bytesOf "global", bytesOf "greater china", bytesOf "emerging markets",
    bytesOf "fang+", bytesOf "hang seng", bytesOf "nasdaq", bytesOf "s&p 500",
    bytesOf "us equity" ]

def isDomesticEquityName (nameBytes : List Nat) : Bool :=
  !containsAnyBytes domesticEquityKeywords (trimAscii nameBytes)

def isElssName (nameBytes : List Nat) : Bool :=
  containsAnyBytes [bytesOf "elss", bytesOf "tax saver", bytesOf "tax plan"] nameBytes

inductive AssetKind where
  | mutualFund
  | stock
  | fixedDeposit
  | epf
  | ppf
  | sgb
  | physicalGold
deriving BEq, DecidableEq, Repr

def AssetKind.isEquity : AssetKind → Bool
  | .stock => true
  | _ => false

def AssetKind.isAlternative : AssetKind → Bool
  | .epf | .ppf | .sgb | .physicalGold => true
  | _ => false

def AssetKind.isGold : AssetKind → Bool
  | .sgb | .physicalGold => true
  | _ => false

def isEquityForAsset (kind : AssetKind) (nameBytes : List Nat) : Bool :=
  match kind with
  | .stock => true
  | .mutualFund => isDomesticEquityName nameBytes
  | _ => false

inductive CasTxType where
  | reversal
  | stampDuty
  | swp
  | stpIn
  | stpOut
  | switchIn
  | switchOut
  | dividendReinvest
  | dividendPayout
  | bonus
  | sip
  | redemption
  | purchase
  | other
deriving BEq, DecidableEq, Repr

def normalizeCasTxType (rawBytes : List Nat) : CasTxType :=
  let t := trimAscii rawBytes
  if containsAnyBytes [bytesOf "reversal", bytesOf "reversed"] t then .reversal
  else if containsAnyBytes [bytesOf "stamp duty", bytesOf "stt"] t then .stampDuty
  else if containsAnyBytes [bytesOf "swp", bytesOf "systematic withdrawal"] t then .swp
  else if containsAnyBytes [bytesOf "stp in", bytesOf "stp-in", bytesOf "stp_in"] t then .stpIn
  else if containsAnyBytes [bytesOf "stp out", bytesOf "stp-out", bytesOf "stp_out"] t then .stpOut
  else if containsAnyBytes [bytesOf "switch in", bytesOf "switch-in", bytesOf "switch_in"] t then .switchIn
  else if containsAnyBytes [bytesOf "switch out", bytesOf "switch-out", bytesOf "switch_out"] t then .switchOut
  else if containsBytes (bytesOf "reinvest") t then .dividendReinvest
  else if containsAnyBytes [bytesOf "dividend", bytesOf "idcw"] t then .dividendPayout
  else if containsBytes (bytesOf "bonus") t then .bonus
  else if containsAnyBytes [bytesOf "sip", bytesOf "systematic investment"] t then .sip
  else if containsAnyBytes [bytesOf "redemption", bytesOf "redeem", bytesOf "sell"] t then .redemption
  else if containsAnyBytes [bytesOf "purchase", bytesOf "buy", bytesOf "nfo", bytesOf "allotment"] t then .purchase
  else .other


def certifyDomesticEquityDecision (nameBytes : List Nat) (expected : Bool) : Bool :=
  isDomesticEquityName nameBytes == expected

def certifyAssetEquityDecision (kind : AssetKind) (nameBytes : List Nat)
    (expected : Bool) : Bool :=
  isEquityForAsset kind nameBytes == expected

def certifyElssSchemeDecision (kind : AssetKind) (nameBytes : List Nat)
    (expected : Bool) : Bool :=
  (kind == AssetKind.mutualFund && isElssName nameBytes) == expected

def certifyCasTxTypeDecision (rawBytes : List Nat) (expected : CasTxType) : Bool :=
  normalizeCasTxType rawBytes == expected

def certifyAssetKindCase (kind : AssetKind) (expectedEquity expectedAlternative
    expectedGold : Bool) : Bool :=
  kind.isEquity == expectedEquity &&
    kind.isAlternative == expectedAlternative &&
    kind.isGold == expectedGold

structure InsightCase where
  regularPlanPositive : Bool
  savingsPositive : Bool
  maxSingleStockPctTenths : Int
  activeSchemeCount : Int
  expectedRegularDrag : Bool
  expectedSingleStockConcentration : Bool
  expectedSchemeProliferation : Bool

def certifyInsightCase (c : InsightCase) : Bool :=
  let regularDrag := c.regularPlanPositive && c.savingsPositive
  let concentration := c.maxSingleStockPctTenths >= 100
  let proliferation := c.activeSchemeCount > 15
  regularDrag == c.expectedRegularDrag &&
    concentration == c.expectedSingleStockConcentration &&
    proliferation == c.expectedSchemeProliferation

def findOwnedIndexGo (profileIds userIds : List (List Nat))
    (targetProfileId targetUserId : List Nat) : Option Nat :=
  match profileIds, userIds with
  | [], _ => none
  | _, [] => none
  | id :: idsRest, owner :: usersRest =>
      if id == targetProfileId && owner == targetUserId then some 0
      else
        match findOwnedIndexGo idsRest usersRest targetProfileId targetUserId with
        | some index => some (index + 1)
        | none => none

def findOwnedIndex (profileIds userIds : List (List Nat))
    (targetProfileId targetUserId : List Nat) : Option Nat :=
  findOwnedIndexGo profileIds userIds targetProfileId targetUserId

def removeAt {α : Type} : List α → Nat → List α
  | [], _ => []
  | _ :: rest, 0 => rest
  | value :: rest, index + 1 => value :: removeAt rest index

def profilesForUser (ids owners : List (List Nat))
    (userId : List Nat) : List (List Nat) :=
  (ids.zip owners).filterMap (fun pair =>
    if pair.2 == userId then some pair.1 else none)

structure ProfileDeletionCase where
  profileIds : List (List Nat)
  userIds : List (List Nat)
  targetProfileId : List Nat
  targetUserId : List Nat
  expectedDeletedIndex : Option Nat
  expectedRemainingForUser : List (List Nat)
  expectedOtherPresentId : List Nat

def certifyProfileDeletionCase (c : ProfileDeletionCase) : Bool :=
  let actual := findOwnedIndex c.profileIds c.userIds c.targetProfileId c.targetUserId
  let afterProfileIds :=
    match actual with
    | none => c.profileIds
    | some index => removeAt c.profileIds index
  let afterUserIds :=
    match actual with
    | none => c.userIds
    | some index => removeAt c.userIds index
  let remaining := profilesForUser afterProfileIds afterUserIds c.targetUserId
  actual == c.expectedDeletedIndex &&
    remaining == c.expectedRemainingForUser &&
    afterProfileIds.any (fun id => id == c.expectedOtherPresentId)

-- ============================================================================
-- Exact FIFO valuation, tax, guardrail, and ELSS adapters.
-- ============================================================================

def activeLotList (transactions : List KernelTransaction) : List KernelLot :=
  activeLots (replayLots transactions).1

def fifoInvested (lots : List KernelLot) : Int :=
  lots.foldl (fun total lot =>
    if lot.remainingUnits == 0 then total
    else total + navTimesUnits lot.remainingUnits lot.purchaseNav) 0

def fifoMetrics (transactions : List KernelTransaction) (currentNav : Int) :
    Int × Int × Int × Int × Int :=
  let latest := latestUnitsFromTransactions transactions
  let lots := activeLotList transactions
  let activeUnits := sumLotRemaining lots
  let invested :=
    if latest <= 0 then 0
    else if activeUnits > 0 then fifoInvested lots
    else 0
  let current := if latest <= 0 then 0 else navTimesUnits latest currentNav
  let gain := current - invested
  (latest, invested, current, gain, lots.length)

/-- Fixture case for one FIFO valuation projection. -/
structure FifoMetricsCase where
  transactions : List KernelTransaction
  currentNav : Int
  expectedLatestUnits : Int
  expectedInvested : Int
  expectedCurrent : Int
  expectedTotalGain : Int
  expectedRatioNum : Int
  expectedRatioDen : Int
  expectedLotCount : Nat

def certifyFifoMetricsCase (c : FifoMetricsCase) : Bool :=
  let (latest, invested, current, gain, lotCount) :=
    fifoMetrics c.transactions c.currentNav
  let ratio := absoluteReturnRatio invested current
  latest == c.expectedLatestUnits &&
    invested == c.expectedInvested &&
    current == c.expectedCurrent &&
    gain == c.expectedTotalGain &&
    ratioMatches ratio c.expectedRatioNum c.expectedRatioDen &&
    lotCount == c.expectedLotCount

structure LatestUnitsCase where
  transactions : List KernelTransaction
  expectedLatestUnits : Int

def certifyLatestUnitsCase (c : LatestUnitsCase) : Bool :=
  latestUnitsFromTransactions c.transactions == c.expectedLatestUnits

/-- Fixture case for one consolidated two-folio scheme projection. -/
structure ConsolidationCase where
  transactions1 : List KernelTransaction
  transactions2 : List KernelTransaction
  currentNav : Int
  expectedUnits1 : Int
  expectedInvested1 : Int
  expectedCurrent1 : Int
  expectedLotCount1 : Nat
  expectedUnits2 : Int
  expectedInvested2 : Int
  expectedCurrent2 : Int
  expectedLotCount2 : Nat
  expectedTotalUnits : Int
  expectedTotalInvested : Int
  expectedTotalCurrent : Int
  expectedTotalGain : Int

def certifyConsolidationCase (c : ConsolidationCase) : Bool :=
  let (units1, invested1, current1, _, lots1) :=
    fifoMetrics c.transactions1 c.currentNav
  let (units2, invested2, current2, _, lots2) :=
    fifoMetrics c.transactions2 c.currentNav
  let totalUnits := units1 + units2
  let totalInvested := invested1 + invested2
  let totalCurrent := current1 + current2
  units1 == c.expectedUnits1 && invested1 == c.expectedInvested1 &&
    current1 == c.expectedCurrent1 && lots1 == c.expectedLotCount1 &&
    units2 == c.expectedUnits2 && invested2 == c.expectedInvested2 &&
    current2 == c.expectedCurrent2 && lots2 == c.expectedLotCount2 &&
    totalUnits == c.expectedTotalUnits &&
    totalInvested == c.expectedTotalInvested &&
    totalCurrent == c.expectedTotalCurrent &&
    totalCurrent - totalInvested == c.expectedTotalGain

def safeApply (amount : Int) (rate : Rate) : Int :=
  if h : 0 < rate.den then applyRate amount rate h else 0

def unrealizedTaxProjection (transactions : List KernelTransaction)
    (asOf : CivilDate) (currentNav : Int) (taxSlab : Rate) (isEquity : Bool) :
    Int × Int × Int :=
  let lots := activeLotList transactions
  let latest := latestUnitsFromTransactions transactions
  let invested := if latest <= 0 then 0 else fifoInvested lots
  let current := if latest <= 0 then 0 else navTimesUnits latest currentNav
  let step := fun (state : Int × Int × Int) (lot : KernelLot) =>
    if lot.remainingUnits <= 0 then state
    else
      let deemed := computeDeemedCost lot.purchaseDate asOf lot.remainingUnits
        lot.purchaseNav currentNav none isEquity false
      let currentVal := navTimesUnits lot.remainingUnits currentNav
      let gain := currentVal - deemed.deemedCost
      let taxClass := classify isEquity lot.purchaseDate asOf taxSlab
      match taxClass.taxKind with
      | .Stcg => (state.1 + gain, state.2.1, state.2.2)
      | .Ltcg => (state.1, state.2.1 + gain, state.2.2)
      | .Slab => (state.1, state.2.1, state.2.2 + gain)
  let (uStcg, uLtcg, uSlab) := lots.foldl step (0, 0, 0)
  let setOffResult := setOff uStcg uLtcg uSlab
  let postBudget := CivilDate.leq budget2024Date asOf
  let stcgRate :=
    if isEquity then
      if postBudget then rateEquityStcgPostBudget else rateEquityStcgPreBudget
    else taxSlab
  let ltcgRate :=
    if isEquity then
      if postBudget then rateEquityLtcgPostBudget else rateEquityLtcgPreBudget
    else if postBudget then rateDebtLtcgPostBudget else rateDebtLtcgPreBudget
  let taxBefore :=
    (if setOffResult.stcg > 0 then safeApply setOffResult.stcg stcgRate else 0) +
      (if setOffResult.ltcg > 0 then safeApply setOffResult.ltcg ltcgRate else 0) +
      (if setOffResult.slab > 0 then safeApply setOffResult.slab taxSlab else 0)
  let estimatedTax :=
    if taxBefore <= 0 then 0
    else taxBefore + safeApply taxBefore cessRate
  let postTax := postTaxValue current estimatedTax
  let postRatio := absoluteReturnRatio invested postTax
  (estimatedTax, postTax, postRatio.num * 1_000_000 + postRatio.den)

structure MetricsTaxCase where
  transactions : List KernelTransaction
  asOf : CivilDate
  currentNav : Int
  taxSlab : Rate
  isEquity : Bool
  expectedEstimatedTax : Int
  expectedPostTaxValue : Int
  expectedPostTaxRatioNum : Int
  expectedPostTaxRatioDen : Int

def certifyMetricsTaxCase (c : MetricsTaxCase) : Bool :=
  let lots := activeLotList c.transactions
  let latest := latestUnitsFromTransactions c.transactions
  let invested := if latest <= 0 then 0 else fifoInvested lots
  let (estimatedTax, postTax, _current) := unrealizedTaxProjection c.transactions
    c.asOf c.currentNav c.taxSlab c.isEquity
  let postRatio := absoluteReturnRatio invested postTax
  estimatedTax == c.expectedEstimatedTax &&
    postTax == c.expectedPostTaxValue &&
    ratioMatches postRatio c.expectedPostTaxRatioNum c.expectedPostTaxRatioDen

/-- Cash-flow direction for a transaction in guard checks. -/
inductive GuardDirection where
  | outflow
  | inflow
  | dividendReinvestment
deriving BEq, DecidableEq, Repr

def guardDirectionFlow (amount : Int) : GuardDirection → Int
  | .inflow => intAbs amount
  | .outflow => -intAbs amount
  | .dividendReinvestment => 0

structure GuardCase where
  transactions : List KernelTransaction
  directions : List GuardDirection
  asOf : CivilDate
  currentValue : Int
  expectedHoldingDays : Int
  expectedTotalInvested : Int
  expectedTotalRedeemed : Int
  expectedDecision : XirrGuardDecision

def certifyGuardCase (c : GuardCase) : Bool :=
  let flows := c.transactions.zip c.directions
  let totalInvested : Int := flows.foldl (fun total (tx, direction) =>
    let flow := guardDirectionFlow tx.amount direction
    if flow < 0 then total + (-flow) else total) (0 : Int)
  let baseRedeemed : Int := flows.foldl (fun total (tx, direction) =>
    let flow := guardDirectionFlow tx.amount direction
    if flow > 0 then total + flow else total) (0 : Int)
  let totalRedeemed := if c.currentValue > 0 then baseRedeemed + c.currentValue else baseRedeemed
  let dates := c.transactions.map (fun tx => tx.date)
  let firstDate := dates.foldl (fun (current : Option CivilDate) date =>
    match current with
    | none => some date
    | some existing => some (if CivilDate.leq date existing then date else existing)) none
  let lastTxDate := dates.foldl (fun (current : Option CivilDate) date =>
    match current with
    | none => some date
    | some existing => some (if CivilDate.leq existing date then date else existing)) none
  let lastDate :=
    if c.currentValue > 0 then
      match lastTxDate with
      | none => some c.asOf
      | some existing =>
          some (if CivilDate.leq existing c.asOf then c.asOf else existing)
    else lastTxDate
  match firstDate, lastDate with
  | some first, some last =>
      let days := daysBetween first last
      days == c.expectedHoldingDays &&
        totalInvested == c.expectedTotalInvested &&
        totalRedeemed == c.expectedTotalRedeemed &&
        xirrGuard days totalInvested totalRedeemed == c.expectedDecision
  | _, _ => false

def realizedTaxBuckets (transactions : List KernelTransaction)
    (isEquity : Bool) (taxSlab : Rate) : Int × Int × Int :=
  let depletions := (replayLots transactions).2
  depletions.foldl (fun (stcg, ltcg, slab) depletion =>
    let gainResult := calculateGain isEquity depletion.lotPurchaseDate
      depletion.redemptionDate depletion.units depletion.purchaseNav
      depletion.redemptionNav taxSlab none 0 false
    match gainResult.taxClass.taxKind with
    | .Stcg => (stcg + gainResult.gain, ltcg, slab)
    | .Ltcg => (stcg, ltcg + gainResult.gain, slab)
    | .Slab => (stcg, ltcg, slab + gainResult.gain)) (0, 0, 0)

structure RealizedTaxCase where
  transactions : List KernelTransaction
  isEquity : Bool
  taxSlab : Rate
  expectedTotal : Int
  expectedStcg : Option Int
  expectedLtcg : Option Int
  expectedSlab : Option Int

def optionEqInt (value : Int) (expected : Option Int) : Bool :=
  match expected with
  | none => true
  | some target => value == target

def certifyRealizedTaxCase (c : RealizedTaxCase) : Bool :=
  let (stcg, ltcg, slab) := realizedTaxBuckets c.transactions c.isEquity c.taxSlab
  stcg + ltcg + slab == c.expectedTotal &&
    optionEqInt stcg c.expectedStcg &&
    optionEqInt ltcg c.expectedLtcg &&
    optionEqInt slab c.expectedSlab

structure GainCase where
  isEquity : Bool
  buyDate : CivilDate
  sellDate : CivilDate
  units : Int
  buyNav : Int
  sellNav : Int
  taxSlab : Rate
  grandfatherNav : Option Int
  transferExpenses : Int
  isBonus : Bool
  isAnchor : Bool
  expectedIsGrandfathered : Bool
  expectedGross : Int
  expectedDeemedCost : Int
  expectedGain : Int
  expectedTaxBeforeCess : Int
  expectedCess : Int
  expectedEstimatedTax : Int
  expectedHoldingKind : HoldingKind
  expectedTaxKind : TaxKind
  expectedSection : TaxSectionKind
  expectedTaxRate : Rate

def certifyGainCase (c : GainCase) : Bool :=
  let actualNav := if c.isBonus then 0 else c.buyNav
  let result := calculateGain c.isEquity c.buyDate c.sellDate c.units actualNav
    c.sellNav c.taxSlab c.grandfatherNav c.transferExpenses c.isAnchor
  result.isGrandfathered == c.expectedIsGrandfathered &&
    result.grossConsideration == c.expectedGross &&
    result.deemedCostOfAcquisition == c.expectedDeemedCost &&
    result.gain == c.expectedGain &&
    result.taxBeforeCess == c.expectedTaxBeforeCess &&
    result.cess == c.expectedCess &&
    result.estimatedTax == c.expectedEstimatedTax &&
    result.taxClass.holdingKind == c.expectedHoldingKind &&
    result.taxClass.taxKind == c.expectedTaxKind &&
    result.taxClass.sectionKind == c.expectedSection &&
    rateEquals result.taxRate c.expectedTaxRate

structure ElssCase where
  assetName : List Nat
  transactions : List KernelTransaction
  asOf : CivilDate
  currentNav : Int
  expectedIsElss : Bool
  expectedTotalUnits : Int
  expectedLockedUnits : Int
  expectedUnlockedUnits : Int
  firstSellUnits : Int
  expectedFirstAllowed : Bool
  expectedFirstEstimatedValue : Int
  secondSellUnits : Int
  expectedSecondAllowed : Bool

def elssLockedUnits (transactions : List KernelTransaction) (asOf : CivilDate) : Int :=
  (activeLotList transactions).foldl (fun total lot =>
    if lot.remainingUnits > 0 && isLotLocked lot.purchaseDate asOf then
      total + lot.remainingUnits
    else total) 0

def certifyElssCase (c : ElssCase) : Bool :=
  let isElss := isElssName c.assetName
  let total := latestUnitsFromTransactions c.transactions
  let locked := elssLockedUnits c.transactions c.asOf
  let unlocked := total - locked
  let allowedFor (request : Int) : Bool :=
    if request <= 0 then false
    else if request > total then false
    else if isElss && request > unlocked then false
    else true
  let firstAllowed := allowedFor c.firstSellUnits
  let secondAllowed := allowedFor c.secondSellUnits
  let firstValue := if firstAllowed then navTimesUnits c.firstSellUnits c.currentNav else 0
  isElss == c.expectedIsElss &&
    total == c.expectedTotalUnits &&
    locked == c.expectedLockedUnits &&
    unlocked == c.expectedUnlockedUnits &&
    firstAllowed == c.expectedFirstAllowed &&
    firstValue == c.expectedFirstEstimatedValue &&
    secondAllowed == c.expectedSecondAllowed

def certifyLotLockDecision (purchaseDate asOf : CivilDate) (expected : Bool) : Bool :=
  isLotLocked purchaseDate asOf == expected

/-- A resolved deletion index is always within the profile list, so the
cascading delete can never remove an unrelated profile. -/
theorem findOwnedIndexGo_lt_length (profileIds userIds : List (List Nat))
    (targetProfileId targetUserId : List Nat) :
    ∀ index, findOwnedIndexGo profileIds userIds targetProfileId targetUserId = some index →
      index < profileIds.length := by
  induction profileIds generalizing userIds with
  | nil =>
      intro index h
      simp [findOwnedIndexGo] at h
  | cons id rest ih =>
      intro index h
      cases userIds with
      | nil => simp [findOwnedIndexGo] at h
      | cons owner users =>
          simp only [findOwnedIndexGo] at h
          split at h
          · have hindex : index = 0 := by cases h; rfl
            subst hindex
            simp
          · split at h
            · rename_i inner innerH
              have hindex : index = inner + 1 := by cases h; rfl
              subst hindex
              have hbound := ih users inner innerH
              simp only [List.length_cons]
              omega
            · simp at h

/-- Bounds corollary for the deletion-index resolver. -/
theorem findOwnedIndex_lt_length (profileIds userIds : List (List Nat))
    (targetProfileId targetUserId : List Nat) (index : Nat)
    (h : findOwnedIndex profileIds userIds targetProfileId targetUserId = some index) :
    index < profileIds.length :=
  findOwnedIndexGo_lt_length profileIds userIds targetProfileId targetUserId index h

end PortfolioSpec.CrossDomain
