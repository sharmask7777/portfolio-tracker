# Lean/Kani Coverage Hardening Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Close the formal-verification gaps found in the PR #70 audit: structural drift and registry blind spots (Stage B), weak Kani properties on the Rust kernels (Stage A), and the unproven Lean↔Rust refinement link plus adapter conformance (Stage C).

**Architecture:** Statutory constants become generated to both Lean and Rust from one JSON source; the registry enforces obligation evidence and classifies every test suite; missing statutory branches get scenarios; Kani properties mirror Lean's universal theorems on the real kernels with calendar-realistic bounds; and a generated vector corpus is executed by both the Lean model and the Rust kernels, with Lean proving agreement per case.

**Tech Stack:** Rust workspace (`portfolio-exact`, `portfolio-core`, `portfolio-worker`, `portfolio-formal`), Lean 4.37.1 without Mathlib, Kani 0.68.0 / CBMC 6.11.0, Python 3 generator and registry tooling, bash pipelines, GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-12-22-lean-kani-coverage-hardening-design.md`

## Global Constraints

- Lean pinned to `leanprover/lean4:v4.37.1` (`backend-rs/formal/lean/lean-toolchain`); Kani pinned to `0.68.0`.
- Kani harnesses MUST NOT reach `rust_decimal`, `chrono`, `serde`, formatting/allocation code, or unbounded loops; verify only `portfolio-exact` kernels or pure decision paths with small symbolic bounds and explicit `#[kani::unwind]`.
- Kani command: `cd backend-rs && cargo kani --package portfolio-formal --output-format terse --jobs 2`.
- Full Kani suite budget ~6 minutes; hard ceiling `KANI_MAX_SECONDS=900`.
- NEVER modify expected values or tolerances in `proptests.rs`, `tax_oracle_test.rs`, `fixtures/golden_tax_vectors.json`, or parity fixtures. Existing fixture files must remain byte-identical.
- No `sorry`, `admit`, `native_decide`, or custom `axiom` in Lean; `lake build --wfail` and `lake env leanchecker` must pass.
- Never hand-edit generated files; regenerate with the generator and pass `--check`.
- `portfolio-exact` stays Zero-I/O, synchronous, `#![forbid(unsafe_code)]`.
- Tax-logic changes require `tax-statutory-auditor` review (AGENTS.md §3).
- Stage gate: `bash backend-rs/scripts/verify-formal.sh all` green at the end of each stage, plus `cargo test -p portfolio-exact -p portfolio-core -p portfolio-worker` where a task touches them.
- No PII; synthetic data only.

## Review Focus

Most likely to bite, most likely first:

1. **Negative numerators at exact half ties** – rounding sign handling differs between Lean's Euclidean floor and Rust's truncation; a user would expect `-2.5 → -2` and `-3.5 → -4` on both sides.
2. **Month-end and leap-day dates** – date arithmetic that works on `day ≤ 28` can silently break on 29–31 and Feb 29; a user expects ELSS lock-in and timeline checkpoints to be correct on every valid date.
3. **Debt-fund grandfathering with CII** – a debt fund bought pre-50AA and sold pre-Budget-2024 must be indexed, and a missing CII year must fall back to cost, never panic or index wrongly.
2. **Empty and zero-weight inputs** – empty X-Ray holdings, zero weights, empty transaction lists must not divide by zero or panic.
5. **Kernel overflow near `i128::MAX`** – a harness assuming `Ok` where production would fall back to the legacy path hides a real boundary.

## File Structure

Created:

- `backend-rs/formal/data/statutory_constants.json` – single source of shared statutory literals.
- `backend-rs/crates/portfolio-exact/src/statutory_generated.rs` – generated Rust constants and CII lookup.
- `backend-rs/formal/lean/PortfolioSpec/Generated/Statutory.lean` – generated, dependency-free Lean constants.
- `backend-rs/formal/lean/PortfolioSpec/Security.lean` – hand-written catalog theorems over the generated catalog.
- `backend-rs/formal/scenarios/xray_wrapper.json` – canonical data for the 5 registered wrapper scenarios.
- `scripts/formal/generate_refinement_vectors.py`, `scripts/formal/generate_refinement_lean.py` – refinement corpus and certificate generators.
- `backend-rs/formal/refinement/README.md`, `vectors.json`, `rust_results.txt` – refinement artifacts.
- `backend-rs/crates/portfolio-exact/tests/refinement_vectors.rs` (generated), `refinement_runner.rs` (hand-written).
- `backend-rs/formal/lean/PortfolioSpec/Generated/RefinementVectors.lean`, `Refinement.lean` (generated).

Modified (main ones):

- `scripts/formal/generate_formal_cases.py`, `scripts/formal/check_formal_scenario_registry.py`
- `backend-rs/formal/scenarios/manifest.json`
- `backend-rs/formal/lean/PortfolioSpec/{Dates,Tax/Classification,Tax/Grandfathering,Tax/AdvanceTax,Xray,CrossDomain}.lean`
- `backend-rs/crates/portfolio-formal/src/{arithmetic_harness.rs,scenarios/*.rs}`
- `backend-rs/crates/portfolio-exact/src/{lib.rs,date.rs,tax/mod.rs,tax/classification.rs,tax/itr.rs}`
- `backend-rs/crates/portfolio-core/src/{tax/constants.rs,tax/grandfathering.rs,tax/mod.rs,tax/rules.rs,holdings/lot.rs,xray/*.rs,performance/*.rs}`
- `backend-rs/crates/portfolio-core/tests/{tax_compliance_test.rs,xray_invariants_test.rs}`
- `backend-rs/crates/portfolio-worker/src/jobs/timeline_policy.rs`
- `backend-rs/scripts/verify-formal.sh`
- `.github/workflows/e2e.yml`

---

## Stage B – Structural hardening

### Task 1 (B1): Statutory constant source and generated renderings

**Files:**
- Create: `backend-rs/formal/data/statutory_constants.json`
- Modify: `scripts/formal/generate_formal_cases.py`
- Generated: `backend-rs/crates/portfolio-exact/src/statutory_generated.rs`, `backend-rs/formal/lean/PortfolioSpec/Generated/Statutory.lean`

**Interfaces:**
- Produces: `statutory_generated::GRANDFATHER_DATE/BUDGET_2024_DATE/DEBT_NEW_REGIME_DATE: CivilDate`, `cost_inflation_index(fy_start_year: i32) -> Option<u32>`, `RATE_EQUITY_STCG_PRE_BUDGET` … `RATE_DEFAULT_SLAB: Rate`, `CESS_RATE: Rate`, `EXEMPTION_LIMIT_PRE_BUDGET_2024/EXEMPTION_LIMIT_BUDGET_2024: Paise`.
- Produces (Lean): `PortfolioSpec.Generated.Statutory` with plain-`Int` values only (`grandfatherYear/Month/Day`, `costInflationIndex : Int → Option Int`, `rateEquityStcgPreBudget : Int × Int`, `cessNumerator/Denominator`, `exemptionLimitPreBudget2024 : Int`). It imports nothing, so no module cycles.

- [ ] **Step 1: Write `statutory_constants.json`**

```json
{
  "version": 1,
  "dates": { "grandfather": "2018-01-31", "budget_2024": "2024-07-23", "debt_new_regime": "2023-04-01" },
  "cost_inflation_index": { "2001": 100, "2002": 105, "2003": 109, "2004": 113, "2005": 117, "2006": 122, "2007": 129, "2008": 137, "2009": 148, "2010": 167, "2011": 184, "2012": 200, "2013": 220, "2014": 240, "2015": 254, "2016": 264, "2017": 272, "2018": 280, "2019": 289, "2020": 301, "2021": 317, "2022": 331, "2023": 348, "2024": 363, "2025": 376 },
  "tax_rates": { "equity_stcg_pre_budget": [3, 20], "equity_stcg_post_budget": [1, 5], "equity_ltcg_pre_budget": [1, 10], "equity_ltcg_post_budget": [1, 8], "debt_ltcg_pre_budget": [1, 5], "debt_ltcg_post_budget": [1, 8], "default_slab": [3, 10] },
  "cess_rate": [1, 25],
  "section_112a_exemption": { "pre_budget_2024_paise": 10000000, "budget_2024_paise": 12500000 }
}
```

