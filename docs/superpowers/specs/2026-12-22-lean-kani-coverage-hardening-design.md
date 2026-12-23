# Design: Lean/Kani Coverage Hardening (Stages B → A → C)

**Date:** 2026-12-22
**Status:** Draft for review
**Extends:** [2026-12-21-lean-kani-scenario-verification-design.md](2026-12-21-lean-kani-scenario-verification-design.md) (the formal layer landed as PR #70)

---

## 1. Intent and the why

The formal layer is green: 102/102 scenarios registered, the generator drift check passes, Lean builds in CI, and the full 118-harness Kani suite passes locally (118/118 verified, ~6 min with `--jobs 2`). The problem is **what those artifacts actually establish**, not whether they run.

The audit of PR #70 found that Lean and Kani verify two hand-written, parallel models, and the only mechanical link between them is the 102 concrete scenario values. Where the two models diverge outside those points, both sides still pass. Several statutory branches, the hardest calendar cases, and the production adapters have no formal coverage at all, and some obligation labels claim more than their artifacts prove.

This design closes those gaps in three stages, chosen by the human partner:

- **Stage B** – structural hardening: remove silent drift and blind spots from the registry, constants, and generator.
- **Stage A** – property hardening: give the Rust kernels the same universal properties Lean already proves for its models.
- **Stage C** – refinement: mechanically tie the Lean model and the Rust kernel together on a shared vector corpus, and pin the adapters with conformance property tests.

## 2. Goals, non-goals, anti-goals

### Goals

- One canonical source for every statutory constant the Lean models and Rust kernels share (dates, CII table, tax rates, cess, 112A exemption limits); both sides generated from it, drift impossible.
- The manifest's `obligation` class is enforced against the artifacts: `invariant` entries must cite a universal Lean theorem and a symbolic Kani harness; unprovable labels are reclassified, not left to rot.
- Every integration-test file in the workspace is either registered in the scenario inventory or explicitly excluded with a reason and a pinned native-test count, so a new suite fails the gate until classified.
- The statutory branches that no scenario reaches today (debt/CII-indexed grandfathering, anchor bypass, post-Budget debt, missing FMV) are certified.
- The generator has a semantic self-test that proves a mutated fixture value or a dropped assertion is caught.
- Kani harnesses mirror each Lean universal theorem on the Rust kernels, with calendar-realistic bounds (month ends, leap days, valid days from `days_in_month`) instead of toy ranges and `day ≤ 28`.
- A differential refinement gate executes the Lean model and the Rust kernel on the same generated vectors and requires agreement, with the comparison itself kernel-checked by Lean (`by decide`), not eyeballed.
- Wrapper adapters get seeded proptest conformance checks (exact path vs legacy decimal path) for every module that has an exact path.
- All existing oracles, tolerances, fixture expected values, and parity thresholds stay byte-identical.

### Non-goals

- Proving XIRR solver convergence or floating-point equivalence; XIRR stays a guardrail obligation.
- Extracting the Rust kernels into Lean (no Aeneas, no rust-semantics), or adding Mathlib.
- Formally verifying SQL, HTTP, auth, CLI I/O, frontend, or mobile.
- Exhaustive adapter equivalence proof: adapters get differential conformance *tests*, not proofs.
- Proving the generator or Python tooling correct; they get mutation-style self-tests.

### Anti-goals

- Adding Kani harnesses that only assert `is_ok()` or otherwise restate the implementation.
- Widening symbolic bounds until the no-decimal budget rule is violated or the suite exceeds its time budget.
- Making an `invariant` label pass by citing an unrelated helper lemma.
- Registering a suite without formal cases, or excluding one without a checked reason.
- Hand-writing expected values into the refinement corpus; expected observations must come from executing the real Rust kernel, and Lean must check them.
- Changing any oracle expected value or tolerance to make a stage pass.

## 3. Constraints

- **Kani no-decimal budget rule** (AGENTS.md §4): harnesses never reach `rust_decimal`, `chrono`, `serde`, formatting/allocation, or unbounded loops; full suite ~6 min with `--jobs 2`.
- **Oracle prohibition:** no edits to `proptests.rs`, `tax_oracle_test.rs`, `fixtures/golden_tax_vectors.json`, or parity fixtures to satisfy formal checks.
- **Hermetic verification:** every stage runs locally via `backend-rs/scripts/verify.sh` and in CI's dedicated `formal-verification` job; `--skip-formal` remains for the main test job.
- **No PII / synthetic data only.**
- **Zero `sorry`/`admit`/`native_decide`/custom `axiom`** in Lean; `lake build --wfail` + `leanchecker` + CI axiom audit remain mandatory.
- **Workspace lints** and `#![forbid(unsafe_code)]` in `portfolio-exact`.
- Neither the web nor the mobile workspace is touched.

## 4. Approaches considered

| Approach | What it does | Trade-off |
| :--- | :--- | :--- |
| **A. Property hardening** | Add Kani properties mirroring Lean's universal theorems on the Rust kernels; widen bounds to real calendar/domain ranges. | Makes the Rust side prove what Lean proves; does not fix constant drift or registry blind spots. |
| **B. Structural hardening** | SSOT for statutory constants, obligation enforcement, coverage policy for unregistered suites, missing branch scenarios, generator self-test. | Cheap and removes whole classes of silent drift; does not close the Lean↔Rust refinement gap. |
| **C. Refinement harness** | Generated vector corpus executed by both sides; Lean proves `model(input) = rustOutput` per case; adapter conformance proptests. | The principled fix for the trust gap, but the largest effort and most build-tooling surface. |

**Chosen:** staged **B → A → C**. B first because everything later builds on trustworthy constants and a registry that cannot silently miss suites; A next because it gives the Rust kernels their own universal properties; C last because it closes the refinement gap once the surrounding scaffolding is stable.

## 5. Current state (audit evidence)

| # | Finding | Evidence |
| :--- | :--- | :--- |
| 1 | Two hand-written models, no refinement link | Lean `roundDivEven` (Euclidean floor) vs Rust `round_div_nearest_even` (truncation + magnitude) — different algorithms, no equivalence proof or differential test |
| 2 | Core rounding kernel has no Kani property | `arithmetic_harness.rs`: `is_ok()` on i16 inputs + two concrete ties only |
| 3 | Toy symbolic bounds that dodge hard dates | weights `0..5`, FIFO units `≤ 30`, performance `≤ 100`, timeline `day ≤ 28`, recent window `≤ 6` days vs the 90-day rule |
| 4 | Debt/CII-indexed grandfathering never certified | `certifyGrandfatheringCase` hardcodes `isEquity := true`, `isAnchor := false`; the only debt gain scenario buys 2023-04-02 (post-50AA) |
| 5 | Obligation labels overstate | All 4 `invariant` scenarios are concrete `by decide` certificates; `CrossDomain.lean` has zero theorems; README defines `invariant` as universal |
| 6 | Statutory constants hand-duplicated | CII table exists in `Dates.lean` and `portfolio-exact/src/date.rs` (identical today); dates and rates likewise |
| 7 | Registry only sees registered suites | `xray_invariants_test.rs` (5 example-based wrapper invariants, no proptest) is not in the inventory |
| 8 | Harnesses never touch production adapters | `portfolio_core` is only `use … as _` in the formal crate; conversion/fallback/wrapper mapping covered by ordinary tests only; cross-domain helpers reimplement composition (e.g. ELSS locked/allowed logic) |
| 9 | Generator is trusted, semantically untested | 4,346-line generator; `--check` detects drift but not a template that silently drops an assertion (e.g. grandfathering certificates never assert cess/tax) |
| 10 | Minor | `#[kani::unwind(12)]` vs `MAX_TRANSACTIONS = 16` brittle coupling; pinned Lean toolchain not installed on the local machine |

Counts: 102 generated Kani harnesses (concrete, no `kani::any`), 16 symbolic property harnesses, 118 total; 174 hand-written Lean theorems plus 102 generated certificates.

## 6. Design

### Stage B – Structural hardening

#### B1. Statutory constants: one source, generated to both sides

**Source of truth:** `backend-rs/formal/data/statutory_constants.json` (committed, synthetic, no PII):

```json
{
  "version": 1,
  "dates": { "grandfather": "2018-01-31", "budget_2024": "2024-07-23", "debt_new_regime": "2023-04-01" },
  "cost_inflation_index": { "2001": 100, "2002": 105, "...": 0, "2025": 376 },
  "tax_rates": {
    "equity_stcg_pre_budget": [3, 20], "equity_stcg_post_budget": [1, 5],
    "equity_ltcg_pre_budget": [1, 10],  "equity_ltcg_post_budget": [1, 8],
    "debt_ltcg_pre_budget": [1, 5],     "debt_ltcg_post_budget": [1, 8],
    "default_slab": [3, 10]
  },
  "cess_rate": [1, 25],
  "section_112a_exemption": { "pre_budget_2024_paise": 10000000, "budget_2024_paise": 12500000 }
}
```

**Generated outputs** (all via the existing `generate_formal_cases.py` machinery, all covered by `--check`):

- `backend-rs/crates/portfolio-exact/src/statutory_generated.rs` – `pub const` dates, a `pub const COST_INFLATION_INDEX: &[(i32, u32)]`, `pub const fn cost_inflation_index_lookup`, rate constants, cess and exemption limits. `portfolio-exact` re-exports them under their current paths (`tax::GRANDFATHER_DATE`, `date::cost_inflation_index`, …) so no public signature changes.
- `backend-rs/formal/lean/PortfolioSpec/Generated/Statutory.lean` – the same values; `Dates.lean`, `Tax/Classification.lean`, `Tax/Grandfathering.lean`, `Tax/AdvanceTax.lean` reference them instead of literals.
- `backend-rs/crates/portfolio-core/src/tax/constants.rs` keeps its `NaiveDate` names but derives them from `portfolio_exact`'s `CivilDate` constants (via the existing conversion helper), deleting the second literal copy.

**Rule:** no other file may contain these literals. Enforced not by grepping magic numbers but by construction: the generator is the only writer, and `--check` fails on any manual edit to the generated files. The design deliberately does not attempt to ban the digits `2018` elsewhere (that would be a brittle lint).

**Scope principle:** the JSON is the single source for *every statutory literal that is duplicated between a Lean model and a Rust kernel or adapter*. The schema above is the minimum set; the implementation audits for the rest and must include, when found on both sides: holding-period thresholds (equity 12 months, debt 24 months), ELSS lock-in (3 years), and the advance-tax installment schedule (due dates and cumulative percentages). Constants that live on only one side are not drift risks and stay where they are. The audit result is recorded in the formal README.

#### B2. Obligation evidence enforcement

Manifest entries for `invariant` and `guardrail` obligations gain a required `evidence` object:

```json
"evidence": {
  "strength": "universal",
  "lean": ["theorem_name", "..."],
  "kani": ["harness_name", "..."],
  "kernel": "optional_kernel_symbol"
}
```

The registry gate (`check_formal_scenario_registry.py`) enforces, mechanically:

- every cited Lean theorem exists (`theorem <name>` in a non-generated or generated Lean file);
- every cited Kani harness exists (`fn <name>` with `#[kani::proof]`);
- for `invariant`: `strength` must be `universal`, at least one cited Lean theorem has parameters (a universal statement), and at least one cited Kani harness contains `kani::any()`;
- for `guardrail`: `strength` is `universal` when a domain guard theorem exists (it cites that theorem), otherwise `concrete` (it cites the generated certificate and the concrete Kani harness). When `kernel` is set, the cited Kani harness body must reference it. No new universal artifacts are created for the 19 existing guardrails in Stage B; a guardrail that can cite neither form is reclassified to `exact_value`;
- for `exact_value`: no `evidence` field is allowed (the generated certificate pair is the evidence).

`strength: concrete` is an explicit statement of what the artifact proves, not a failure; the README defines both strengths. Reclassification to `exact_value` is recorded in the manifest's `reclassified_from` field for auditability.

Its `--self-test` gains mutations for each new failure mode.

Backfill decisions for the 4 current `invariant` entries:

| Entry | Evidence to cite | Work needed |
| :--- | :--- | :--- |
| `security.sebi_top_equities_dataset_integrity` | new Lean `catalog_isins_unique` (decide over the generated catalog), new Kani `property_catalog_integrity_bounded` | add theorem + harness |
| `security.v_guard_does_not_match_visa` | Lean `resolveCatalogIndex_none` (exists), Kani `property_catalog_resolution_precedence` | add harness |
| `defensive.build_portfolio_hierarchy_and_expense_analysis` | Lean `normalizeAllocation_ratio_sum` (exists), Kani `property_xray_normalize_four` (exists) | cite only |
| `mock.portfolio_7_multi_member_cascading_deletion` | new Lean `cascadingDelete_removesAllOwned` (CrossDomain), new Kani `property_profile_deletion_cascade_bounded` | add theorem + harness |

If a family genuinely cannot carry a universal artifact, the entry is **reclassified to `exact_value`** rather than left mislabeled; the gate forces that decision to be explicit.

#### B3. Registered-source coverage policy

Add to the manifest:

```json
"excluded_sources": [
  { "path": "backend-rs/crates/portfolio-core/tests/proptests.rs", "reason": "property_suite", "native_tests": 9 },
  { "path": "backend-rs/crates/portfolio-core/tests/tax_oracle_test.rs", "reason": "oracle", "native_tests": 5 },
  { "path": "backend-rs/crates/portfolio-core/tests/classification_test.rs", "reason": "display_labels", "native_tests": 2 },
  { "path": "backend-rs/crates/portfolio-core/tests/types_test.rs", "reason": "primitive_types", "native_tests": 0 },
  { "path": "backend-rs/crates/portfolio-core/tests/architecture_invariants_test.rs", "reason": "guard", "native_tests": 0 },
  { "path": "backend-rs/crates/portfolio-worker/tests/timeline_proptest.rs", "reason": "property_suite", "native_tests": 4 },
  { "path": "backend-rs/crates/portfolio-worker/tests/worker_tests.rs", "reason": "io_integration", "native_tests": 27 },
  { "path": "backend-rs/crates/portfolio-worker/tests/granular_timeline_test.rs", "reason": "io_integration", "native_tests": 1 }
]
```

The gate enumerates every `backend-rs/crates/*/tests/*.rs` file and fails when a file is neither in `inventory` nor in `excluded_sources`, when an exclusion's native-test count changed (a suite grew and must be re-classified), or when an excluded path disappeared. `reason` is from a closed vocabulary: `property_suite`, `oracle`, `display_labels`, `primitive_types`, `architecture_guard`, `io_integration`, `contract_export`, `kernel_unit_tests`, `parity_harness`. The 8 entries above are illustrative, not final: the implementation classifies every remaining file (API/CLI/DB/worker I/O suites → `io_integration`, `export_bindings` → `contract_export`, `portfolio-exact` kernel tests → `kernel_unit_tests`, `portfolio-parity` differential harness → `parity_harness`). None of those are registered as scenario sources in Stage B.

`xray_invariants_test.rs` is **registered** (5 new `wrapper.*` scenarios, total 107), with obligations: catalog integrity → `security.master` (`invariant`), resolver precedence → `security.master` (`exact_value`), overlap wrapper symmetry → `xray.overlap` (`invariant`), allocation normalization/aggregation → `xray.allocation` (`invariant`), basis-point distribution → `xray.allocation` (`invariant`). Existing X-Ray certifier templates are reused; if `aggregate_asset_allocation`/`aggregate_market_cap` are not yet modeled, `Xray.lean` and the Kani xray adapter gain those functions (they are pure weighted averages over `normalize_four`).

#### B4. Grandfathering branch scenarios

`GrandfatheringCase` (Lean and the Kani `check_grandfathering_case` signature) gains `isEquityAsset`, `isAnchor`, and `taxSlab`; the generator defaults them to `true`, `false`, `3/10` when a fixture omits them, so all existing golden vectors regenerate byte-identically.

Five new cases go into `tax_compliance_test.rs` with canonical data in `backend-rs/formal/scenarios/tax_compliance/vectors.json` (total 112 scenarios):

1. `test_debt_ltcg_cii_indexed_gain_pre_budget` – debt bought 2015-06, sold 2023-06 (pre-Budget, LT, CII 254→348): expected values derived by hand from `cost × 348 / 254`, banker-rounded, and only then compared with production.
2. `test_debt_ltcg_post_budget_no_indexation` – debt bought pre-50AA, sold after 2024-07-23: grandfathered flag true, no CII.
3. `test_debt_short_term_skips_grandfathering` – debt bought pre-50AA, sold within 24 months.
4. `test_equity_grandfathering_anchor_bypass` – anchor lot, pre-2018 buy: no grandfathering.
5. `test_equity_grandfathering_missing_fmv` – pre-2018 equity with `grandfather_nav = None`.

Hand-derived expected values are written from the statutory formula first; if production disagrees, that is a bug report, not a fixture edit.

#### B5. Generator self-test

`generate_formal_cases.py` gains `--root <dir>` and `--self-test`. The self-test builds a temporary tree, then asserts:

1. flipping one expected value in a temp fixture makes `--check` fail and names the scenario;
2. deleting one generated theorem/harness line makes `--check` fail;
3. adding a scenario with an unknown domain fails with a clear error;
4. every manifest scenario appears exactly once in each generated artifact (round-trip count).

Wired into `verify-formal.sh` right after the `--check` stage.

#### B6. Cleanups

- Remove `portfolio-core` from `portfolio-formal`'s dependencies (it is only `use … as _`), shrinking the Kani build.
- Document the unwind formula (A3) in the formal README.

### Stage A – Kani property hardening

#### A1. Property mirror table

Each row is a named Kani harness that mirrors an existing Lean theorem on the **Rust** kernel. A harness that cannot assert something stronger than `is_ok()` is deleted, not kept.

| Harness | Mirrors (Lean) | Assertion |
| :--- | :--- | :--- |
| `property_rounding_error_bound` | `roundDivEven_error_le_half` | `num : i32`, `den : u16 ∈ 1..=1000`; `2·|num − den·r| ≤ den` |
| `property_rounding_tie_even` | tie-to-even guards in `Arithmetic.lean` | even `den`, `num = q·den + den/2`; result is even |
| `property_rounding_monotone` | `roundDivEven_mono` | `n1 ≤ n2` ⇒ `r1 ≤ r2` |
| `property_nav_times_units_error_bound` | `navTimesUnits` bounds | `2·|u·nav − 10⁶·r| ≤ 10⁶` |
| `property_classification_cutoffs` | `Classification.lean` | sell exactly 2024-07-23 ⇒ post-Budget rate; buy exactly 2023-04-01 ⇒ 50AA; 365/366-day anniversary; section↔rate table consistent |
| `property_advance_tax_quarter_partition` | `advanceTaxQuarter_partition` | all valid dates 2020–2030: exactly one quarter, monotone, 22/23-Jul split |
| `property_itr_table_f_symmetry` | `tableF_sum_equals_annual_gain` | symbolic small gain list: quarter sums equal annual total |
| `property_loss_set_off_conservation` | `LossSetOff.lean` | widened i32 ranges: no gain created, loss conserved |
| `property_fifo_conservation_wide` | `deplete_conservation` | units ≤ 10⁶, up to 4 lots: conservation and FIFO order |
| `property_dates_add_months_clamp` | `Dates.lean` | valid symbolic date + offset −24..24 ⇒ result is a valid date; leap-day anniversary clamps |
| `property_elss_lock_in_boundary` | ELSS theorems | 3-year expiry −1 day vs +1 day flips locked |
| `property_timeline_valid_days` | `Timeline.lean` | day from `days_in_month`; first/last day checkpoints; 90-day window offset 0..90 if budget allows, else documented smaller bound |
| `property_xray_weights_wide` | `Xray.lean` | weights 0..10⁶: symmetry, bounds, self-sum |
| `property_catalog_resolution_precedence` | `resolveCatalogIndex_*` | synthetic 8-entry catalog: ISIN > symbol > exact name > normalized > token precedence |
| `property_catalog_integrity_bounded` | new `catalog_isins_unique` | generated catalog: unique ISIN/symbol/name for bounded prefix + full structural check if cheap |

Calendar harnesses build dates through `days_in_month`; `day ≤ 28` assumptions are banned in new harnesses.

#### A2. Bound policy

Every `kani::assume` range is documented next to the harness as: the production domain, why the bound is smaller, and which Lean theorem carries the universal claim. Bounds must be at least the magnitude of the registered scenario values (e.g., X-Ray weights up to 10⁶, not 5). A new static check in `architecture_invariants_test.rs` fails if a property harness asserts only `is_ok()`/`is_some()` without any value assertion.

#### A3. Unwind policy

Generated concrete harnesses use `#[kani::unwind(UNWIND_DEPTH)]` where `UNWIND_DEPTH = 2·MAX_TRANSACTIONS + 8`, emitted from the generator's copy of the capacity constants so the two can never drift. Symbolic property harnesses set unwind from their own documented bounds.

#### A4. Budget measurement

`verify-formal.sh` times the Kani stage, prints wall time, warns above 6 minutes, and fails above `KANI_MAX_SECONDS` (default 900, overridable in CI).

### Stage C – Refinement

#### C1. Canonical observation encoding

Every refinement case is `{ id, kernel, inputs, observations }` where `observations : [int]`. Both sides flatten structured results into the same ordered integer list:

- `bool` → 0/1; `Option` → 0 or 1 then value; enum → 1-based ordinal via an explicit `match` on **both** sides (never Rust discriminants); struct → fields in declaration order; list → length then elements.

Because Lean proves `model(input) = rustObservations` with the observations as literals, any reordering on the Rust side changes the Rust output and makes the Lean theorem fail. The encoding is documented in `backend-rs/formal/refinement/README.md`.

#### C2. Vector corpus

`scripts/formal/generate_refinement_vectors.py` (seeded `random.Random`, deterministic) emits committed files:

- `backend-rs/formal/refinement/vectors.json` – the corpus;
- `backend-rs/crates/portfolio-exact/examples/refinement_vectors.rs` – Rust const arrays (an `examples/` module, no dependencies);
- `backend-rs/formal/lean/PortfolioSpec/Generated/RefinementVectors.lean` – Lean literals.

Kernels and minimum counts per kernel: arithmetic 200, dates 100, classification 100, grandfathering 100 (including debt/CII and anchor), loss set-off 50, advance-tax quarter 50, performance guards 50. Each kernel mixes boundary values (0, ±1, ties, month ends, leap days, cutoff dates ±1) with random in-domain values. `--check` covers all three files.

#### C3. Rust runner and Lean refinement certificates

- `cargo run -p portfolio-exact --example refinement_runner` evaluates the real kernels on every case and prints `REFINE|<id>|<obs…>` lines. The generator only emits in-domain cases whose kernel must return `Ok`; the runner asserts `Ok` and aborts naming the case otherwise. Error-path behavior is not modeled in Lean and stays covered by the kernels' unit tests.
- `scripts/formal/generate_refinement_lean.py` reads those results and emits `backend-rs/formal/lean/PortfolioSpec/Generated/Refinement.lean` with **one aggregate theorem per kernel**, e.g.
  `theorem refine_arithmetic : (cases.map fun c => decide (encodeArithmetic (model c.input) = c.rustObs)).all id = true := by decide`
  so `decide` reduces a list once instead of thousands of separate proofs.
- Committed: `vectors.json`, `RefinementVectors.lean`, `rust_results.txt`, `Refinement.lean`. Generated, never hand-edited.

#### C4. Staleness gate

`verify-formal.sh lean` runs the Rust runner to a temp file, then `generate_refinement_lean.py --check --rust-results <tmp>` which fails if either the committed `rust_results.txt` or `Refinement.lean` differs. A kernel change that is not propagated therefore fails the gate with a regenerate instruction. To demonstrate the gate bites, the implementation PR includes one temporary mutation during development (reverted before merge) showing Lean rejects a perturbed kernel output; the evidence goes in the PR description.

#### C5. Adapter conformance proptests

Seeded proptests (256 cases each, fixed seed, printed inputs on failure) inside the modules that have exact paths, asserting the exact result equals the legacy decimal result whenever the exact path succeeds:

| Module | Compared values |
| :--- | :--- |
| `tax/grandfathering.rs` | deemed cost, gain, grandfathered flag, FMV, status string |
| `tax/mod.rs` | classification, section totals, Table F, ITR invariant verdict |
| `tax/rules.rs` | ELSS expiry, exit load, harvest cap |
| `xray/{overlap,allocation}.rs` | overlap %, common weights, normalized allocation, bps |
| `holdings/lot.rs` | active lots, depletions, remaining units (non-synthetic portfolios) |
| `performance/{metrics,xirr}.rs` | every metric where an exact path exists (guard branch only for XIRR) |
| `portfolio-worker timeline_policy` | checkpoint predicate vs chrono-based legacy |

Inputs are bounded to the kernel domain and constructed so the exact path is asserted to have been taken (`assert!(exact_result.is_some())`), never silently falling back. A mismatch is a blocking finding: explain and fix the kernel or the adapter, or record a documented last-paise divergence with sign-off; it is never skipped.

#### C6. Scope limits

XIRR numeric convergence, production composition beyond the wrappers, and string formatting are excluded. Structured kernels (FIFO/X-Ray) are included through the observation encoding, but only at the case counts above.

#### C7. When formal and production disagree

- The oracle rule is unchanged: never edit an expected value or tolerance.
- A disagreement (B4 hand-derived value vs production, a C3 refinement theorem, a C5 proptest) stops the stage. The minimal input is recorded in `docs/solutions/formal/divergences.md` before any fix.
- The builder may fix: a kernel that disagrees with both the legacy path and the oracle; the Lean model when it disagrees with both Rust paths and the statutory formula; a harness that mis-encodes an input.
- The builder must not change production tax behavior, edit an oracle fixture, or accept a numerical divergence without the human partner's explicit approval; tax changes additionally go through the `tax-statutory-auditor` (AGENTS.md §3). Accepted divergences live in a checked-in allowlist file with the input and justification.

## 7. Pipeline integration

- `verify-formal.sh` stages become: (1) generator `--check`; (2) generator `--self-test`; (3) registry `--self-test`; (4) registry gate incl. coverage policy and obligation evidence; (5) refinement vectors `--check`; (6) Rust refinement runner + refinement `--check` (lean mode); (7) Lean no-shortcut scan, `lake build --wfail`, `leanchecker` (lean mode); (8) timed Kani (kani mode).
- `verify.sh` keeps 12 stages: the formal stages 8–9 cover the above; conformance proptests ride the ordinary `cargo test --workspace` stage.
- CI `formal-verification` job adds the generator self-test and the refinement runner; the main `test` job keeps `--skip-formal`.
- Docs updated: `backend-rs/formal/README.md` (matrix now 112/112), `AGENTS.md` §4 (refinement + obligation rules), `CONTRIBUTING.md`.

## 8. Risks and mitigations

- **Kani budget blowup** from wider bounds → bounds capped by the scenario magnitude, suite timed, hard fail at `KANI_MAX_SECONDS`; drop a harness's bound with a documented reason rather than removing the property.
- **Lean `decide` cost** for refinement theorems → one aggregate theorem per kernel.
- **Generator complexity** → `--self-test` mutation checks; generated outputs committed and drift-gated.
- **Proptest noise / legitimate last-paise divergence** → fixed seeds, exact-path assertion, blocking triage rule in C5.
- **Ordinal encoding drift** → explicit matches both sides + Lean theorem failure on any change.
- **Scope creep** → stage exit criteria below; each stage is independently shippable.

## 9. Exit criteria

- **B:** statutory constants generated to both sides with `--check`; registry enforces 112/112 and the coverage policy; `xray_invariants_test.rs` registered; 5 new grandfathering branches certified; generator `--self-test` in the pipeline; obligation evidence enforced for every `invariant` entry and every `guardrail` (universal or explicitly concrete); all existing oracles byte-identical.
- **A:** every row of the A1 table has a passing harness or a documented reason; no property harness asserts only `is_ok()`; no new `day ≤ 28`; Kani suite under the budget.
- **C:** ≥ the C2 corpus counts; `Refinement.lean` builds with zero `sorry`; the staleness gate fails on a perturbed kernel result (demonstrated in the PR); C5 proptests green for every listed module or divergences documented and signed off.

## 10. What's left to the builder

- Exact harness names beyond the table, file layout inside `portfolio-formal/src/scenarios/`, and the refinement example's CLI.
- Which `Xray.lean` functions need adding for B3 (`aggregate_asset_allocation`, `aggregate_market_cap`) and their theorem statements.
- The precise Lean theorem for the profile-deletion cascade in B2.
- Whether `property_advance_tax_quarter_partition` and `property_timeline_valid_days` fit the Kani budget at full bounds; the documented fallback bound and its Lean counterpart are the builder's call within the policy of A2.
- Vector counts above the minimums if the budget allows.
