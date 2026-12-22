# Lean 4 & Kani Scenario Verification Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give every one of the 102 named domain scenarios in `backend-rs` a Lean 4 proof/specification certificate and a Kani bounded verification harness, backed by production exact-arithmetic kernels, and enforce both in the local build and CI.

**Architecture:** Add a pure `portfolio-exact` crate containing the production integer/rational kernels used by `portfolio-core`/`portfolio-worker`; a Mathlib-free Lean project (`backend-rs/formal/lean`) that mirrors those kernels and certifies every scenario; a `portfolio-formal` crate holding `#[cfg(kani)]` harnesses that verify the production kernels on shared scenario fixtures and bounded symbolic properties. A manifest + generator + completeness gate keeps Lean, Kani, and the existing test suites aligned. `verify.sh` and a dedicated CI job run the formal layer.

**Tech Stack:** Rust (Edition 2024, workspace crates `portfolio-exact`, `portfolio-formal`), Lean 4 `v4.37.1` + Lake (no Mathlib), Kani `0.68.0` (CBMC), Python 3 (`scripts/formal/`), Bash, GitHub Actions.

**Spec:** [`docs/superpowers/specs/2026-12-21-lean-kani-scenario-verification-design.md`](file:///Users/shaleensharma/.local/share/opencode/worktree/624377/swift-knight/docs/superpowers/specs/2026-12-21-lean-kani-scenario-verification-design.md)

## Global Constraints

- **Invariant Oracle Law:** Never edit expected values in `proptests.rs`, `tax_oracle_test.rs`, `fixtures/golden_tax_vectors.json`, or parity fixtures to satisfy Lean/Kani. Existing assertions and tolerances (Units $\Delta \le 0.0001$, Money $\Delta \le ₹0.01$, Returns/XIRR $\Delta \le 10^{-6}$) stay unchanged.
- **Zero-I/O domain:** `portfolio-exact` and `portfolio-core` stay synchronous and Zero-I/O with `#![forbid(unsafe_code)]`. No `rust_decimal`, `chrono`, `serde`, network, database, async, filesystem, or environment access in `portfolio-exact` (except where a test verifies adapter conversion outside the crate).
- **Zero PII / synthetic data only:** All fixtures use synthetic identities (`ABCDE1234F`, `ALPAC1001A`, `Aarav Sharma`, etc.). Run `python3 scripts/check-privacy-and-pii.py`.
- **Domain kernel bounds are explicit:** Kernel functions use checked `i128` arithmetic with documented bounds; wrappers fall back to the existing decimal path only when conversion/checked arithmetic is out of domain. Do not silently change results for in-domain values.
- **No forbidden Lean shortcuts:** No `sorry`, `admit`, `native_decide`, or custom axioms in formal Lean code. Generated certificates use kernel-checked `decide`/`rfl` proofs.
- **Kani never runs decimal arithmetic:** Harnesses must not reach `rust_decimal`, `chrono`, `serde`, or formatting/allocating code. Any harness pulling them in is a blocking performance bug.
- **Workspace lints:** New Rust crates use `[lints] workspace = true`, `#![forbid(unsafe_code)]`, public `///` docs, and zero `unwrap_used`/`panic` in non-test code.
- **Pinned tools:** Lean `leanprover/lean4:v4.37.1`, Kani `0.68.0`.
- **Generated code is committed:** `--check` must pass in local verification and CI; never hand-edit generated Lean or Kani scenario files.
- **Uncommitted scope discipline:** Implement only what the task and spec require; keep existing public APIs/signatures stable.

## Review Focus

1. **Decimal adapter / kernel drift:** values/rounding at `Money`, `Units`, `Nav`, tax-rate, leap-day, negative-zero, and out-of-domain fallback boundaries; expect wrapper and kernel to agree with existing tests on all in-domain and fallback paths.
2. **Kani budget regression:** a harness accidentally touching `rust_decimal`/`chrono`/formatting or an unbounded loop; expect the full Kani suite to finish within the CI job budget and every scenario harness in seconds.
3. **Registry and generated drift:** a new test/fixture scenario in a registered suite without a manifest entry, duplicate/orphan IDs, or stale generated Lean/Rust files; expect the coverage gate and `--check` to fail with the exact missing ID.
4. **Proof soundness:** any `sorry`/`admit`/`native_decide`/custom axiom, or a Lean theorem that only restates an implementation bug; expect `--wfail`, static scan, `leanchecker`, and CI `axiom-audit` to reject it.
5. **Overclaiming solver/string obligations:** XIRR or catalog/serialization scenarios being marked as exact solver/string proofs; expect manifest obligations to be `guardrail`/selected numeric projection where appropriate and existing tolerance tests to remain authoritative.

---

### Task 1: Pinned Tooling, `portfolio-exact` Arithmetic, and Lean/Kani Smoke Slice

**Files:**
- Modify: `backend-rs/Cargo.toml`
- Modify: `backend-rs/deny.toml`
- Create: `backend-rs/crates/portfolio-exact/Cargo.toml`
- Create: `backend-rs/crates/portfolio-exact/src/lib.rs`
- Create: `backend-rs/crates/portfolio-exact/src/arithmetic.rs`
- Create: `backend-rs/crates/portfolio-exact/tests/arithmetic_test.rs`
- Create: `backend-rs/crates/portfolio-formal/Cargo.toml`
- Create: `backend-rs/crates/portfolio-formal/src/lib.rs`
- Create: `backend-rs/crates/portfolio-formal/src/arithmetic_harness.rs`
- Create: `backend-rs/formal/lean/lean-toolchain`
- Create: `backend-rs/formal/lean/lakefile.toml`
- Create: `backend-rs/formal/lean/PortfolioSpec.lean`
- Create: `backend-rs/formal/lean/PortfolioSpec/Arithmetic.lean`

**Interfaces:**
- Consumes: existing workspace lint/edition setup in `backend-rs/Cargo.toml`; Lean `v4.37.1`/Kani `0.68.0` installed locally.
- Produces:
  - `portfolio_exact::arithmetic::{Paise, Units4, Nav4, Rate, KernelError, round_div_nearest_even, nav_times_units, apply_rate}`
  - `PortfolioSpec.roundDivEven`, `PortfolioSpec.navTimesUnits`, `PortfolioSpec.applyRate`
  - Kani harnesses `kani_arithmetic_rounding`, `kani_arithmetic_money`

- [ ] **Step 1: Add the new workspace members and `cfg(kani)` check-cfg**

In `backend-rs/Cargo.toml`:
- Add `"crates/portfolio-exact"`, `"crates/portfolio-formal"` to `members`.
- Extend `unexpected_cfgs`: `check-cfg = ['cfg(tarpaulin_include)', 'cfg(kani)', 'cfg(kani_host)']`.
- In `backend-rs/deny.toml`, add `[[licenses.clarify]]` entries for `portfolio-exact` and `portfolio-formal` with `expression = "ISC"` if `cargo deny check` requests them.

- [ ] **Step 2: Write failing arithmetic tests**

Create `backend-rs/crates/portfolio-exact/tests/arithmetic_test.rs` with at least:
```rust
#![allow(clippy::unwrap_used)]
use portfolio_exact::arithmetic::{
    Rate, apply_rate, nav_times_units, round_div_nearest_even,
};

#[test]
fn round_div_nearest_even_uses_bankers_rounding() {
    assert_eq!(round_div_nearest_even(5, 2).unwrap(), 2);
    assert_eq!(round_div_nearest_even(7, 2).unwrap(), 4);
    assert_eq!(round_div_nearest_even(-5, 2).unwrap(), -2);
    assert_eq!(round_div_nearest_even(-7, 2).unwrap(), -4);
    assert_eq!(round_div_nearest_even(15, 10).unwrap(), 2);
    assert_eq!(round_div_nearest_even(25, 10).unwrap(), 2);
}

#[test]
fn nav_units_and_rate_match_decimal_scale() {
    assert_eq!(nav_times_units(1_000_000, 1_000_000).unwrap(), 1_000_000);
    let rate = Rate { numerator: 125, denominator: 1_000 };
    assert_eq!(apply_rate(1_000_000, rate).unwrap(), 125_000);
}
```
Also assert `Err(KernelError::DivisionByZero)` for denominator `0` and `Err(KernelError::Overflow)` where checked arithmetic overflows.

- [ ] **Step 3: Run tests and verify they fail before implementation**

Run: `(cd backend-rs && cargo test -p portfolio-exact)`
Expected: compile failure because the crate/API does not exist yet.

- [ ] **Step 4: Implement `portfolio-exact::arithmetic`**

Implement with `#![forbid(unsafe_code)]` and doc comments:
```rust
pub type Paise = i128;
pub type Units4 = i128;
pub type Nav4 = i128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rate { pub numerator: i128, pub denominator: i128 }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelError { DivisionByZero, Overflow, OutOfDomain }

pub fn round_div_nearest_even(numerator: i128, denominator: i128) -> Result<i128, KernelError>;
pub fn nav_times_units(units: Units4, nav: Nav4) -> Result<Paise, KernelError>;
pub fn apply_rate(amount: Paise, rate: Rate) -> Result<Paise, KernelError>;
```
Rules:
- denominator must be positive; otherwise `DivisionByZero`/`OutOfDomain`.
- use checked arithmetic everywhere; overflow returns `Err(KernelError::Overflow)`.
- choose the nearest integer; on exact half choose the even quotient, preserving symmetry for negative numerators.
- `nav_times_units` = `round_div_nearest_even(units * nav, 1_000_000)`.
- `apply_rate` = `round_div_nearest_even(amount * rate.numerator, rate.denominator)`.

- [ ] **Step 5: Run Rust tests**

Run: `(cd backend-rs && cargo test -p portfolio-exact)`
Expected: PASS.

- [ ] **Step 6: Add Kani smoke harnesses**

Create `backend-rs/crates/portfolio-formal/Cargo.toml` with workspace lints and dependency `portfolio-exact`, and `src/lib.rs` with only `#[cfg(kani)]` modules. Implement `src/arithmetic_harness.rs`:
```rust
#![cfg(kani)]
use portfolio_exact::arithmetic::{Rate, apply_rate, nav_times_units, round_div_nearest_even};

#[kani::proof]
fn kani_arithmetic_rounding() {
    let num: i16 = kani::any();
    let den: i16 = kani::any();
    kani::assume(den > 0 && den <= 100);
    let _ = round_div_nearest_even(i128::from(num), i128::from(den));
    // Concrete tie cases are checked here; universal error bound lives in Lean.
    assert_eq!(round_div_nearest_even(5, 2).unwrap(), 2);
    assert_eq!(round_div_nearest_even(7, 2).unwrap(), 4);
}

#[kani::proof]
fn kani_arithmetic_money() {
    let units: i16 = kani::any();
    let nav: i16 = kani::any();
    kani::assume(units >= 0 && units <= 1_000);
    kani::assume(nav >= 0 && nav <= 1_000);
    let _ = nav_times_units(i128::from(units), i128::from(nav));
    let _ = apply_rate(1_000_000, Rate { numerator: 125, denominator: 1_000 });
}
```
Use `kani::proof` harnesses without `unwrap` where Kani's `unwrap` panic check would be unnecessary; use `assert!(fn(...).is_ok())` instead of unwrap in the actual implementation if lints/deny complain.

- [ ] **Step 7: Create the Lean package and arithmetic specification**

- `lean-toolchain`: `leanprover/lean4:v4.37.1`
- `lakefile.toml`:
  ```toml
  name = "portfolio_spec"
  defaultTargets = ["PortfolioSpec"]
  [[lean_lib]]
  name = "PortfolioSpec"
  ```
- `PortfolioSpec.lean`: `import PortfolioSpec.Arithmetic`
- `PortfolioSpec/Arithmetic.lean`:
  ```lean
  namespace PortfolioSpec

  structure Rate where
    num : Int
    den : Int

  def roundDivEven (num den : Int) (_h : 0 < den) : Int :=
    -- exact round-half-to-even implementation
    ...

  def navTimesUnits (units nav : Int) : Int :=
    roundDivEven (units * nav) 1_000_000 (by decide)

  def applyRate (amount : Int) (rate : Rate) (h : 0 < rate.den) : Int :=
    roundDivEven (amount * rate.num) rate.den h

  theorem roundDivEven_error_le_half (num den : Int) (h : 0 < den) :
      |num - den * roundDivEven num den h| * 2 ≤ den := by
    ...

  -- #guard checks for 5/2=2, 7/2=4, -5/2=-2, -7/2=-4, 25/10=2
  ```
  Implement sufficiently without `sorry`; if `omega`/`simp` need helper lemmas, add them in the same file.

- [ ] **Step 8: Run Lean and Kani smoke checks**

Run:
```bash
(cd backend-rs/formal/lean && lake build --wfail && lake env leanchecker)
(cd backend-rs && cargo kani --package portfolio-formal --harness kani_arithmetic --output-format terse)
```
Expected: Lean builds with no warnings/axioms; Kani reports both harnesses `VERIFICATION:- SUCCESSFUL` quickly (seconds, not minutes).

- [ ] **Step 9: Commit**

```bash
git add backend-rs/Cargo.toml backend-rs/deny.toml backend-rs/crates/portfolio-exact backend-rs/crates/portfolio-formal backend-rs/formal/lean
git commit -m "feat(verification): add pinned Lean/Kani setup and exact arithmetic kernels"
```

---

### Task 2: Scenario Manifest, Generator, Coverage Gate, and Tax Classification/Grandfathering

**Files:**
- Create: `backend-rs/formal/scenarios/manifest.json`
- Create: `scripts/formal/generate_formal_cases.py`
- Create: `scripts/formal/check_formal_scenario_registry.py`
- Create: `backend-rs/formal/lean/PortfolioSpec/Dates.lean`
- Create: `backend-rs/formal/lean/PortfolioSpec/Tax/Classification.lean`
- Create: `backend-rs/formal/lean/PortfolioSpec/Tax/Grandfathering.lean`
- Create: `backend-rs/formal/lean/PortfolioSpec/Generated/Scenarios.lean` (generated)
- Create: `backend-rs/crates/portfolio-exact/src/date.rs`
- Create: `backend-rs/crates/portfolio-exact/src/tax/mod.rs`
- Create: `backend-rs/crates/portfolio-exact/src/tax/classification.rs`
- Create: `backend-rs/crates/portfolio-exact/src/tax/grandfathering.rs`
- Create: `backend-rs/crates/portfolio-formal/src/generated_scenarios.rs` (generated)
- Create: `backend-rs/crates/portfolio-formal/src/scenarios/mod.rs`
- Create: `backend-rs/crates/portfolio-formal/src/scenarios/tax.rs`
- Modify: `backend-rs/crates/portfolio-formal/Cargo.toml`
- Modify: `backend-rs/crates/portfolio-formal/src/lib.rs`
- Modify: `backend-rs/crates/portfolio-exact/src/lib.rs`
- Modify: `backend-rs/formal/lean/PortfolioSpec.lean`
- Modify: `backend-rs/crates/portfolio-core/Cargo.toml`
- Modify: `backend-rs/crates/portfolio-core/src/tax/classification.rs`
- Modify: `backend-rs/crates/portfolio-core/src/tax/grandfathering.rs`
- Modify: `backend-rs/crates/portfolio-core/src/tax/mod.rs`
- Modify: `backend-rs/crates/portfolio-core/tests/architecture_invariants_test.rs`

**Interfaces:**
- Consumes: `portfolio_exact::arithmetic` from Task 1; existing golden vectors `grandfathering_vectors` (10) and `classification_vectors` (11).
- Produces:
  - manifest schema and generator/coverage gate;
  - `portfolio_exact::date::{CivilDate, add_months, days_between, financial_year_start_year, cost_inflation_index, advance_tax_quarter}`;
  - `portfolio_exact::tax::{HoldingKind, TaxKind, TaxSectionKind, TaxClass, classify, DeemedCost, GainResult, compute_deemed_cost, calculate_gain_with_expenses}`;
  - generated Lean theorems and Kani harnesses for 21 golden scenarios.

- [ ] **Step 1: Define manifest schema and inventory parser**

Add `portfolio-core = { path = "../portfolio-core" }` to `portfolio-formal/Cargo.toml` (it is used for pure classifier/catalog adapters; harnesses must never execute its decimal paths). Add `#[cfg(kani)] mod scenarios;` to `portfolio-formal/src/lib.rs`, add `pub mod date; pub mod tax;` to `portfolio-exact/src/lib.rs`, and import `PortfolioSpec.Generated.Scenarios` from `PortfolioSpec.lean`.

Create `backend-rs/formal/scenarios/manifest.json` with `version: 1`, `inventory` entries for:
- `backend-rs/crates/portfolio-core/tests/fixtures/golden_tax_vectors.json` collections `grandfathering_vectors`, `classification_vectors`, prefix `golden`.
- 21 `scenarios` entries, one per vector, with `id`, `domain` (`tax.grandfathering` or `tax.classification`), `obligation: "exact_value"`, and `source` pointing to the fixture path/collection/id.

Make `check_formal_scenario_registry.py`:
- accept `--manifest`, `--self-test`;
- parse fixture arrays and Rust test files (regex for `#[test]` functions) into native IDs;
- derive expected registry IDs as `<prefix>.<native_id>`;
- fail on missing, orphan, duplicate IDs, and duplicate sources;
- verify deterministic symbols:
  - `sanitize(id) = re.sub(r'[^A-Za-z0-9]', '_', id)`
  - Kani harness `scenario_<sanitize>`, Lean theorem `scenario_<sanitize>`;
- verify generated files contain each symbol; require `--check` to call `generate_formal_cases.py --check`;
- `--self-test` creates temporary manifests with a missing scenario and duplicate source and expects non-zero exits.

- [ ] **Step 2: Implement generator with template registry**

Create `scripts/formal/generate_formal_cases.py`:
- CLI: `--manifest PATH` (default `backend-rs/formal/scenarios/manifest.json`), `--check`.
- Load manifest + source fixtures.
- Dispatch by `domain` to templates:
  - `tax.grandfathering`:
    - Lean: emit `certifyGrandfatheringCase` call with fixture values and `theorem scenario_<sanitize> : ... = true := by decide`.
    - Rust: emit `#[kani::proof] fn scenario_<sanitize>() { portfolio_formal::scenarios::tax::check_grandfathering_case(...); }` with literal case arguments.
  - `tax.classification`: same pattern with `certifyClassificationCase` / `check_classification_case`.
- Emit headers `-- GENERATED FILE - DO NOT EDIT` / `// @generated`.
- `--check` writes to temp and compares exact text to committed files.

- [ ] **Step 3: Add failing classification/grandfathering kernel tests**

Add unit tests in `portfolio-exact` covering:
- leap-day anniversary: buy `2016-02-29` + 12 months = `2017-02-28`; equity long-term at exactly anniversary; debt pre/post Budget threshold;
- Budget 2024 cutoff day before/on `2024-07-23`;
- Section 50AA cutoff purchase `2023-04-01`;
- all four golden grandfathering branches (sell > FMV > buy; buy < sell < FMV loss limitation; sell < buy < FMV; buy > FMV > sell);
- tax + 4% cess rounding cases.

Run: `(cd backend-rs && cargo test -p portfolio-exact)`
Expected: fail until modules are implemented.

- [ ] **Step 4: Implement `portfolio-exact::date` and tax classification/grandfathering kernels**

Implement:
- `CivilDate { year: i32, month: u8, day: u8 }` with `add_months` matching `chrono::Months` day clamping and `days_between` using a documented civil-date day-count algorithm.
- `classify(is_equity: bool, buy_date: CivilDate, sell_date: CivilDate, slab: Rate) -> Result<TaxClass, KernelError>` where `TaxClass` contains holding kind, tax kind, section kind, rate, holding_days.
- `compute_deemed_cost(...) -> Result<DeemedCost, KernelError>` with numeric `deemed_cost`, `is_grandfathered`, `fmv_nav`, `total_fmv` (no `String`).
- `calculate_gain_with_expenses(...) -> Result<GainResult, KernelError>` with `gross_consideration`, `deemed_cost_of_acquisition`, `gain`, `tax_before_cess`, `cess`, `estimated_tax`, `tax_rate`, `tax_class`, `is_grandfathered`.
- All operations use `portfolio_exact::arithmetic` checked helpers.

Run: `(cd backend-rs && cargo test -p portfolio-exact)`
Expected: PASS.

- [ ] **Step 5: Implement matching Lean date/classification/grandfathering modules**

- `Dates.lean`: `CivilDate`, `addMonths`, `daysBetween`, `financialYearStartYear`, `costInflationIndex`, `advanceTaxQuarter`; prove leap-year/anniversary and threshold lemmas needed by tax modules.
- `Tax/Classification.lean`: `HoldingKind`, `TaxKind`, `TaxSectionKind`, `TaxClass`, `classify`, `certifyClassificationCase`.
- `Tax/Grandfathering.lean`: `DeemedCost`, `GainResult`, `computeDeemedCost`, `calculateGain`, `certifyGrandfatheringCase`; prove:
  - `deemedCost ≥ actualCost`,
  - `gain ≤ grossConsideration − actualCost`,
  - loss-limitation branch yields zero gain,
  - positive tax + 4% cess formulas and zero tax on non-positive gain.
- Add `#guard` examples for each golden case before wiring generated cases.

Run: `(cd backend-rs/formal/lean && lake build --wfail)`
Expected: PASS with no `sorry`/`native_decide`.

- [ ] **Step 6: Wire production wrappers to kernels**

Modify `portfolio-core`:
- Add `portfolio-exact = { path = "../portfolio-exact" }` to `Cargo.toml`.
- Add internal conversion helpers (e.g. in `tax/mod.rs` or a private `exact_adapter` module):
  - `money_to_paise`, `units_to_units4`, `nav_to_nav4`, `decimal_to_rate`, and reverse mappings;
  - return `Option` on out-of-domain/overflow so wrapper keeps legacy path.
- `TaxClassification::classify`: delegate numeric decisions to `portfolio_exact::tax::classify`; keep existing enum/struct return types exactly.
- `compute_deemed_cost`: keep signature and `String` status outputs; compute numeric fields via `portfolio_exact::tax::compute_deemed_cost` and map `is_grandfathered`; use legacy path only when conversion/kernel returns out of domain.
- `calculate_gain_with_expenses`: compute gain/tax/cess numeric fields via kernel; keep `RealizedGain` construction/string formatting in wrapper.
- Preserve existing `#![deny(clippy::...)]` and no new `unwrap_used`.

- [ ] **Step 7: Extend architecture invariant tests**

In `architecture_invariants_test.rs` add a test that:
- reads `portfolio-exact/Cargo.toml`;
- asserts no dependencies on `rust_decimal`, `chrono`, `serde`, `sqlx`, `tokio`, `reqwest`, `redis`, `axum`;
- asserts `#![forbid(unsafe_code)]` in `portfolio-exact/src/lib.rs`;
- asserts `portfolio-formal` harness modules are `cfg(kani)`-gated.

- [ ] **Step 8: Generate cases and implement Kani adapters**

Create `portfolio-formal/src/scenarios/tax.rs`:
```rust
#![cfg(kani)]
pub fn check_grandfathering_case(...);
pub fn check_classification_case(...);
```
Each adapter builds `portfolio_exact::tax` inputs from literals, asserts expected fixture values, and includes `#[kani::unwind]` annotations if needed. Generate files and run:
```bash
python3 scripts/formal/generate_formal_cases.py
python3 scripts/formal/generate_formal_cases.py --check
python3 scripts/formal/check_formal_scenario_registry.py --self-test
python3 scripts/formal/check_formal_scenario_registry.py
(cd backend-rs/formal/lean && lake build --wfail && lake env leanchecker)
(cd backend-rs && cargo kani --package portfolio-formal --harness scenario_golden_ --output-format terse)
```
Expected: 21/21 golden scenarios registered; Lean builds; all generated Kani harnesses verify quickly.

- [ ] **Step 9: Run existing oracle tests and commit**

Run:
```bash
(cd backend-rs && cargo test -p portfolio-core --test tax_oracle_test --test mock_portfolios --test tax_compliance_test)
(cd backend-rs && cargo test -p portfolio-exact)
```
Expected: all existing assertions unchanged and PASS.
```bash
git add backend-rs/formal backend-rs/crates/portfolio-exact backend-rs/crates/portfolio-formal backend-rs/crates/portfolio-core scripts/formal
git commit -m "feat(verification): add scenario registry and tax classification/grandfathering proofs"
```

---

### Task 3: Tax Losses, Advance Tax, ITR Invariants, Exit Load, ELSS, Harvesting, and Reports

**Files:**
- Create: `backend-rs/formal/scenarios/tax_compliance/` fixtures as needed
- Create: `backend-rs/formal/lean/PortfolioSpec/Tax/LossSetOff.lean`
- Create: `backend-rs/formal/lean/PortfolioSpec/Tax/AdvanceTax.lean`
- Create: `backend-rs/formal/lean/PortfolioSpec/Tax/Rules.lean`
- Create: `backend-rs/crates/portfolio-exact/src/tax/loss_setoff.rs`
- Create: `backend-rs/crates/portfolio-exact/src/tax/advance.rs`
- Create: `backend-rs/crates/portfolio-exact/src/tax/rules.rs`
- Create: `backend-rs/crates/portfolio-exact/src/tax/itr.rs`
- Create: `backend-rs/crates/portfolio-formal/src/scenarios/tax_rules.rs`
- Modify: `backend-rs/crates/portfolio-exact/src/lib.rs`
- Modify: `backend-rs/crates/portfolio-formal/src/scenarios/mod.rs`
- Modify: `backend-rs/formal/scenarios/manifest.json`
- Modify: `scripts/formal/generate_formal_cases.py`
- Modify: `backend-rs/crates/portfolio-core/src/tax/mod.rs`
- Modify: `backend-rs/crates/portfolio-core/src/tax/rules.rs`
- Modify: `backend-rs/crates/portfolio-core/src/tax/harvesting.rs`
- Modify: `backend-rs/crates/portfolio-core/src/tax/grandfathering.rs` (if gain path needs rules)
- Modify: `backend-rs/crates/portfolio-core/src/tax/classification.rs` (if date helpers move)
- Modify: `backend-rs/crates/portfolio-core/tests/tax_compliance_test.rs` only to load extracted fixture data if extraction is used; keep every assertion value unchanged

**Interfaces:**
- Consumes: Task 1 arithmetic/date kernels; Task 2 manifest/generator/tax gain kernel.
- Produces:
  - `portfolio_exact::tax::apply_capital_loss_set_off_with_slab(stcg, ltcg, slab) -> Result<(Paise, Paise, Paise), KernelError>`;
  - advance-tax table aggregation and ITR invariant predicates (using the quarter helper from Task 2);
  - exit-load/ELSS/harvesting/sell-simulation numeric kernels;
  - Lean `PortfolioSpec.Tax.LossSetOff`, `AdvanceTax`, `Rules` modules and certificates;
  - 32 more registered scenarios (12 golden + 19 compliance + 1 exhaustive tax).

- [ ] **Step 1: Add inventory groups and manifest entries**

Extend manifest `inventory` with:
- golden collections `loss_set_off_vectors` and `advance_tax_vectors`;
- `rust_tests` for `tax_compliance_test.rs` covering all 21 scenarios **except** `test_performance_metrics_post_tax_parity` and `test_closed_position_calculates_realized_xirr` (Task 5 owns those two);
- `rust_tests` selector for `exhaustive_coverage_test.rs::test_tax_setoff_and_fy_helpers`.

Add all 32 manifest entries with correct domains and obligations (`exact_value`; use `guardrail` only if a scenario is explicitly guard-based). Extract inline test inputs/expected values into canonical JSON fixtures and update `tax_compliance_test.rs`/`exhaustive_coverage_test.rs` to read the same fixtures while preserving assertions verbatim.

- [ ] **Step 2: Write failing kernel tests**

Add `portfolio-exact` tests for:
- golden `loss_set_off_vectors` (all 6): LTCL only offsets LTCG, STCL waterfall slab→STCG→LTCG, all losses, all gains;
- golden `advance_tax_vectors` (all 6): quarter boundaries including Q2a/Q2b split at 23-Jul-2024 and fiscal-year wrap;
- ITR invariant predicates: negative exemption, over-limit Section 112A exemption, negative taxable gain, quarterly mismatch;
- ELSS leap-day expiry, locked/unlocked units, harvest cap not exceeding remaining exemption, exit-load tiers (liquid/arbitrage/equity/debt/metadata), withdrawal simulation tax + exit load;
- table F totals/section totals numeric sums.

Run: `(cd backend-rs && cargo test -p portfolio-exact)`
Expected: compile/test failure before implementation.

- [ ] **Step 3: Implement exact tax kernels**

Implement modules with checked arithmetic and no strings/allocations in numeric paths:
- `loss_setoff.rs`: `apply_capital_loss_set_off_with_slab(stcg, ltcg, slab) -> Result<(Paise, Paise, Paise), KernelError>`.
- `advance.rs`: `advance_tax_quarter(CivilDate)`, `table_f_quarter_totals(&[GainPoint])`, `annual_aggregate`.
- `itr.rs`: numeric invariant predicates returning booleans/enums (e.g. `ItrInvariantErrorKind`).
- `rules.rs`: `elss_lock_in_expiry`, `is_lot_locked`, `exit_load_rate`, `harvest_cap`, `simulate_sell_numeric`.
- Wire production wrappers in `tax/mod.rs`, `tax/rules.rs`, `tax/harvesting.rs`, and `tax/grandfathering.rs` to use kernels when in domain. Keep CSV/string formatting and existing signatures in wrappers.

Run: `(cd backend-rs && cargo test -p portfolio-exact && cargo test -p portfolio-core --test tax_compliance_test --test tax_oracle_test)`
Expected: PASS.

- [ ] **Step 4: Implement Lean specifications and invariant theorems**

Add:
- `Tax/LossSetOff.lean`: `setOff`, proofs of non-negative outputs, no gain creation, LTCL-only-LTCG, STCL waterfall; `certifyLossSetOffCase`.
- `Tax/AdvanceTax.lean`: quarter partition/disjointness/boundary model, table F sum = annual total, ITR invariant predicates; `certifyAdvanceTaxCase`, `certifyItrCase`, `certifyReportTotalsCase`.
- `Tax/Rules.lean`: `exitLoad`, `elssLockIn`, `harvestCap`, `simulateSell`; non-negativity/tier/cap theorems; `certifyRulesCase`.
- Ensure no `native_decide`; use `decide` for concrete fixtures and `omega`/`simp` for arithmetic lemmas.

Run: `(cd backend-rs/formal/lean && lake build --wfail)`
Expected: PASS.

- [ ] **Step 5: Add generator templates and adapters**

Extend `generate_formal_cases.py` with templates for:
- `tax.loss_set_off` → `certifyLossSetOffCase` / `check_loss_set_off_case`;
- `tax.advance_tax` → `certifyAdvanceTaxCase` / `check_advance_tax_case`;
- `tax.itr` → `certifyItrCase` / `check_itr_case`;
- `tax.rules` → `certifyRulesCase` / `check_rules_case`.
Implement adapters in `portfolio-formal/src/scenarios/tax_rules.rs`. For scenarios whose existing test asserts serialized strings/CSV, the formal certificate covers the numeric projection explicitly listed in the manifest entry; leaving string formatting to existing tests.

Run:
```bash
python3 scripts/formal/generate_formal_cases.py
python3 scripts/formal/generate_formal_cases.py --check
python3 scripts/formal/check_formal_scenario_registry.py
(cd backend-rs/formal/lean && lake build --wfail && lake env leanchecker)
(cd backend-rs && cargo kani --package portfolio-formal --harness scenario_compliance_ --output-format terse)
(cd backend-rs && cargo kani --package portfolio-formal --harness scenario_golden_lso_ --output-format terse)
(cd backend-rs && cargo kani --package portfolio-formal --harness scenario_golden_at_ --output-format terse)
```
Expected: 53/102 total scenarios registered at this point; all harnesses pass.

- [ ] **Step 6: Commit**

```bash
git add backend-rs/formal backend-rs/crates/portfolio-exact backend-rs/crates/portfolio-formal backend-rs/crates/portfolio-core scripts/formal
git commit -m "feat(verification): prove tax set-off, advance tax, ITR, ELSS, and exit-load scenarios"
```

---

### Task 4: Holdings, FIFO, Consolidation, Family Registry, and Lifecycle Kernels

**Files:**
- Create: `backend-rs/formal/scenarios/holdings.json`
- Create: `backend-rs/formal/lean/PortfolioSpec/Fifo.lean`
- Create: `backend-rs/crates/portfolio-exact/src/fifo.rs`
- Create: `backend-rs/crates/portfolio-formal/src/scenarios/holdings.rs`
- Modify: `backend-rs/crates/portfolio-formal/src/scenarios/mod.rs`
- Modify: `backend-rs/formal/scenarios/manifest.json`
- Modify: `scripts/formal/generate_formal_cases.py`
- Modify: `backend-rs/crates/portfolio-exact/src/lib.rs`
- Modify: `backend-rs/crates/portfolio-core/src/holdings/lot.rs`
- Modify: `backend-rs/crates/portfolio-core/src/holdings/registry.rs`
- Modify: `backend-rs/crates/portfolio-core/src/holdings/mod.rs`
- Modify: `backend-rs/crates/portfolio-core/tests/auditor_defensive_test.rs` (fixture loading only if extracted; preserve assertions)
- Modify: `backend-rs/crates/portfolio-core/tests/architecture_invariants_test.rs`

**Interfaces:**
- Consumes: Task 1 arithmetic + date kernels; Task 2 registry/generator.
- Produces:
  - `portfolio_exact::fifo::{KernelTxKind, KernelTransaction, KernelLot, KernelDepletion, FifoSummary, deplete_units, replay_lots_in_place}`;
  - Lean `PortfolioSpec.Fifo` (`deplete`, `replayLots`) with conservation/order theorems;
  - 4 defensive scenarios registered: `defensive.get_latest_units_fractional_dust_does_not_resurrect_earlier_balance`, `defensive.get_latest_units_falls_back_to_fifo_when_balances_are_zero`, `defensive.get_latest_units_with_zeroed_intermediate_balances`, `defensive.reversal_lots_purchase_and_redemption`.

- [ ] **Step 1: Add inventory entries and failing kernel/harness tests**

Register the 4 defensive holdings scenarios in the manifest (inventory `rust_tests` selector for `auditor_defensive_test.rs` with exact test-name filters). Add failing exact-kernel tests for:
- `TaxLot::deplete` guard (zero/negative requested, remaining smaller/larger/equal);
- multi-lot FIFO redemption with derived NAV;
- buy NAV derivation when NAV is zero;
- reversal purchase and redemption semantics;
- get_latest_units dust threshold / zero balances / intermediate zeroed balances.

Extract scenario fixture data into `backend-rs/formal/scenarios/holdings.json` and wire existing defensive tests to shared values without changing assertions.

- [ ] **Step 2: Implement fixed-buffer FIFO kernel**

Define caller-buffer API so no heap allocation is needed in the verified loop, e.g.:
```rust
pub fn replay_lots_in_place(
    transactions: &[KernelTransaction],
    lots: &mut [KernelLot],
    depletions: &mut [KernelDepletion],
) -> Result<FifoSummary, KernelError>;
```
Include `deplete_units(remaining: Units4, requested: Units4) -> Units4` with non-negative guards and checked money multiplication via arithmetic kernels. Encode reversal, same-day ordering metadata, and derived NAV handling as kernel transaction kinds/flags; keep string sorting/ID tie-break in the wrapper unless a pure bounded key helper is extracted.

- [ ] **Step 3: Wire production holdings wrappers**

- `TaxLot::deplete` delegates unit/money math to kernel (fallback if out of domain).
- `process_fifo_lots_with_summary` converts sorted transactions to `KernelTransaction` values, uses caller-sized scratch storage and `replay_lots_in_place`, then maps kernel lots/depletions back to `TaxLot`/`LotDepletion`; preserve `has_synthetic_anchors` and String/date fields.
- `get_latest_units` and consolidation helpers use exact kernels where numeric accumulation occurs; preserve fallback and all public signatures.

Run: `(cd backend-rs && cargo test -p portfolio-exact && cargo test -p portfolio-core --test auditor_defensive_test --test mock_portfolios)`
Expected: PASS.

- [ ] **Step 4: Implement Lean FIFO specification and proofs**

- `Fifo.lean`: list-based `deplete`/`replayLots` model over `Int` scaled units and paise; prove:
  - `remainingUnits + depletedUnits = originalUnits` for a lot,
  - remaining units never negative after depletion,
  - redemptions consume active lots in list order,
  - same-day buy-before-sell is preserved by the kernel ordering predicate.
- Add `certifyFifoCase` for scenario adapter outputs (units/cost/proceeds/gain totals).

Run: `(cd backend-rs/formal/lean && lake build --wfail)`
Expected: PASS.

- [ ] **Step 5: Add generator template and Kani harnesses**

Add `holdings.fifo` template and `check_holdings_case` adapters. Generated harnesses call the production `portfolio_exact::fifo` API with literal transactions and expected summary fields. Add bounded property harnesses `property_fifo_conservation` and `property_fifo_order` using symbolic small transaction arrays (bounded length/units with `kani::assume`) and `#[kani::unwind(...)]` explicitly set for replay loops.

Run:
```bash
python3 scripts/formal/generate_formal_cases.py
python3 scripts/formal/generate_formal_cases.py --check
python3 scripts/formal/check_formal_scenario_registry.py
(cd backend-rs && cargo kani --package portfolio-formal --harness scenario_defensive_ --output-format terse)
(cd backend-rs && cargo kani --package portfolio-formal --harness property_fifo_ --output-format terse)
```
Expected: 57/102 registered; harnesses pass in seconds.

- [ ] **Step 6: Commit**

```bash
git add backend-rs/formal backend-rs/crates/portfolio-exact backend-rs/crates/portfolio-formal backend-rs/crates/portfolio-core scripts/formal
git commit -m "feat(verification): extract verified FIFO/holdings kernels and scenarios"
```

---

### Task 5: Performance, Metrics, Drag Attribution, and XIRR Guardrails

**Files:**
- Create: `backend-rs/formal/scenarios/performance.json`
- Create: `backend-rs/formal/lean/PortfolioSpec/Performance.lean`
- Create: `backend-rs/crates/portfolio-exact/src/performance.rs`
- Create: `backend-rs/crates/portfolio-formal/src/scenarios/performance.rs`
- Modify: `backend-rs/crates/portfolio-exact/src/lib.rs`
- Modify: `backend-rs/crates/portfolio-formal/src/scenarios/mod.rs`
- Modify: `backend-rs/formal/scenarios/manifest.json`
- Modify: `scripts/formal/generate_formal_cases.py`
- Modify: `backend-rs/crates/portfolio-core/src/performance/metrics.rs`
- Modify: `backend-rs/crates/portfolio-core/src/performance/xirr.rs`
- Modify: `backend-rs/crates/portfolio-core/tests/tax_compliance_test.rs` (only the 2 performance scenarios' fixture wiring; preserve assertions)
- Modify: `backend-rs/crates/portfolio-core/tests/xirr_safeguards_test.rs` (fixture wiring only)
- Modify: `backend-rs/crates/portfolio-core/tests/auditor_defensive_test.rs` (fixture wiring only)
- Modify: `backend-rs/crates/portfolio-core/tests/exhaustive_coverage_test.rs` (fixture wiring only)

**Interfaces:**
- Consumes: Tasks 1-4 arithmetic/tax/holdings kernels.
- Produces:
  - `portfolio_exact::performance::{absolute_return_ratio, post_tax_value, should_use_absolute_return, clamp_xirr_rate, xirr_guard}`
  - Lean `PortfolioSpec.Performance` (`absoluteReturnRatio`, `postTaxValue`, `xirrGuard`) with ratio/guard theorems;
  - 9 registered scenarios: 3 `xirr_safeguards` + 2 compliance performance + 1 exhaustive XIRR + 3 defensive performance (`get_metrics_as_of_date_evaluation_for_active_holding`, `dividend_reinvestment_does_not_count_as_external_cash_outflow`, `calculate_drag_attribution_with_negative_xirr`).

- [ ] **Step 1: Add inventory entries and manifest cases**

Add inventory selectors and 9 entries:
- xirr_safeguards file: all 3 tests;
- compliance: `test_performance_metrics_post_tax_parity`, `test_closed_position_calculates_realized_xirr`;
- exhaustive: `test_xirr_degenerate_and_fallback_cases`;
- defensive: the 3 named tests above.

Assign obligations:
- `exact_value` for exact ratio/monetary components the kernel computes;
- `guardrail` for XIRR solver-dependent scenarios (`short_duration` branch, clamp, SIP XIRR / post-tax XIRR), explicitly noting numeric solver bounds remain test/parity responsibilities.

Extract scenario inputs/expected projections to `performance.json` as needed; keep existing XIRR tolerance assertions unchanged.

- [ ] **Step 2: Write failing performance kernel tests**

Cover:
- absolute return ratio exactness for positive/zero/negative gain and zero invested;
- post-tax value/return arithmetic and monotonicity (`post_tax_xirr < xirr` remains test-side; kernel proves post-tax value relation);
- drag attribution identity with negative XIRR where numeric kernel covers tax/drag components;
- short-duration `< 30 days` fallback decision, exact 30-day boundary, clamp at `-100%` and `+1000%`, NaN/non-finite handling path if production guard includes it.

Run: `(cd backend-rs && cargo test -p portfolio-exact)`
Expected: fail before implementation.

- [ ] **Step 3: Implement production performance kernels and wire wrappers**

- Add `performance.rs` with exact rational/checked arithmetic for absolute return, post-tax value/return, and guard logic. Use `f64` only in the isolated guard/clamp helper if required by existing API; keep comparisons/clamp explicit and documented. No transcendental calls in kernels.
- `calculate_absolute_return`, `calculate_post_tax_real_xirr`, drag attribution, and XIRR guard selection in `metrics.rs`/`xirr.rs` delegate to kernels for in-domain scalar math; leave Brent/Newton iteration, `ln`/`exp`, and numerical convergence in the existing solver.
- Existing public API and `PerformanceMetrics` construction stay unchanged.

Run: `(cd backend-rs && cargo test -p portfolio-exact && cargo test -p portfolio-core --test tax_compliance_test --test xirr_safeguards_test --test auditor_defensive_test --test exhaustive_coverage_test)`
Expected: PASS; no tolerance changes.

- [ ] **Step 4: Implement Lean performance/guard spec**

- `Performance.lean`: exact rational `absoluteReturnRatio`, `postTaxValue`; prove ratio identities, zero-invested handling, post-tax value ≤ pre-tax for positive tax; `xirrGuard` decides short-duration/absolute-return vs annualized branch and clamp bounds; prove guard selection matches `days < 30` and clamped result lies in `[-1, 10]` (using rational or integer-equivalent bounds, not solver convergence).
- Add `certifyPerformanceCase` functions for exact monetary components and guardrail branch/expected decision; explicitly do not certify analytic solver roots.

Run: `(cd backend-rs/formal/lean && lake build --wfail)`
Expected: PASS.

- [ ] **Step 5: Add generator template, adapters, and Kani property harnesses**

Add `performance` template and `check_performance_case` / `check_xirr_guard_case` adapters. Add bounded property harnesses:
- `property_performance_post_tax_value` (symbolic small amounts/rates; compare kernel value relation),
- `property_xirr_duration_guard` (symbolic holding days; branch matches `days < 30`),
- `property_xirr_clamp` (concrete boundary values around clamp).

Run:
```bash
python3 scripts/formal/generate_formal_cases.py
python3 scripts/formal/generate_formal_cases.py --check
python3 scripts/formal/check_formal_scenario_registry.py
(cd backend-rs/formal/lean && lake build --wfail && lake env leanchecker)
(cd backend-rs && cargo kani --package portfolio-formal --harness scenario_xirr_ --output-format terse)
(cd backend-rs && cargo kani --package portfolio-formal --harness scenario_defensive_ --output-format terse)
(cd backend-rs && cargo kani --package portfolio-formal --harness property_performance_ --output-format terse)
(cd backend-rs && cargo kani --package portfolio-formal --harness property_xirr_ --output-format terse)
```
Expected: 66/102 registered; all harnesses pass.

- [ ] **Step 6: Commit**

```bash
git add backend-rs/formal backend-rs/crates/portfolio-exact backend-rs/crates/portfolio-formal backend-rs/crates/portfolio-core scripts/formal
git commit -m "feat(verification): add performance and XIRR guardrail formal scenarios"
```

---

### Task 6: X-Ray Overlap, Allocation/Hierarchy, and Security Master

**Files:**
- Create: `backend-rs/formal/scenarios/xray.json`
- Create: `backend-rs/formal/lean/PortfolioSpec/Xray.lean`
- Create: `backend-rs/formal/lean/PortfolioSpec/Generated/SecurityCatalog.lean` (generated from catalog source)
- Create: `backend-rs/formal/data/sebi_top_equities.json`
- Create: `backend-rs/crates/portfolio-exact/src/xray.rs`
- Create: `backend-rs/crates/portfolio-formal/src/scenarios/xray.rs`
- Create: `backend-rs/crates/portfolio-core/src/xray/generated_catalog.rs` (generated)
- Modify: `backend-rs/crates/portfolio-exact/src/lib.rs`
- Modify: `backend-rs/crates/portfolio-formal/src/scenarios/mod.rs`
- Modify: `backend-rs/crates/portfolio-core/src/xray/security_master.rs`
- Modify: `backend-rs/crates/portfolio-core/src/xray/overlap.rs`
- Modify: `backend-rs/crates/portfolio-core/src/xray/allocation.rs`
- Modify: `backend-rs/crates/portfolio-core/src/xray/hierarchy.rs`
- Modify: `backend-rs/crates/portfolio-core/src/xray/mod.rs`
- Modify: `backend-rs/formal/scenarios/manifest.json`
- Modify: `scripts/formal/generate_formal_cases.py`
- Modify: `backend-rs/crates/portfolio-core/tests/auditor_defensive_test.rs` (fixture wiring only)
- Modify: `backend-rs/crates/portfolio-core/tests/security_master_test.rs` (fixture wiring only)

**Interfaces:**
- Consumes: Task 1 arithmetic; Task 2/3 manifest/generator; catalog source list.
- Produces:
  - `portfolio_exact::xray::{WeightEntry, weighted_overlap, distribute_basis_points, normalize_four, resolve_catalog_entry}`;
  - generated catalog consumed by both Rust and Lean;
  - Lean `PortfolioSpec.Xray` overlap/normalization/bps/catalog theorems;
  - 8 registered scenarios: 6 security-master + 2 defensive X-Ray (`fund_overlap_and_common_stock_serialize_numbers_as_floats`, `build_portfolio_hierarchy_and_expense_analysis`).

- [ ] **Step 1: Extract the catalog to a shared canonical JSON and generator**

Move the `SEBI_TOP_EQUITIES` entries into `backend-rs/formal/data/sebi_top_equities.json` with fields `{name, isin, symbol, sector, tier}`. Extend `generate_formal_cases.py` (or add `scripts/formal/generate_catalog.py` invoked by it) to emit:
- `backend-rs/crates/portfolio-core/src/xray/generated_catalog.rs` exposing the same `SecurityMetadata` static table shape;
- `backend-rs/formal/lean/PortfolioSpec/Generated/SecurityCatalog.lean` containing the same entries.
Add `--check` coverage for both. Update `security_master.rs` to re-export/use the generated catalog while keeping `SEBI_TOP_EQUITIES`, resolver signatures, and all existing dataset assertions intact.

- [ ] **Step 2: Add 8 manifest entries and failing kernel tests**

Register the 6 security scenarios (all tests in `security_master_test.rs`) and 2 defensive X-Ray scenarios. Add exact-kernel tests for:
- overlap symmetry/bounds/self-overlap, duplicate-name aggregation, non-positive/empty weights;
- basis-point distribution exact sum, remainder tie-breaking by index;
- four-way allocation normalization;
- catalog integrity (unique non-empty ISIN/symbol/name/sector, count ≥ 100) and precedence cases (ISIN, symbol, name, fallback, V-Guard non-match).

- [ ] **Step 3: Implement exact X-Ray kernels and wire production**

- `xray.rs` uses integer/rational weights (e.g. basis points/scaled weights) and stock IDs or normalized keys with fixed-capacity buffers to avoid decimal in kernels.
- `overlap.rs`: normalize names in wrapper, map normalized entries to kernel weights/IDs, compute overlap and common-stock ordering via kernel; preserve Decimal output conversion and `FundOverlap` shape.
- `allocation.rs`/`hierarchy.rs`: delegate normalization, weighted aggregation, and `distribute_basis_points` to exact kernels; preserve existing rounding/fallback behavior.
- `security_master.rs`: use generated catalog and a pure lookup helper for resolver decisions; keep string normalization/formatting in wrapper.
- Dataset integrity test should validate the generated catalog; update source data only through the canonical JSON + generator (no hand edits).

Run: `(cd backend-rs && cargo test -p portfolio-exact && cargo test -p portfolio-core --test security_master_test --test auditor_defensive_test --test mock_portfolios)`
Expected: PASS.

- [ ] **Step 4: Implement Lean X-Ray/catalog spec and theorems**

- `Xray.lean`: list-based weighted overlap over rational weights; prove symmetry, self-overlap equals sum of weights, bounds; basis-point allocator sum invariant; allocation normalization; catalog resolution precedence over generated catalog list; catalog integrity theorem/certificates for count/non-empty/unique.
- Add certifier functions `certifyOverlapCase`, `certifyXrayCase`, `certifyCatalogCase`.

Run: `(cd backend-rs/formal/lean && lake build --wfail)`
Expected: PASS.

- [ ] **Step 5: Extend generator/Kani adapters and run checks**

Add `xray.overlap`, `xray.allocation`, `security.master` templates and adapters. For `security.*`, Kani harnesses call the pure resolver path on concrete fixture inputs (no Decimal); for catalog dataset integrity, Lean checks the generated catalog list and Kani checks resolver precedence on representative inputs.

Run:
```bash
python3 scripts/formal/generate_formal_cases.py
python3 scripts/formal/generate_formal_cases.py --check
python3 scripts/formal/check_formal_scenario_registry.py
(cd backend-rs/formal/lean && lake build --wfail && lake env leanchecker)
(cd backend-rs && cargo kani --package portfolio-formal --harness scenario_security_ --output-format terse)
(cd backend-rs && cargo kani --package portfolio-formal --harness scenario_defensive_ --output-format terse)
(cd backend-rs && cargo kani --package portfolio-formal --harness property_xray_ --output-format terse)
```
Expected: 74/102 registered; all checks pass.

- [ ] **Step 6: Commit**

```bash
git add backend-rs/formal backend-rs/crates/portfolio-exact backend-rs/crates/portfolio-formal backend-rs/crates/portfolio-core scripts/formal
git commit -m "feat(verification): add X-Ray, allocation, and security-master formal scenarios"
```

---

### Task 7: Cross-Domain Mock/Parity Scenarios, Remaining Defensive Cases, Timeline Policy, and 102/102 Gate

**Files:**
- Create: `backend-rs/formal/scenarios/mock_portfolios.json`
- Create: `backend-rs/formal/scenarios/parity.json` (or normalize existing fixture reference)
- Create: `backend-rs/formal/scenarios/defensive_remaining.json`
- Create: `backend-rs/formal/lean/PortfolioSpec/Timeline.lean`
- Create: `backend-rs/crates/portfolio-exact/src/timeline.rs`
- Create: `backend-rs/crates/portfolio-formal/src/scenarios/timeline.rs`
- Create: `backend-rs/crates/portfolio-formal/src/scenarios/cross_domain.rs`
- Modify: `backend-rs/crates/portfolio-exact/src/lib.rs`
- Modify: `backend-rs/crates/portfolio-formal/src/scenarios/mod.rs`
- Modify: `backend-rs/formal/scenarios/manifest.json`
- Modify: `scripts/formal/generate_formal_cases.py`
- Modify: `scripts/formal/check_formal_scenario_registry.py`
- Modify: `backend-rs/crates/portfolio-core/src/lib.rs` (exports if needed)
- Modify: `backend-rs/crates/portfolio-worker/Cargo.toml`
- Modify: `backend-rs/crates/portfolio-worker/src/jobs/timeline_policy.rs`
- Modify: `backend-rs/crates/portfolio-core/tests/mock_portfolios.rs` (fixture wiring only if extracted; preserve assertions)
- Modify: `backend-rs/crates/portfolio-core/tests/auditor_defensive_test.rs` (fixture wiring only)
- Modify: `backend-rs/crates/portfolio-core/tests/exhaustive_coverage_test.rs` (fixture wiring only)

**Interfaces:**
- Consumes: all kernels/specs from Tasks 1-6; existing mock/parity fixtures and remaining defensive tests.
- Produces:
  - `portfolio_exact::timeline::{is_first_day_of_month, is_last_day_of_month, is_checkpoint_date}`;
  - Lean `PortfolioSpec.Timeline` checkpoint model/theorems;
  - 28 registered scenarios: 10 mock + 10 parity + 1 timeline + 7 remaining defensive;
  - final inventory total **102/102** and registry gate enforcing every baseline group.

- [ ] **Step 1: Add remaining inventory groups and 28 manifest entries**

Add:
- `mock_portfolios.rs` — all 10 tests, prefix `mock`;
- parity fixture `tests/fixtures/synthetic/portfolio_scenarios.json` — all 10 scenarios, prefix `parity` (reference existing fixture directly or normalize via manifest loader);
- `timeline_policy.rs::test_checkpoint_policy_rules`, prefix `timeline`;
- `auditor_defensive_test.rs` remaining 7 tests:
  - `test_leap_year_holding_period_statutory_anniversary`
  - `test_gold_silver_and_international_funds_are_not_equity`
  - `test_grandfathering_not_applied_to_short_term_redemptions`
  - `test_section_50aa_debt_loss_set_off_with_stcg`
  - `test_normalize_cas_tx_type_ordering`
  - `test_classification_and_parser_and_insights_coverage`
  - `test_tax_rules_exit_load_and_simulation_defensive_coverage`

Assign each manifest entry a concrete obligation:
- mock/parity combined scenarios: `exact_value` for all kernel-computed numeric projections (units, invested, value, gain, deemed cost, tax, locked units, overlap);
- XIRR-bearing mock/parity entries: `guardrail` + exact monetary projection, matching Task 5 policy;
- parser/insights/classification defensive entries: `invariant` or `guardrail` only for their pure decision/expected outputs, leaving formatting/serde assertions under existing tests;
- security/catalog already covered in Task 6.

- [ ] **Step 2: Implement timeline kernel + production wiring**

- Add `portfolio_exact::timeline` with `CivilDate` predicate matching:
  - transaction date always checkpoint,
  - first/last day of month,
  - `date >= today - 90 days && date <= today`,
  - Friday older than 3 months.
- Wire `portfolio-worker`'s `is_checkpoint_date` (and helper predicates) to call the kernel; keep public signatures unchanged and add `portfolio-exact` dependency to `portfolio-worker`.
- Lean `Timeline.lean` models the same predicate over civil dates; prove boundary/partition properties (month first/last, 90-day inclusivity, Friday rule, transaction override) and `certifyCheckpointCase`.

Run: `(cd backend-rs && cargo test -p portfolio-exact && cargo test -p portfolio-worker --lib timeline_policy)`
Expected: PASS.

- [ ] **Step 3: Add cross-domain generator templates and adapters**

- `cross_domain.rs`: adapters for mock/parity combined cases that invoke the production kernels extracted in Tasks 2-6 in the same sequence as the existing scenario tests. Because Kani harnesses must remain Decimal-free, adapters take already-scaled literal inputs from fixture extraction and call kernels; any test-only serde/string checks remain outside Kani.
- `timeline.rs`: `check_checkpoint_case`.
- Extend generator with `mock`, `parity`, `timeline`, and remaining `defensive` templates. For parser/insights/classification scenarios, route to pure decision adapters where available; otherwise assert the scenario's declared numeric/decision projection and record that string formatting is test-covered in the manifest/spec table.

Run:
```bash
python3 scripts/formal/generate_formal_cases.py
python3 scripts/formal/generate_formal_cases.py --check
python3 scripts/formal/check_formal_scenario_registry.py --self-test
python3 scripts/formal/check_formal_scenario_registry.py
```
Expected output: `102/102 scenarios registered (Lean: 102, Kani: 102)`; no missing/orphan/duplicate IDs.

- [ ] **Step 4: Run all Lean and Kani formal checks**

Run:
```bash
(cd backend-rs/formal/lean && lake build --wfail && lake env leanchecker)
(cd backend-rs && cargo kani --package portfolio-formal --output-format terse --jobs 2)
```
Expected: all generated scenario harnesses and domain property harnesses `VERIFICATION:- SUCCESSFUL`; total time within local/CI budget (target < 10 minutes on GitHub Ubuntu runner; scenario harnesses seconds each).

- [ ] **Step 5: Run existing full backend oracles and commit**

Run:
```bash
(cd backend-rs && cargo test --workspace)
(cd backend-rs && cargo run --package portfolio-parity)
```
Expected: PASS, zero changed expected values/tolerances.
```bash
git add backend-rs/formal backend-rs/crates/portfolio-exact backend-rs/crates/portfolio-formal backend-rs/crates/portfolio-core backend-rs/crates/portfolio-worker scripts/formal
git commit -m "feat(verification): cover all 102 scenarios with Lean and Kani certificates"
```

---

### Task 8: Local Build Scripts, Setup, Package Commands, and Documentation

**Files:**
- Create: `backend-rs/scripts/verify-formal.sh`
- Create: `backend-rs/scripts/setup-formal-tools.sh`
- Modify: `backend-rs/scripts/verify.sh`
- Modify: `setup.sh`
- Modify: `package.json`
- Create: `backend-rs/formal/README.md`
- Modify: `AGENTS.md`
- Modify: `CONTRIBUTING.md`
- Modify: `backend-rs/crates/portfolio-core/tests/README.md`
- Optional: `.husky/pre-push` (comment/echo only unless needed; it already calls `verify.sh`)

**Interfaces:**
- Consumes: all formal scripts from Tasks 1-7.
- Produces:
  - `verify-formal.sh [all|lean|kani]` with pinned-tool checks, generator `--check`, registry gate, Lean no-shortcut scan + build + leanchecker, and Kani run;
  - `verify.sh` 12-stage pipeline with `--skip-formal` support;
  - local setup installer and pnpm scripts; documentation of commands and obligations.

- [ ] **Step 1: Implement `verify-formal.sh`**

Requirements:
```bash
#!/usr/bin/env bash
set -euo pipefail
# Resolve repo root from script location; prepend "$HOME/.elan/bin" and "$HOME/.cargo/bin" to PATH.
# MODE=${1:-all}; accept all|lean|kani; reject other args with usage + exit 2.
```
Commands per mode:
- common: `python3 scripts/formal/generate_formal_cases.py --check`; `python3 scripts/formal/check_formal_scenario_registry.py --self-test`; `python3 scripts/formal/check_formal_scenario_registry.py`;
- `lean`: require `lake`; static reject generated/hand Lean files containing `sorry`, `admit`, `native_decide`, or `axiom` declarations (allow comments/docs where appropriate; use anchored regex on code); run `(cd backend-rs/formal/lean && lake build --wfail && lake env leanchecker)`;
- `kani`: require `cargo-kani`/`kani` and verify version contains `0.68.0`; run `(cd backend-rs && cargo kani --package portfolio-formal --output-format terse --jobs 2)`.

Make executable: `chmod +x backend-rs/scripts/verify-formal.sh`.

Run:
```bash
bash -n backend-rs/scripts/verify-formal.sh
bash backend-rs/scripts/verify-formal.sh lean
bash backend-rs/scripts/verify-formal.sh kani
```
Expected: PASS.

- [ ] **Step 2: Implement `setup-formal-tools.sh` and wire `setup.sh`**

Script behavior:
- verify/install `elan` if `lake` missing (official `elan-init.sh`, non-interactive, default toolchain none);
- run `(cd backend-rs/formal/lean && lake --version)` to trigger pinned toolchain download;
- if `cargo kani --version` missing or does not contain `0.68.0`, run `cargo install --locked kani-verifier --version 0.68.0 --force` then `cargo kani setup`.
- be idempotent; print versions.

Modify `setup.sh` to call `bash backend-rs/scripts/setup-formal-tools.sh` after the backend Rust build step. Run `bash backend-rs/scripts/setup-formal-tools.sh` locally and expect versions printed.

- [ ] **Step 3: Integrate formal stages into `verify.sh`**

Modify `backend-rs/scripts/verify.sh`:
- parse optional `--skip-formal`; reject unknown args;
- update stage labels to 12 stages;
- insert:
  - `[8/12] Lean Formal Verification & Scenario Registry` → `./scripts/verify-formal.sh lean` (unless skipped);
  - `[9/12] Kani Bounded Verification` → `./scripts/verify-formal.sh kani` (unless skipped);
- renumber parity/bindings/privacy stages to 10/12, 11/12, 12/12; when `--skip-formal`, print a clear notice that CI's dedicated `formal-verification` job covers stages 8-9.
- ensure `set -euo pipefail` behavior remains.

Run:
```bash
bash -n backend-rs/scripts/verify.sh
(cd backend-rs && ./scripts/verify.sh --skip-formal)
(cd backend-rs && ./scripts/verify.sh) # full run after tools installed
```
Expected: PASS; full local run includes Lean + Kani.

- [ ] **Step 4: Add root package scripts**

In `package.json` add:
```json
"verify:formal": "bash backend-rs/scripts/verify-formal.sh all",
"verify:formal:lean": "bash backend-rs/scripts/verify-formal.sh lean",
"verify:formal:kani": "bash backend-rs/scripts/verify-formal.sh kani"
```
Run `pnpm run verify:formal:lean` / `pnpm run verify:formal` as a smoke check.

- [ ] **Step 5: Document architecture and commands**

- `backend-rs/formal/README.md`: pinned versions, architecture, obligation classes, how to add a scenario (fixture + manifest + Lean certifier + Kani adapter + generate + gate), local/CI commands, Kani budget warning.
- `AGENTS.md` Section 4: add formal stages to the verification sequence; state the Kani no-decimal rule and oracle prohibition.
- `CONTRIBUTING.md`: update Rust workspace crate list (add `portfolio-exact`, `portfolio-formal`), guardrails section (6-stage → 12-stage note + separate CI job), and full verification sequence with Lean/Kani commands.
- `backend-rs/crates/portfolio-core/tests/README.md`: add formal scenario matrix reference and 102-scenario count.

Run `python3 scripts/check-privacy-and-pii.py` and `ruff check scripts backend-rs/scripts`.
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add backend-rs/scripts/verify-formal.sh backend-rs/scripts/setup-formal-tools.sh backend-rs/scripts/verify.sh setup.sh package.json backend-rs/formal/README.md AGENTS.md CONTRIBUTING.md backend-rs/crates/portfolio-core/tests/README.md
git commit -m "chore(verification): wire Lean and Kani into local build and setup"
```

---

### Task 9: CI Workflow Integration

**Files:**
- Modify: `.github/workflows/e2e.yml`

**Interfaces:**
- Consumes: `backend-rs/scripts/verify-formal.sh` and `verify.sh --skip-formal` from Task 8; pinned tool versions.
- Produces:
  - `formal-verification` job running Lean + Kani on every PR/push;
  - existing `test` job running `verify.sh --skip-formal` without duplicate formal execution;
  - workflow success gating downstream Docker/mobile publish workflows.

- [ ] **Step 1: Update the existing `test` job**

In `.github/workflows/e2e.yml`, change the Rust step:
```yaml
(cd backend-rs && ./scripts/verify.sh --skip-formal)
```
Keep the explanatory comment that the dedicated `formal-verification` job runs stages 8-9.

- [ ] **Step 2: Add the `formal-verification` job**

Add a sibling job under `jobs:`:
```yaml
  formal-verification:
    name: Lean & Kani Formal Verification
    timeout-minutes: 30
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4

      - name: Setup Lean 4 (pinned via lean-toolchain)
        uses: leanprover/lean-action@v1
        with:
          lake-package-directory: backend-rs/formal/lean
          build: true
          build-args: "--wfail"
          test: false
          lint: false
          axiom-audit: true

      - name: Setup Rust toolchain for Kani
        uses: dtolnay/rust-toolchain@stable

      - name: Rust Dependency & Build Cache
        uses: Swatinem/rust-cache@v2
        with:
          workspaces: "backend-rs -> target"

      - name: Cache Kani 0.68.0 toolchain
        uses: actions/cache@v4
        with:
          path: |
            ~/.kani/kani-0.68.0
            ~/.cargo/bin/kani
            ~/.cargo/bin/cargo-kani
          key: kani-${{ runner.os }}-0.68.0

      - name: Install pinned Kani 0.68.0
        run: |
          if ! kani --version 2>/dev/null | grep -q "0.68.0"; then
            cargo install --locked kani-verifier --version 0.68.0 --force
            cargo kani setup
          fi

      - name: Run scenario registry and Kani verification
        run: |
          python3 scripts/formal/generate_formal_cases.py --check
          python3 scripts/formal/check_formal_scenario_registry.py --self-test
          python3 scripts/formal/check_formal_scenario_registry.py
          bash backend-rs/scripts/verify-formal.sh kani
```

- [ ] **Step 3: Validate workflow syntax and local parity**

Run:
```bash
ruby -e 'require "yaml"; YAML.load_file(".github/workflows/e2e.yml")'
python3 scripts/check-privacy-and-pii.py
bash backend-rs/scripts/verify-formal.sh all
```
Expected: valid YAML; local formal script passes. Verify `docker-publish.yml` and `mobile-publish.yml` still trigger on `workflow_run` of `E2E Tests` (no change required; workflow-level success includes the new job).

- [ ] **Step 4: Commit**

```bash
git add .github/workflows/e2e.yml
git commit -m "ci(verification): add Lean and Kani formal verification job"
```

---

### Task 10: Whole-Repository Verification and Drift-Free Certification

**Files:**
- Modify only if drift/formatting requires: generated files, docs evidence paths.

**Interfaces:**
- Consumes: all previous tasks.
- Produces: final passing evidence for the complete 12-stage local pipeline and all formal checks.

- [ ] **Step 1: Run static guardrails and generator checks**

```bash
python3 scripts/check-privacy-and-pii.py
python3 scripts/check-view-layer-boundaries.py --self-test
python3 scripts/check-view-layer-boundaries.py
ruff check scripts backend-rs/scripts
python3 scripts/formal/generate_formal_cases.py --check
python3 scripts/formal/check_formal_scenario_registry.py --self-test
python3 scripts/formal/check_formal_scenario_registry.py
```
Expected: privacy/view boundaries/ruff clean; generator no drift; registry prints `102/102 scenarios registered`.

- [ ] **Step 2: Run the full local backend pipeline including formal stages**

```bash
(cd backend-rs && ./scripts/verify.sh)
```
Expected: all 12 stages PASS (fmt, check, clippy, rustdoc, tests, deny, machete, Lean, Kani, parity, bindings, privacy). Record total Kani time; if any harness exceeds budget, optimize only the harness/kernel boundary (never relax assertions).

- [ ] **Step 3: Run repository gates affected by new crates/scenario fixtures**

```bash
(cd backend-rs && cargo test --package portfolio-api --test export_bindings)
git diff --exit-code frontend/src/types/generated mobile/src/types/generated
pnpm run test:coverage:backend
pnpm run parity:check
pnpm --filter frontend test:unit
pnpm --filter mobile build:verify
```
Expected: PASS; generated TS bindings unchanged; coverage thresholds still hold (if new kernel lines would breach/affect thresholds, add direct kernel tests rather than lowering thresholds).

- [ ] **Step 4: Verify no oracle changes and commit final cleanup if any**

```bash
git diff --exit-code backend-rs/crates/portfolio-core/tests/fixtures/golden_tax_vectors.json backend-rs/crates/portfolio-core/tests/proptests.rs backend-rs/crates/portfolio-core/tests/tax_oracle_test.rs tests/fixtures/synthetic/portfolio_scenarios.json
git status --short
```
Expected: no diffs in oracle files; clean status or only intended generated files/docs. If changes were needed:
```bash
git add -A
git commit -m "chore(verification): finalize Lean and Kani scenario certification"
```

---

## Execution Recommendation

Use **Subagent-driven** for this plan: the tasks are sequential with strict interfaces (manifest/generator, kernel adapters, domain templates), and a fresh reviewer per task is valuable because an accidental decimal dependency or oracle edit would silently weaken the verification guarantee. Review every task against the spec's obligation classes before starting the next.