- [ ] **Step 2: Add `validate_statutory(data: dict) -> None` to the generator**

Raise `ValueError` with a specific message when: a date is unparseable, CII years are not strictly increasing or non-positive, any rate has a non-positive denominator, or the version is not 1.

- [ ] **Step 3: Add `render_statutory_rust(data) -> str` and `render_statutory_lean(data) -> str`**

Rust output starts with `// @generated` + `// GENERATED FILE - DO NOT EDIT`, uses `use crate::arithmetic::{Paise, Rate}; use crate::date::CivilDate;`, emits documented `pub const` items listed in Interfaces, and a `pub const fn cost_inflation_index(fy_start_year: i32) -> Option<u32>` that is a generated `match` over the table (`_ => None`). Lean output starts with the generated banner and emits `namespace PortfolioSpec.Generated.Statutory`, plain `Int`/`Int × Int` definitions, and `end PortfolioSpec.Generated.Statutory`.

- [ ] **Step 4: Add output paths and wire into `render_outputs`**

Next to `LEAN_OUTPUT`/`RUST_OUTPUT` add `STATUTORY_LEAN_OUTPUT = LEAN_ROOT / "PortfolioSpec/Generated/Statutory.lean"` and `STATUTORY_RUST_OUTPUT = EXACT_ROOT / "src/statutory_generated.rs"`; include both renderings in the returned dict so `--check` covers them.

- [ ] **Step 5: Generate and verify**

Run: `python3 scripts/formal/generate_formal_cases.py`
Expected: `wrote .../statutory_generated.rs`, `wrote .../Statutory.lean`, `generated 102 scenarios`.
Run: `python3 scripts/formal/generate_formal_cases.py --check`
Expected: `formal generator check passed (102 scenarios)`.

- [ ] **Step 6: Commit**

```bash
git add backend-rs/formal/data/statutory_constants.json scripts/formal/generate_formal_cases.py backend-rs/crates/portfolio-exact/src/statutory_generated.rs backend-rs/formal/lean/PortfolioSpec/Generated/Statutory.lean
git commit -m "feat(formal): single-source statutory constants generated to Rust and Lean"
```

### Task 2 (B2): Rust adapters delegate to the generated statutory module

**Files:**
- Modify: `backend-rs/crates/portfolio-exact/src/lib.rs`, `date.rs`, `tax/mod.rs`, `tax/classification.rs`, `tax/itr.rs`
- Modify: `backend-rs/crates/portfolio-core/src/tax/constants.rs`
- Test: existing tests in the same files (no new files)

**Interfaces:**
- Consumes: Task B1's `statutory_generated` items.
- Produces: unchanged public API (`portfolio_exact::tax::GRANDFATHER_DATE`, `portfolio_exact::date::cost_inflation_index`, `portfolio_core::tax::constants::GRANDFATHER_DATE`, …).

- [ ] **Step 1: Expose the module**

In `portfolio-exact/src/lib.rs` add `pub mod statutory_generated;` with a `///` doc line ("Generated statutory constants; edit the JSON source instead.").

- [ ] **Step 2: Delegate the statutory dates**

In `portfolio-exact/src/tax/mod.rs` replace the three `pub const …_DATE: CivilDate = CivilDate::new(...)` bodies with `pub use crate::statutory_generated::{BUDGET_2024_DATE, DEBT_NEW_REGIME_DATE, GRANDFATHER_DATE};`.

- [ ] **Step 3: Delegate the CII lookup**

In `portfolio-exact/src/date.rs` replace the `cost_inflation_index` match body with `crate::statutory_generated::cost_inflation_index(fy_start_year)`.

- [ ] **Step 4: Replace inline rate literals**

In `portfolio-exact/src/tax/classification.rs`, every `Rate { numerator: …, denominator: … }` for the statutory equity/debt/slab rates becomes the corresponding `statutory_generated::RATE_*` constant; behaviour must not change.

- [ ] **Step 5: Delegate exemption limits**

In `portfolio-exact/src/tax/itr.rs` replace the two `pub const EXEMPTION_LIMIT_*` bodies with re-exports of the generated values.

- [ ] **Step 6: Remove the second copy in core**

In `portfolio-core/src/tax/constants.rs`, build the `NaiveDate` constants from `portfolio_exact`'s `CivilDate` constants with `NaiveDate::from_ymd_opt(date.year, u32::from(date.month), u32::from(date.day))` in the existing `match`. If const evaluation rejects field access, make them `pub static` or delegate through a small `pub fn`; the non-negotiable rule is that no statutory literal is written twice. Keep the existing names.

- [ ] **Step 7: Run the suites**

Run: `cd backend-rs && cargo test -p portfolio-exact -p portfolio-core`
Expected: all pass, zero changes to existing assertions.

- [ ] **Step 8: Commit**

```bash
git add backend-rs/crates/portfolio-exact/src backend-rs/crates/portfolio-core/src/tax/constants.rs
git commit -m "refactor(exact): delegate statutory constants to the generated source"
```

### Task 3 (B3): Lean models reference the generated statutory values

**Files:**
- Modify: `backend-rs/formal/lean/PortfolioSpec/Dates.lean`, `Tax/Classification.lean`, `Tax/Grandfathering.lean`, `Tax/AdvanceTax.lean`, `PortfolioSpec.lean`

**Interfaces:**
- Consumes: `PortfolioSpec.Generated.Statutory` (dependency-free plain values).
- Produces: the same public Lean names (`grandfatherDate`, `costInflationIndex`, `rateEquityStcgPreBudget`, `cessRate`, `exemptionLimit`, …) so every downstream proof is unchanged.

- [ ] **Step 1: Import and adapt in `Dates.lean`**

Add `import PortfolioSpec.Generated.Statutory`. Replace the literal dates with `def grandfatherDate : CivilDate := { year := Statutory.grandfatherYear, month := Statutory.grandfatherMonth, day := Statutory.grandfatherDay }` and the CII match with a wrapper over `Statutory.costInflationIndex`.

- [ ] **Step 2: Adapt rates in `Tax/Classification.lean` and cess in `Tax/Grandfathering.lean`**

`def rateEquityStcgPreBudget : Rate := let (n, d) := Statutory.rateEquityStcgPreBudget; ⟨n, d⟩` (and the rest), `def cessRate : Rate := ⟨Statutory.cessNumerator, Statutory.cessDenominator⟩`.

- [ ] **Step 3: Adapt exemption limits in `Tax/AdvanceTax.lean`**

`def exemptionLimit (fy : Int) : Int := if fy >= 2024 then Statutory.exemptionLimitBudget2024 else Statutory.exemptionLimitPreBudget2024` – preserving the existing branch semantics (`exemptionLimit_pre_budget`/`_post_budget` theorems must still prove).

- [ ] **Step 4: Build and check**

Run: `cd backend-rs/formal/lean && lake build --wfail && lake env leanchecker`
Expected: build succeeds with zero warnings; all existing `#guard`s and theorems still pass. (If the pinned toolchain is missing: `bash backend-rs/scripts/setup-formal-tools.sh` first.)

- [ ] **Step 5: Commit**

```bash
git add backend-rs/formal/lean
git commit -m "refactor(lean): consume generated statutory constants"
```

### Task 4 (B4): Coverage policy for every test source

**Files:**
- Modify: `scripts/formal/check_formal_scenario_registry.py`
- Modify: `backend-rs/formal/scenarios/manifest.json`
- Modify: `backend-rs/formal/README.md`

**Interfaces:**
- Produces: manifest key `excluded_sources: [{path, reason, native_tests}]`; reason vocabulary `property_suite | oracle | display_labels | primitive_types | architecture_guard | io_integration | contract_export | kernel_unit_tests | parity_harness`.
- Produces: `enumerate_test_sources(root: Path) -> list[Path]` and `validate_excluded_sources(manifest, root) -> list[str]` in the registry script.

- [ ] **Step 1: Write the failing self-test mutations**

Extend `run_self_test()` with: (a) an unclassified test file must fail; (b) an exclusion whose `native_tests` count is stale must fail; (c) an exclusion for a missing path must fail. Run: `python3 scripts/formal/check_formal_scenario_registry.py --self-test`
Expected: FAIL with the three new mutations not yet handled.

- [ ] **Step 2: Implement enumeration and validation**

`enumerate_test_sources` globs `backend-rs/crates/*/tests/*.rs`. `validate_excluded_sources` encodes every error message the self-test expects, and checks that a path is not both registered and excluded.

- [ ] **Step 3: Fill the manifest**

Add all 36 workspace test files (minus registered ones) with reasons and counts, e.g.:

```json
"excluded_sources": [
  { "path": "backend-rs/crates/portfolio-core/tests/proptests.rs", "reason": "property_suite", "native_tests": 9 },
  { "path": "backend-rs/crates/portfolio-core/tests/tax_oracle_test.rs", "reason": "oracle", "native_tests": 5 },
  { "path": "backend-rs/crates/portfolio-core/tests/classification_test.rs", "reason": "display_labels", "native_tests": 2 },
  { "path": "backend-rs/crates/portfolio-core/tests/types_test.rs", "reason": "primitive_types", "native_tests": 0 },
  { "path": "backend-rs/crates/portfolio-core/tests/architecture_invariants_test.rs", "reason": "architecture_guard", "native_tests": 0 },
  { "path": "backend-rs/crates/portfolio-api/tests/export_bindings.rs", "reason": "contract_export", "native_tests": 1 },
  { "path": "backend-rs/crates/portfolio-exact/tests/arithmetic_test.rs", "reason": "kernel_unit_tests", "native_tests": 0 },
  { "path": "backend-rs/crates/portfolio-parity/tests/differential_test.rs", "reason": "parity_harness", "native_tests": 0 },
  { "path": "backend-rs/crates/portfolio-worker/tests/timeline_proptest.rs", "reason": "property_suite", "native_tests": 4 },
  { "path": "backend-rs/crates/portfolio-worker/tests/worker_tests.rs", "reason": "io_integration", "native_tests": 27 }
]
```

(All remaining files: API/CLI/DB/worker I/O → `io_integration`; each `portfolio-exact` test file → `kernel_unit_tests`; `granular_timeline_test.rs` → `io_integration`. `native_tests` must equal the real `#[test]` count from `parse_rust_tests`; set exact values when implementing.)

- [ ] **Step 4: Run self-test and gate**

Run: `python3 scripts/formal/check_formal_scenario_registry.py --self-test && python3 scripts/formal/check_formal_scenario_registry.py`
Expected: both pass; gate prints `102/102 scenarios registered` (the 5 wrapper scenarios come in Task B5).

- [ ] **Step 5: Document the policy**

Add a "Source coverage policy" section to `backend-rs/formal/README.md`: a file is registered or excluded-with-reason, and a count change forces re-classification.

- [ ] **Step 6: Commit**

```bash
git add scripts/formal/check_formal_scenario_registry.py backend-rs/formal/scenarios/manifest.json backend-rs/formal/README.md
git commit -m "feat(formal): require every test source to be registered or explicitly excluded"
```

### Task 5 (B5): Register `xray_invariants_test.rs` (5 wrapper scenarios)

**Files:**
- Modify: `backend-rs/formal/scenarios/manifest.json` (inventory + 5 scenarios)
- Create: `backend-rs/formal/scenarios/xray_wrapper.json`
- Modify: `scripts/formal/generate_formal_cases.py`, `backend-rs/formal/lean/PortfolioSpec/Xray.lean`, `backend-rs/crates/portfolio-formal/src/scenarios/xray.rs`
- Generated: `Generated/Scenarios.lean`, `generated_scenarios.rs`

**Interfaces:**
- Inventory: `{ "kind": "rust_tests", "path": "backend-rs/crates/portfolio-core/tests/xray_invariants_test.rs", "prefix": "wrapper" }`.
- Manifest ids and obligations: `wrapper.generated_security_catalog_integrity_and_unique_identifiers` (`security.master`, `invariant`), `wrapper.resolver_precedence_and_guard_cases` (`security.master`, `exact_value`), `wrapper.overlap_wrapper_symmetry_duplicates_and_self_sum` (`xray.overlap`, `invariant`), `wrapper.allocation_normalization_and_weighted_aggregation` (`xray.allocation`, `invariant`), `wrapper.basis_point_distribution_sum_and_tie_break` (`xray.allocation`, `invariant`).
- Kani adapter produced: `check_aggregate_allocation_case(funds: &[(Paise, [Paise; 4])], expected: [Paise; 4])`, `check_aggregate_market_cap_case(...)`, `check_basis_points_case(weights: &[i64], total: i64, expected: &[i64])`.
- Lean models produced: `aggregateAssetAllocation (funds : List (Int × List Int)) : List Int` and `aggregateMarketCap (funds : List (Int × List Int)) : List Int`, reusing `normalizeAllocation`.

- [ ] **Step 1: Add the inventory entry, then run the gate to see it fail**

Run: `python3 scripts/formal/check_formal_scenario_registry.py`
Expected: FAIL listing 5 missing scenarios `wrapper.*`.

- [ ] **Step 2: Canonicalise the test data**

Copy the exact Decimal inputs and expected values from `xray_invariants_test.rs` into `xray_wrapper.json` as integer scalars at the kernel's own scale (weights are 4-decimal percentages: 1% = 10_000, matching the existing parity cases), keyed by the five test names.

- [ ] **Step 3: Extend the Lean model**

Add `aggregateAssetAllocation`/`aggregateMarketCap` (weighted average using `normalizeFour`) and theorems `aggregateAssetAllocation_sum`, `aggregateMarketCap_sum` (the normalized four components sum to 10000). `distributeBasisPoints_sum` already exists.

- [ ] **Step 4: Extend the generator and Kani adapter**

Add `xray_case` variants `aggregate_allocation`, `aggregate_market_cap`, `basis_points`; render both Lean certificates and Rust harness calls; add the three Kani adapter functions above to `scenarios/xray.rs` calling the production kernels (`normalize_four`, `weighted_four`, `distribute_basis_points`).

- [ ] **Step 5: Regenerate and verify**

Run: `python3 scripts/formal/generate_formal_cases.py && python3 scripts/formal/check_formal_scenario_registry.py`
Expected: `107/107 scenarios registered (Lean: 107, Kani: 107)`.
Run: `cd backend-rs && cargo kani --package portfolio-formal --harness 'scenario_wrapper_' --output-format terse --jobs 2`
Expected: all wrapper harnesses SUCCESSFUL.

- [ ] **Step 6: Commit**

```bash
git add backend-rs/formal/scenarios backend-rs/formal/lean backend-rs/crates/portfolio-formal/src scripts/formal/generate_formal_cases.py
git commit -m "feat(formal): register xray wrapper invariant suite as 5 scenarios"
```

### Task 6 (B6): Grandfathering branch scenarios (debt/CII, anchor, post-budget, missing FMV)

**Files:**
- Modify: `backend-rs/crates/portfolio-core/tests/tax_compliance_test.rs`
- Modify: `backend-rs/formal/scenarios/tax_compliance/vectors.json`
- Modify: `scripts/formal/generate_formal_cases.py`, `backend-rs/formal/lean/PortfolioSpec/Tax/Grandfathering.lean`, `backend-rs/crates/portfolio-formal/src/scenarios/tax.rs`
- Generated: `Generated/Scenarios.lean`, `generated_scenarios.rs`

**Interfaces:**
- `GrandfatheringCase` (Lean struct) gains `isEquityAsset : Bool`, `isAnchor : Bool`, `taxSlab : Rate`; the Kani `check_grandfathering_case` gains `is_equity_asset: bool, is_anchor: bool, tax_slab: Rate`; generator defaults `true`, `false`, `3/10` when absent.
- New test names (ids `compliance.<name>`): `test_debt_ltcg_cii_indexed_gain_pre_budget`, `test_debt_ltcg_post_budget_no_indexation`, `test_debt_short_term_skips_grandfathering`, `test_equity_grandfathering_anchor_bypass`, `test_equity_grandfathering_missing_fmv`.

- [ ] **Step 1: Write the five tests with hand-derived expectations**

In `tax_compliance_test.rs`, use `BuyLot`/`calculate_gain_with_expenses` exactly as neighbouring tests do. Derive each expected value from the statutory formula first (e.g. case 1: `deemed = bankerRound(cost × 348 / 254)` with buy FY 2015-16, sell FY 2023-24), then assert. Run them:
`cd backend-rs && cargo test -p portfolio-core --test tax_compliance_test`
Expected: PASS. If any fails, stop under the "formal and production disagree" rule (design §C7): record the input in `docs/solutions/formal/divergences.md` and report; do not edit the test to match.

- [ ] **Step 2: Add canonical vectors**

Append the five cases (with `is_equity`, `is_anchor`, `tax_slab`) to `backend-rs/formal/scenarios/tax_compliance/vectors.json` in the existing `grandfathering_cases` shape.

- [ ] **Step 3: Extend the Lean certifier**

Add the three fields to `GrandfatheringCase` and pass them into `calculateGain` in `certifyGrandfatheringCase` (replacing the hardcoded `true`/`false`/`defaultTaxSlab`).

- [ ] **Step 4: Extend the Kani adapter**

Add the three parameters to `check_grandfathering_case` and pass them through.

- [ ] **Step 5: Manifest + regenerate**

Add the five `compliance.*` entries (domain `tax.grandfathering`, obligation `exact_value`), then:
`python3 scripts/formal/generate_formal_cases.py && python3 scripts/formal/check_formal_scenario_registry.py`
Expected: `112/112 scenarios registered (Lean: 112, Kani: 112)`.

- [ ] **Step 6: Prove and bounded-check**

Run: `cd backend-rs/formal/lean && lake build --wfail && lake env leanchecker`
Run: `cd backend-rs && cargo kani --package portfolio-formal --harness 'scenario_compliance_' --output-format terse --jobs 2`
Expected: build clean; all `scenario_compliance_*` SUCCESSFUL.

- [ ] **Step 7: Commit**

```bash
git add backend-rs/crates/portfolio-core/tests/tax_compliance_test.rs backend-rs/formal/scenarios/tax_compliance backend-rs/formal/lean backend-rs/crates/portfolio-formal/src scripts/formal/generate_formal_cases.py
git commit -m "feat(formal): certify debt/CII, anchor, post-budget and missing-FMV grandfathering branches"
```

### Task 7 (B7): Enforce obligation evidence and backfill the invariant entries

**Files:**
- Modify: `scripts/formal/check_formal_scenario_registry.py`
- Modify: `backend-rs/formal/scenarios/manifest.json`
- Modify: `backend-rs/formal/lean/PortfolioSpec/CrossDomain.lean`, `backend-rs/formal/lean/PortfolioSpec/Security.lean` (create), `backend-rs/formal/lean/PortfolioSpec.lean`
- Modify: `backend-rs/crates/portfolio-formal/src/scenarios/{xray,cross_domain}.rs`

**Interfaces:**
- `evidence: {strength: "universal"|"concrete", lean: [str], kani: [str], kernel?: str}`; optional `reclassified_from: str`.
- New Lean theorems: `PortfolioSpec.CrossDomain.cascadingDelete_removesAllOwned`, `PortfolioSpec.Security.catalog_isins_unique`.
- New Kani harnesses: `property_profile_deletion_cascade_bounded`, `property_catalog_integrity_bounded`, `property_catalog_resolution_precedence`.

- [ ] **Step 1: Extend the self-test first**

Mutations: missing evidence on an `invariant`; `strength: universal` with a theorem that has no parameters; `kani` name that does not exist; evidence on an `exact_value` entry. Run `--self-test`, expect failure.

- [ ] **Step 2: Implement `validate_evidence(manifest, lean_root, kani_root) -> list[str]`**

Rules exactly as the design §B2: existence, parameterised theorem for invariants, `kani::any()` in the cited harness for invariants, kernel reference when `kernel` is set, no evidence on `exact_value`, `reclassified_from` required on reclassifications.

- [ ] **Step 3: Add the two Lean theorems**

`CrossDomain.lean`:

```lean
theorem cascadingDelete_removesAllOwned (profiles : List Profile) (target owner : Nat)
    (h : profiles.get? target = some owner) :
    ownedBy owner (cascadingDelete target profiles) = [] := by
  induction profiles with
  | nil => simp_all
  | cons head tail ih => -- case analysis on head, using the existing deletion lemmas in this file
    ...
```

The builder completes the proof by induction with the `List` lemmas already used in the file. No `sorry`, placeholder tactic, or axiom may remain in the committed file.

`Security.lean` imports `PortfolioSpec.Generated.SecurityCatalog` and proves:

```lean
theorem catalog_isins_unique : sebiTopEquities.map (·.isin) |>.Nodup := by decide
```

- [ ] **Step 4: Add the three Kani harnesses**

- `property_profile_deletion_cascade_bounded`: symbolic small profile list encoded as bounded arrays; assert deleted target and all owned profiles are gone and nothing else is deleted.
- `property_catalog_integrity_bounded`: iterate `portfolio_core::xray::security_master::SEBI_TOP_EQUITIES` (pure data; `cfg(kani)` only) asserting non-empty and unique ISIN/symbol/name.
- `property_catalog_resolution_precedence`: an 8-entry synthetic catalog with symbolic presence of ISIN/symbol/name; assert precedence order.

- [ ] **Step 5: Backfill the manifest**

For every `invariant` entry (the original 4 plus the 5 new wrapper invariants from B5), fill `evidence` from the design §B2 table plus existing theorems (`normalizeAllocation_ratio_sum`, `property_xray_normalize_four`, `resolveCatalogIndex_none`, …). For each `guardrail`, cite a domain theorem when one exists (`xirrGuard_*`, `exitLoad_*`, `harvestCap_*`, `itr_quarterly_mismatch_guard`, `tableF_sum_equals_annual_gain`) with `strength: universal`, otherwise cite the generated concrete pair with `strength: concrete`. Any entry that can cite neither gets `obligation: exact_value` and `reclassified_from`.

- [ ] **Step 6: Verify**

Run: `python3 scripts/formal/check_formal_scenario_registry.py --self-test && python3 scripts/formal/check_formal_scenario_registry.py`
Expected: pass, `112/112 scenarios registered`.
Run: `cd backend-rs/formal/lean && lake build --wfail && lake env leanchecker`
Run: `cd backend-rs && cargo kani --package portfolio-formal --harness property_ --output-format terse --jobs 2`
Expected: all property harnesses SUCCESSFUL.

- [ ] **Step 7: Commit**

```bash
git add scripts/formal/check_formal_scenario_registry.py backend-rs/formal backend-rs/crates/portfolio-formal/src
git commit -m "feat(formal): enforce obligation evidence and backfill invariant citations"
```

### Task 8 (B8): Generator `--root` and `--self-test`

**Files:**
- Modify: `scripts/formal/generate_formal_cases.py`, `backend-rs/scripts/verify-formal.sh`

**Interfaces:**
- Produces: `main(--root PATH, --self-test)`; `--root` rebases every repo-relative path (manifest, fixture, generated output).

- [ ] **Step 1: Refactor path resolution**

Replace module-level `REPO_ROOT`-derived constants used by `render_outputs`/`compare_with_committed` with a `Paths` object built from `--root` (default: the repository root). `main` passes it through; existing behaviour is unchanged.

- [ ] **Step 2: Implement `--self-test`**

Using `tempfile.TemporaryDirectory`, copy the manifest and its referenced fixtures with the same relative layout, then assert:
(a) flipping one expected value in a temp fixture makes `--check` exit non-zero and mention the scenario id;
(b) deleting one generated line from a temp generated file makes `--check` exit non-zero;
(c) a scenario with an unknown domain makes the generator exit non-zero with a message containing the domain;
(d) every manifest scenario id appears exactly once in each generated text.

- [ ] **Step 3: Wire into the pipeline**

In `verify-formal.sh`, after the `--check` stage add:

```bash
echo "▶ Generator Self-Test"
python3 scripts/formal/generate_formal_cases.py --self-test
```

- [ ] **Step 4: Run**

Run: `python3 scripts/formal/generate_formal_cases.py --self-test && python3 scripts/formal/generate_formal_cases.py --check`
Expected: self-test passes; drift check passes.

- [ ] **Step 5: Commit**

```bash
git add scripts/formal/generate_formal_cases.py backend-rs/scripts/verify-formal.sh
git commit -m "test(formal): add semantic self-test and --root support to the generator"
```

### Task 9 (B9): Documentation and dependency cleanup

**Files:**
- Modify: `backend-rs/formal/README.md`, `AGENTS.md`, `CONTRIBUTING.md`
- Modify: `backend-rs/crates/portfolio-formal/Cargo.toml` (comment only)

- [ ] **Step 1: Update the README matrix**

112/112 total; wrapper suite row; obligation table with `strength`; source coverage policy; statutory SSOT section.

- [ ] **Step 2: Update AGENTS.md §4 and CONTRIBUTING**

Add: statutory constants come from the JSON; obligation evidence rules; coverage policy; generator self-test.

- [ ] **Step 3: Document the remaining `portfolio-core` dependency**

In `portfolio-formal/Cargo.toml` add a comment: used only for pure catalog data under `cfg(kani)`. (The dependency cannot be dropped now that `property_catalog_integrity_bounded` uses `SEBI_TOP_EQUITIES`.)

- [ ] **Step 4: Stage gate**

Run: `bash backend-rs/scripts/verify-formal.sh all` and `cd backend-rs && cargo test -p portfolio-exact -p portfolio-core`
Expected: all green.

- [ ] **Step 5: Commit**

```bash
git add backend-rs/formal/README.md AGENTS.md CONTRIBUTING.md backend-rs/crates/portfolio-formal/Cargo.toml
git commit -m "docs(formal): document statutory SSOT, evidence rules and source coverage policy"
```

---

## Stage A – Kani property hardening

### Task 10 (A1): Rounding and money properties on the Rust kernel

**Files:**
- Modify: `backend-rs/crates/portfolio-formal/src/arithmetic_harness.rs`

**Interfaces:**
- Consumes: `portfolio_exact::arithmetic::{round_div_nearest_even, nav_times_units, apply_rate, Rate}`.
- Produces: `property_rounding_error_bound`, `property_rounding_tie_even`, `property_rounding_monotone`, `property_nav_times_units_error_bound`.

- [ ] **Step 1: Write `property_rounding_error_bound`**

```rust
#[kani::proof]
fn property_rounding_error_bound() {
    let num: i32 = kani::any();
    let den: u16 = kani::any();
    kani::assume(den >= 1 && den <= 1000);
    let result = round_div_nearest_even(i128::from(num), i128::from(den)).unwrap();
    let error = (i128::from(num) - i128::from(den) * result).abs();
    assert!(2 * error <= i128::from(den));
}
```

- [ ] **Step 2: Write `property_rounding_tie_even`**

Even `den: u16 ∈ 2..=1000`, `q: i16 ∈ -1000..=1000`, `num = i128::from(q) * i128::from(den) + i128::from(den / 2)`; assert the result is even and `2 * (num - den*result).abs() == den`.

- [ ] **Step 3: Write `property_rounding_monotone`**

`n1 ≤ n2 : i16`, `den: u16 ∈ 1..=1000`; assert `round(n1) ≤ round(n2)`.

- [ ] **Step 4: Write `property_nav_times_units_error_bound`**

`units, nav : i32` assumed `0..=1_000_000`; assert `2*(units*nav − 10^6*r).abs() ≤ 10^6`.

- [ ] **Step 5: Delete the old weak harnesses**

Remove `kani_arithmetic_rounding` and `kani_arithmetic_money`; their concrete tie cases already live in `portfolio-exact/tests/arithmetic_test.rs`.

- [ ] **Step 6: Run**

Run: `cd backend-rs && cargo kani --package portfolio-formal --harness property_rounding --harness property_nav_times_units --output-format terse`
Expected: all SUCCESSFUL.

- [ ] **Step 7: Commit**

```bash
git add backend-rs/crates/portfolio-formal/src/arithmetic_harness.rs
git commit -m "test(kani): prove rounding error bound, tie-to-even and monotonicity on the Rust kernel"
```

### Task 11 (A2): Classification cutoff property

**Files:**
- Modify: `backend-rs/crates/portfolio-formal/src/scenarios/tax_rules.rs`

**Interfaces:**
- Consumes: `portfolio_exact::tax::classify(is_equity, buy, sell, slab) -> Result<ClassificationResult, _>`, `portfolio_exact::date::days_in_month`.
- Produces: `property_classification_cutoffs`.

- [ ] **Step 1: Write the failing harness skeleton**

```rust
#[kani::proof]
fn property_classification_cutoffs() {
    let year: i16 = kani::any();
    let month: u8 = kani::any();
    let day: u8 = kani::any();
    kani::assume(year >= 2015 && year <= 2030);
    kani::assume(month >= 1 && month <= 12);
    let dim = days_in_month(i32::from(year), month).unwrap();
    kani::assume(day >= 1 && day <= dim);
    let is_equity: bool = kani::any();
    let buy = CivilDate::new(i32::from(year), month, day);
    let result = classify(is_equity, buy, buy, Rate { numerator: 3, denominator: 10 }).unwrap();
    // boundary facts pinned below
}
```

- [ ] **Step 2: Pin the boundary assertions**

For fixed sell dates: `2024-07-22` vs `2024-07-23` must differ for equity (pre/post Budget rate); for fixed buy dates `2023-03-31` vs `2023-04-01` on a debt holding the section must switch to `Sec50AA`; `section_kind` → expected `Rate` table consistency for all results; `holding_days` equals `days_between(buy, sell).unwrap()`.

- [ ] **Step 3: Run**

Run: `cd backend-rs && cargo kani --package portfolio-formal --harness property_classification_cutoffs --output-format terse`
Expected: SUCCESSFUL.

- [ ] **Step 4: Commit**

```bash
git add backend-rs/crates/portfolio-formal/src/scenarios/tax_rules.rs
git commit -m "test(kani): pin classification cutoff boundaries on valid calendar dates"
```

### Task 12 (A3): Advance-tax quarter partition and ITR Table F symmetry

**Files:**
- Modify: `backend-rs/crates/portfolio-formal/src/scenarios/tax_rules.rs`

**Interfaces:**
- Consumes: `portfolio_exact::date::advance_tax_quarter(CivilDate) -> AdvanceTaxQuarter`, `portfolio_exact::tax::advance::{table_f_totals, …}` and `portfolio_exact::tax::itr::check_itr_invariants`.
- Produces: `property_advance_tax_quarter_partition`, `property_itr_table_f_symmetry`.

- [ ] **Step 1: `property_advance_tax_quarter_partition`**

Symbolic valid date 2020–2030 (via `days_in_month`); assert the quarter is one of the five variants, and that walking every day of a symbolic year yields a non-decreasing quarter sequence with exactly the documented boundaries: 15/16-Jun, 22/23-Jul, 15/16-Sep, 15/16-Dec, 15/16-Mar.

- [ ] **Step 2: `property_itr_table_f_symmetry`**

Symbolic list of 1–3 gain points with values `-1000..=1000`; assert the Table F quarter totals sum to the annual net gain and each quarter equals the sum of its points.

- [ ] **Step 3: Run**

Run: `cd backend-rs && cargo kani --package portfolio-formal --harness property_advance_tax --harness property_itr_table_f --output-format terse`
Expected: SUCCESSFUL.

- [ ] **Step 4: Commit**

```bash
git add backend-rs/crates/portfolio-formal/src/scenarios/tax_rules.rs
git commit -m "test(kani): prove advance-tax quarter partition and Table F symmetry"
```

### Task 13 (A4): Widen loss set-off, harvest and exit-load properties

**Files:**
- Modify: `backend-rs/crates/portfolio-formal/src/scenarios/tax_rules.rs`

- [ ] **Step 1: Widen `property_loss_set_off_bounds`**

Replace the current assumptions with `stcg, ltcg, stcl, ltcl : i32` over `-1_000_000..=1_000_000` (documented next to the harness) and add: no gain is created (output ≤ inputs when inputs ≤ 0), losses are conserved (sum of offsets = applied loss), and LTCG never offsets STCG.

- [ ] **Step 2: Widen `property_harvest_cap_bounds` and `property_exit_load_nonnegative`**

Use `i32` amounts up to `1_000_000_000`, days `0..=2_000`; add exit-load tier ordering (later redemption day ⇒ load ≤ earlier tier) and harvest cap ≤ remaining exemption.

- [ ] **Step 3: Run and commit**

Run: `cd backend-rs && cargo kani --package portfolio-formal --harness property_loss --harness property_harvest --harness property_exit_load --output-format terse`
Expected: SUCCESSFUL.

```bash
git add backend-rs/crates/portfolio-formal/src/scenarios/tax_rules.rs
git commit -m "test(kani): widen and strengthen loss set-off, harvest and exit-load properties"
```

### Task 14 (A5): FIFO conservation at wider bounds

**Files:**
- Modify: `backend-rs/crates/portfolio-formal/src/scenarios/holdings.rs`

- [ ] **Step 1: Widen `property_fifo_conservation`**

Units up to `1_000_000`, 4 lots, requested up to total; assert `remaining + depleted == acquired` per lot and in total, and remaining ≥ 0.

- [ ] **Step 2: Set unwind from capacity**

`#[kani::unwind(24)]` with a comment tying it to `MAX_TRANSACTIONS`/`MAX_DEPLETIONS` in `cross_domain.rs`.

- [ ] **Step 3: Run and commit**

Run: `cd backend-rs && cargo kani --package portfolio-formal --harness property_fifo --output-format terse`
Expected: SUCCESSFUL within a few seconds.

```bash
git add backend-rs/crates/portfolio-formal/src/scenarios/holdings.rs
git commit -m "test(kani): widen FIFO conservation property"
```

### Task 15 (A6): Date clamp and ELSS lock-in boundary properties

**Files:**
- Modify: `backend-rs/crates/portfolio-formal/src/scenarios/timeline.rs`, `backend-rs/crates/portfolio-formal/src/scenarios/tax_rules.rs`

**Interfaces:**
- Consumes: `portfolio_exact::date::{add_months, days_in_month, elss_lock_in_expiry}`.
- Produces: `property_dates_add_months_clamp`, `property_elss_lock_in_boundary`.

- [ ] **Step 1: `property_dates_add_months_clamp`**

Symbolic valid date (day from `days_in_month`), offset `-24..=24`; assert `add_months` is `Ok` and the result is a valid date (`day ≤ days_in_month(result)`), and that a Feb-29 input plus 12 months lands on Feb 28 (or 29) per the kernel's clamp rule.

- [ ] **Step 2: `property_elss_lock_in_boundary`**

Symbolic purchase date; `as_of = expiry − 1 day` ⇒ locked, `as_of = expiry` ⇒ unlocked (using `is_lot_locked`).

- [ ] **Step 3: Run and commit**

Run: `cd backend-rs && cargo kani --package portfolio-formal --harness property_dates --harness property_elss --output-format terse`
Expected: SUCCESSFUL.

```bash
git add backend-rs/crates/portfolio-formal/src/scenarios/timeline.rs backend-rs/crates/portfolio-formal/src/scenarios/tax_rules.rs
git commit -m "test(kani): prove date clamping and ELSS lock-in boundaries"
```

### Task 16 (A7): Timeline properties on real calendar days

**Files:**
- Modify: `backend-rs/crates/portfolio-formal/src/scenarios/timeline.rs`

- [ ] **Step 1: Replace `day ≤ 28` assumptions**

In `property_timeline_transaction_override` and `property_timeline_recent_window`, derive `day` from `days_in_month(year, month)`.

- [ ] **Step 2: Extend the recent window**

Try `offset ∈ 0..=90` with `#[kani::unwind(96)]`. If the harness exceeds 60 s, reduce to `0..=30` and document why next to the harness (Lean carries the universal 90-day claim).

- [ ] **Step 3: Run and commit**

Run: `cd backend-rs && cargo kani --package portfolio-formal --harness property_timeline --output-format terse`
Expected: SUCCESSFUL.

```bash
git add backend-rs/crates/portfolio-formal/src/scenarios/timeline.rs
git commit -m "test(kani): use real calendar days in timeline properties"
```

### Task 17 (A8): X-Ray wide weights and catalog properties

**Files:**
- Modify: `backend-rs/crates/portfolio-formal/src/scenarios/xray.rs`

- [ ] **Step 1: Widen `property_xray_overlap_bounds_symmetry_self`**

Weights `0..=1_000_000`; keep symmetry, bounds and self-overlap assertions; add the empty-list case (`overlap([], []) == 0`).

- [ ] **Step 2: Widen `property_xray_basis_point_sum`**

Weights `0..=1_000_000`, sum positive; assert the distributed basis points sum exactly to the target.

- [ ] **Step 3: Run and commit**

Run: `cd backend-rs && cargo kani --package portfolio-formal --harness property_xray --output-format terse`
Expected: SUCCESSFUL.

```bash
git add backend-rs/crates/portfolio-formal/src/scenarios/xray.rs
git commit -m "test(kani): widen X-Ray weight bounds and zero-weight cases"
```

### Task 18 (A9): Unwind policy from capacity constants

**Files:**
- Modify: `scripts/formal/generate_formal_cases.py`
- Generated: `generated_scenarios.rs`

- [ ] **Step 1: Compute unwind in the generator**

Add `UNWIND_DEPTH = 2 * 16 + 8` next to the existing capacity constants used by the holdings template (the Python mirror of `MAX_TRANSACTIONS = 16`), and emit `#[kani::unwind(40)]` on every generated harness that has a loop annotation today.

- [ ] **Step 2: Regenerate and verify**

Run: `python3 scripts/formal/generate_formal_cases.py && python3 scripts/formal/generate_formal_cases.py --check`
Expected: drift check passes; `grep -c 'kani::unwind(40)' backend-rs/crates/portfolio-formal/src/generated_scenarios.rs` equals the number of annotated harnesses.

- [ ] **Step 3: Run the Kani suite and commit**

Run: `cd backend-rs && cargo kani --package portfolio-formal --output-format terse --jobs 2`
Expected: 118+ harnesses SUCCESSFUL.

```bash
git add scripts/formal/generate_formal_cases.py backend-rs/crates/portfolio-formal/src/generated_scenarios.rs
git commit -m "test(kani): derive generated unwind depth from kernel capacity constants"
```

### Task 19 (A10): Budget measurement and anti-trivial-harness check

**Files:**
- Modify: `backend-rs/scripts/verify-formal.sh`
- Modify: `backend-rs/crates/portfolio-core/tests/architecture_invariants_test.rs`

- [ ] **Step 1: Time the Kani stage**

Wrap the Kani invocation with `SECONDS=0`, print `Kani wall time: ${SECONDS}s`, warn above 360 s, and `exit 1` above `KANI_MAX_SECONDS` (default 900, read from the environment).

- [ ] **Step 2: Add the architecture check**

New test `test_archunit_kani_property_harnesses_assert_values`: for every `#[kani::proof]` function in `portfolio-formal` that contains `kani::any`, require the body to contain at least one `assert_eq!` or an `assert!` with a comparison operator; fail with the harness name otherwise.

- [ ] **Step 3: Run and commit**

Run: `cd backend-rs && cargo test -p portfolio-core --test architecture_invariants_test`
Expected: PASS.

```bash
git add backend-rs/scripts/verify-formal.sh backend-rs/crates/portfolio-core/tests/architecture_invariants_test.rs
git commit -m "test(formal): time the Kani budget and forbid assertion-free property harnesses"
```

---

## Stage C – Refinement

### Task 20 (C1): Observation encoding, corpus generator, arithmetic corpus

**Files:**
- Create: `backend-rs/formal/refinement/README.md`, `scripts/formal/generate_refinement_vectors.py`
- Generated: `backend-rs/formal/refinement/vectors.json`, `backend-rs/crates/portfolio-exact/tests/refinement_vectors.rs`

**Interfaces:**
- Case schema: `{ "id": "arith.0001", "kernel": "arithmetic", "inputs": [num, den], "observations": [r] }`; generated artifacts carry the same ids. Observations are filled by the Rust runner in Task C2.
- Produces: `python3 scripts/formal/generate_refinement_vectors.py [--check]`.

- [ ] **Step 1: Write the encoding README**

Document: bool → 0/1; Option → 0 | 1,value; enum → 1-based ordinal via explicit matches on both sides; struct → declaration order; list → length then elements; every case's observations are the Rust kernel output, never hand-written.

- [ ] **Step 2: Write the generator with deterministic seeds**

`random.Random(0xC0FFEE)`; 200 arithmetic cases mixing `(0,1)`, `(±1,2)`, `(±5,2)`, `(±7,2)`, `(25,10)`, `(i32::MAX, 1000)`-style boundaries with random `num ∈ i32`, `den ∈ 1..=1000`.

- [ ] **Step 3: Emit the two files and `--check`**

Rust file: `pub static ARITHMETIC_IDS: &[&str] = &[...];` and `pub static ARITHMETIC_CASES: &[(i128, i128)] = &[...];`. `vectors.json` carries ids, kernel and inputs; the Lean side is emitted in Task C2 from these vectors plus the Rust observations. `--check` diffs both generated files against disk.

- [ ] **Step 4: Generate and run**

Run: `python3 scripts/formal/generate_refinement_vectors.py && python3 scripts/formal/generate_refinement_vectors.py --check`
Expected: writes the two files; check passes.

- [ ] **Step 5: Commit**

```bash
git add backend-rs/formal/refinement scripts/formal/generate_refinement_vectors.py backend-rs/crates/portfolio-exact/tests/refinement_vectors.rs
git commit -m "feat(formal): add refinement observation encoding and arithmetic vector corpus"
```

### Task 21 (C2): Rust refinement runner, Lean certificates, staleness gate

**Files:**
- Create: `backend-rs/crates/portfolio-exact/tests/refinement_runner.rs`, `scripts/formal/generate_refinement_lean.py`, `backend-rs/formal/lean/PortfolioSpec/RefinementSupport.lean`, `backend-rs/formal/refinement/rust_results.txt`
- Generated: `backend-rs/formal/lean/PortfolioSpec/Generated/RefinementVectors.lean`, `backend-rs/formal/lean/PortfolioSpec/Generated/Refinement.lean`
- Modify: `backend-rs/formal/lean/PortfolioSpec.lean`, `backend-rs/scripts/verify-formal.sh`

**Interfaces:**
- Runner output format: `REFINE|<id>|<observation>,<observation>` one line per case, sorted by id.
- `python3 scripts/formal/generate_refinement_lean.py --emit | --check --rust-results <path>`.

- [ ] **Step 1: Write the runner**

```rust
include!("refinement_vectors.rs");

#[test]
#[ignore = "run by verify-formal.sh"]
fn emit_refinement_observations() {
    for (id, (num, den)) in ARITHMETIC_IDS.iter().zip(ARITHMETIC_CASES.iter()) {
        let result = portfolio_exact::arithmetic::round_div_nearest_even(*num, *den)
            .expect("in-domain refinement case");
        println!("REFINE|{id}|{result}");
    }
}
```

(The vectors file must therefore also carry `ARITHMETIC_IDS`; update C1's emitter accordingly.)

- [ ] **Step 2: Write `generate_refinement_lean.py` and the support encoders**

Create `PortfolioSpec/RefinementSupport.lean` (hand-written) with the canonical encoders (`encodeRate`, `encodeOptionCivilDate`, `encodeClassification`, …) as `def … : … → List Int`. The generated `Refinement.lean` imports it and emits per kernel one aggregate theorem over the Rust observations:

```lean
theorem refine_arithmetic :
    (arithmeticCases.map fun (num, den, expected) =>
      decide (roundDivEven num den (by decide) == expected)).all id = true := by decide
```

`RefinementVectors.lean` defines `arithmeticCases : List (Int × Int × Int)` where the third component is the Rust observation; both Lean files are written by `generate_refinement_lean.py --emit` from `vectors.json` plus the runner output, and `--check` validates both against fresh results. Nothing is hand-written.

- [ ] **Step 3: Add the staleness gate to `verify-formal.sh` (lean mode)**

```bash
echo "▶ Refinement Staleness Gate"
TMP_RESULTS="$(mktemp)"
(cd backend-rs && cargo test -p portfolio-exact --test refinement_runner -- --ignored --nocapture) | grep '^REFINE|' | sort > "${TMP_RESULTS}"
python3 scripts/formal/generate_refinement_lean.py --check --rust-results "${TMP_RESULTS}"
rm -f "${TMP_RESULTS}"
```

- [ ] **Step 4: Emit, build, and demonstrate the gate**

Run: `python3 scripts/formal/generate_refinement_lean.py --emit`, `bash backend-rs/scripts/verify-formal.sh lean` → pass.
Then temporarily perturb one kernel return value by +1, rerun the gate → it MUST fail with the case id; revert the perturbation. Record the evidence in the PR description.

- [ ] **Step 5: Commit**

```bash
git add backend-rs/crates/portfolio-exact/tests/refinement_runner.rs scripts/formal/generate_refinement_lean.py backend-rs/formal/refinement/rust_results.txt backend-rs/formal/lean backend-rs/scripts/verify-formal.sh
git commit -m "feat(formal): kernel-checked Lean refinement certificates with a staleness gate"
```

### Task 22 (C3): Extend the corpus to dates and classification

**Files:**
- Modify: `scripts/formal/generate_refinement_vectors.py`, `backend-rs/formal/lean/PortfolioSpec/Generated/RefinementVectors.lean`, `backend-rs/crates/portfolio-exact/tests/refinement_vectors.rs`, `backend-rs/crates/portfolio-exact/tests/refinement_runner.rs`, `scripts/formal/generate_refinement_lean.py`

- [ ] **Step 1: Dates (100 cases)**

Inputs `(year, month, day, months_offset)` valid via `days_in_month`, offset `-24..=24`; observations encode `add_months` (Ok → tag 1 + y, m, d; Err → 0). Include all Feb-29 years 2020–2028 ± 12/24 months.

- [ ] **Step 2: Classification (100 cases)**

Inputs `(is_equity, buy, sell, slab_num, slab_den)` across cutoff dates ±1 day and holding-period boundaries; observations encode holding kind, tax kind, section, rate, holding days.

- [ ] **Step 3: Regenerate, run the gate, commit**

Run: `python3 scripts/formal/generate_refinement_vectors.py && bash backend-rs/scripts/verify-formal.sh lean`
Expected: Lean build passes with the new aggregate theorems.

```bash
git add scripts/formal/generate_refinement_vectors.py backend-rs/formal backend-rs/crates/portfolio-exact/tests
git commit -m "feat(formal): refine date and classification models against the Rust kernels"
```

### Task 23 (C4): Extend the corpus to grandfathering, loss set-off, advance tax, performance guards

**Files:** same set as C3.

- [ ] **Step 1: Grandfathering (100 cases)**

Inputs include equity/debt, anchor, bonus, FMV present/absent, CII years in and out of the table; observations encode deemed cost, gain, tax kind, section, rate, cess, estimated tax.

- [ ] **Step 2: Loss set-off (50), advance-tax quarter (50), performance guards (50)**

Set-off observations encode post-offset STCG/LTCG; quarter encodes the variant; performance encodes the XIRR guard decision, min/max rates and the post-tax value for bounded inputs.

- [ ] **Step 3: Regenerate, run the gate, commit**

Run: `python3 scripts/formal/generate_refinement_vectors.py && bash backend-rs/scripts/verify-formal.sh all`
Expected: all green within the Kani budget.

```bash
git add scripts/formal/generate_refinement_vectors.py backend-rs/formal backend-rs/crates/portfolio-exact/tests
git commit -m "feat(formal): refine tax, advance-tax and performance guard models"
```

### Task 24 (C5): Adapter conformance proptests for tax modules

**Files:**
- Modify: `backend-rs/crates/portfolio-core/src/tax/grandfathering.rs`, `tax/mod.rs`, `tax/rules.rs`

**Interfaces:**
- Compares: `compute_deemed_cost_exact` vs `compute_deemed_cost_legacy`; `verify_itr_invariants_exact` vs `verify_itr_invariants_legacy`; `build_advance_tax_matrix_exact` vs `build_advance_tax_matrix_legacy`; `build_section_totals_exact` vs `build_section_totals_legacy`; `apply_capital_loss_set_off_with_slab_exact` vs `…_legacy`; `get_exit_load_exact` vs `get_exit_load_legacy`; `simulate_lot_exact` vs its legacy counterpart.

- [ ] **Step 1: Shared strategy helpers**

In each module's `#[cfg(test)] mod tests` add a local strategy: valid dates 2000–2030, `Decimal` amounts from integer paise `-10^9..=10^9` (3 dp max), units/nav 4 dp. Assert the exact path returned `Some`/`Ok` before comparing.

- [ ] **Step 2: Write the proptests**

`proptest! { #![proptest_config(ProptestConfig { cases: 256, ..Default::default() })] }`; on mismatch, `prop_assert_eq!` prints the input. Compare numeric fields and the produced enum/string fields exactly.

- [ ] **Step 3: Run**

Run: `cd backend-rs && cargo test -p portfolio-core --lib -- proptest_conformance`
Expected: PASS. Any failure is a blocking finding handled under design §C7 (record, report, do not skip).

- [ ] **Step 4: Commit**

```bash
git add backend-rs/crates/portfolio-core/src/tax
git commit -m "test(core): proptest exact-vs-legacy conformance for tax adapters"
```

### Task 25 (C6): Adapter conformance proptests for X-Ray, holdings, performance, worker

**Files:**
- Modify: `backend-rs/crates/portfolio-core/src/xray/{overlap,allocation,hierarchy}.rs`, `holdings/lot.rs`, `performance/{metrics,xirr}.rs`, `backend-rs/crates/portfolio-worker/src/jobs/timeline_policy.rs`

**Interfaces:**
- Compares: `try_calculate_fund_overlap_exact` vs `calculate_fund_overlap_legacy`; `try_normalize_four_exact` vs `normalize_legacy`; `try_aggregate_market_cap_exact` vs `aggregate_market_cap_legacy`; `try_aggregate_asset_allocation_exact` vs `aggregate_asset_allocation_legacy`; `distribute_basis_points` vs `distribute_basis_points_legacy`; `process_fifo_lots_with_kernel` vs `process_fifo_lots_with_decimal_fallback`; `calculate_absolute_return_legacy` vs production; `legacy_short_duration_fallback` vs the exact guard; `is_checkpoint_date` vs `is_checkpoint_date_legacy` (and first/last).

- [ ] **Step 1–2: Write the proptests**

Same 256-case seeded pattern. Holdings inputs: 1–8 non-synthetic transactions (`Addition`/`Redemption`), units ≤ 10^6; worker inputs: all valid dates 2000–2030 including month ends and leap days.

- [ ] **Step 3: Run**

Run: `cd backend-rs && cargo test -p portfolio-core --lib -- proptest_conformance && cargo test -p portfolio-worker --lib -- proptest_conformance`
Expected: PASS (or a blocking divergence report).

- [ ] **Step 4: Commit**

```bash
git add backend-rs/crates/portfolio-core/src/xray backend-rs/crates/portfolio-core/src/holdings backend-rs/crates/portfolio-core/src/performance backend-rs/crates/portfolio-worker/src/jobs/timeline_policy.rs
git commit -m "test(core,worker): proptest exact-vs-legacy conformance for X-Ray, FIFO, performance and timeline"
```

### Task 26 (C7): Pipeline, CI and documentation close-out

**Files:**
- Modify: `backend-rs/scripts/verify-formal.sh`, `.github/workflows/e2e.yml`, `backend-rs/formal/README.md`, `AGENTS.md`, `CONTRIBUTING.md`

- [ ] **Step 1: Finalise the pipeline order**

Generator `--check` → generator self-test → registry self-test → registry gate → refinement vectors `--check` → Rust refinement runner + refinement `--check` → Lean scan/build/leanchecker → timed Kani.

- [ ] **Step 2: Update CI**

In `.github/workflows/e2e.yml`'s `formal-verification` job add the generator self-test and the refinement runner steps before `verify-formal.sh kani`; keep the main `test` job on `--skip-formal`.

- [ ] **Step 3: Update docs**

README matrix and refinement section; AGENTS.md §4 gains the refinement and evidence rules; CONTRIBUTING gains the commands.

- [ ] **Step 4: Full gate**

Run: `bash backend-rs/scripts/verify-formal.sh all`
Run: `cd backend-rs && cargo test -p portfolio-exact -p portfolio-core -p portfolio-worker`
Expected: everything green; Kani wall time printed and under budget.

- [ ] **Step 5: Commit**

```bash
git add backend-rs/scripts/verify-formal.sh .github/workflows/e2e.yml backend-rs/formal/README.md AGENTS.md CONTRIBUTING.md
git commit -m "ci(formal): wire refinement and self-tests into the pipeline and document the hardened layer"
```
