# Design: Lean 4 & Kani Scenario Verification for `backend-rs`

**Date:** 2026-12-21  
**Status:** Draft for review  
**Target design path:** `docs/superpowers/specs/2026-12-21-lean-kani-scenario-verification-design.md`

---

## 1. Intent and Context

Every named domain scenario in `backend-rs` should have two independent formal artifacts in addition to its existing hermetic test:

1. **Lean 4** proves the scenario's mathematical/statutory specification and checks that the scenario's expected output follows from that specification.
2. **Kani** bounded-model-checks the production Rust implementation against the same scenario data, and against bounded symbolic inputs where the domain admits a useful universal property.

The repository already has strong oracles: the 10 canonical mock portfolios, 33 golden tax vectors, 10 differential-parity scenarios, and scenario suites for tax compliance, defensive behaviour, XIRR safeguards, security-master resolution, exhaustive edge cases, and the worker timeline policy. Today all of these rely on example-based tests plus property-based tests. There is no Lean or Kani integration, and no guarantee that new scenarios receive formal treatment.

### Feasibility finding that shapes the design

A local Kani 0.68.0 probe on the current production `calculate_gain` path (a single concrete grandfathering scenario backed by `rust_decimal::Decimal`) generated 6,328 checks and took roughly 380 seconds on an Apple Silicon Mac. A second simple bounded `Decimal` multiplication did not finish within four minutes. The cost comes from CBMC reasoning about `rust_decimal`'s 96-bit decimal arithmetic and the allocation-heavy formatting/date paths around it.

Running one raw Kani harness per scenario against the existing `Money`/`Units`/`Nav` wrappers is therefore not viable for local pre-push or PR CI. The verification layer must exercise **small, pure, fixed-width production kernels** rather than 96-bit decimal objects. Lean and Kani must share the same explicit arithmetic model so that the two checks refine the same specification.

---

## 2. Goals, Non-Goals, Anti-Goals

### Goals

- Define one canonical **scenario registry** covering every named scenario in the scenario-bearing backend suites and fixtures listed in Section 3.
- Add a Lean 4 Lake project (`backend-rs/formal/lean`) with no Mathlib dependency:
  - exact integer/rational arithmetic, banker's rounding, civil dates;
  - statutory tax, FIFO, X-Ray, performance guardrail, and timeline specifications;
  - universal theorems for domain invariants;
  - one compile-time Lean certificate per registered scenario.
- Extract production-used numeric kernels into a new pure workspace crate, `portfolio-exact`:
  - no `rust_decimal`, `chrono`, `serde`, network, filesystem, or async dependencies;
  - fixed-width integer/rational arithmetic with checked operations and documented bounds;
  - existing `portfolio-core`/`portfolio-worker` public APIs remain the boundary adapters, preserving their signatures and output precision;
  - adapters delegate to kernels inside the verified domain and retain the legacy decimal path only as an explicit out-of-domain fallback.
- Add a Kani verification crate, `portfolio-formal`:
  - one Kani harness per registered scenario, invoking production `portfolio-exact` kernels (or the pure classifier-only consumer path for name/catalog scenarios);
  - per-domain bounded property harnesses mirroring Lean's universal theorems;
  - no `rust_decimal` execution in any Kani harness.
- Add shared scenario plumbing:
  - canonical scenario manifest;
  - generator producing Lean certificates and Rust Kani harnesses from the same source data;
  - completeness gate that fails if any scenario in a registered suite/fixture has no Lean + Kani entry, or if generated files drift.
- Wire the formal checks into the local verification path (`backend-rs/scripts/verify.sh`, `setup.sh`, pre-push via the existing hook, and root pnpm scripts) and into CI (`.github/workflows/e2e.yml`).
- Keep every existing oracle assertion, tolerance, and parity threshold unchanged.

### Non-Goals

- Formally verifying SQL, PostgreSQL, Redis, HTTP/auth middleware, Axum routing, CLI process I/O, frontend/mobile UI, or TypeScript contracts with Lean or Kani.
- Proving convergence or floating-point/transcendental correctness of the Brent/Newton XIRR solver. XIRR scenarios receive Lean guardrail/invariant certificates and Kani guard/branch/selected-monetary-value harnesses; numerical equivalence remains covered by existing tolerance tests and `portfolio-parity`.
- Proving serde/string-formatting behaviour. String classification and catalog lookup scenarios are verified at their pure decision/lookup layer; output string formatting is covered by existing tests.
- Replacing `proptest`, golden vectors, coverage gates, or the differential parity harness.
- Adding Mathlib to Lean. Proofs stay in Lean core/Std over discrete rational/integer models so CI remains fast and auditable.

### Anti-Goals

- Claiming a Kani harness proves a universal property when it only checks concrete scenarios or bounded inputs.
- Claiming XIRR numerical correctness from a guardrail harness.
- Letting Lean's `native_decide`, `sorry`, `admit`, or custom axioms into the proof base.
- Running Kani against production decimal wrappers and accepting multi-minute per-scenario verification.
- Making local verification pass while CI skips a stage, or vice versa.
- Changing any financial formula, tax rate, tolerance, or fixture expected value to make formal checks pass.

---

## 3. What Counts as a "Specific Scenario"

A **specific scenario** is a named case in one of the following domain scenario suites or fixtures:

| Source | Native count | Registry ID convention |
| :--- | ---: | :--- |
| `backend-rs/crates/portfolio-core/tests/mock_portfolios.rs` | 10 | `mock.<test name without leading test_>` |
| `backend-rs/crates/portfolio-core/tests/fixtures/golden_tax_vectors.json` | 33 | `golden.<vector id>` (10 grandfathering + 11 classification + 6 loss set-off + 6 advance tax) |
| `tests/fixtures/synthetic/portfolio_scenarios.json` | 10 | `parity.<scenario id>` |
| `backend-rs/crates/portfolio-core/tests/tax_compliance_test.rs` | 21 | `compliance.<test name without leading test_>` |
| `backend-rs/crates/portfolio-core/tests/auditor_defensive_test.rs` | 16 | `defensive.<test name without leading test_>` |
| `backend-rs/crates/portfolio-core/tests/xirr_safeguards_test.rs` | 3 | `xirr.<test name without leading test_>` |
| `backend-rs/crates/portfolio-core/tests/security_master_test.rs` | 6 | `security.<test name without leading test_>` |
| `backend-rs/crates/portfolio-core/tests/exhaustive_coverage_test.rs` | 2 | `exhaustive.<test name without leading test_>` |
| `backend-rs/crates/portfolio-worker/src/jobs/timeline_policy.rs` test `test_checkpoint_policy_rules` | 1 | `timeline.checkpoint_policy_rules` |
| **Total baseline** | **102** | |

The following are deliberately **not** scenario-registry entries: primitive type/serde unit tests (`types_test.rs`), asset label/display tests (`classification_test.rs`), property suites (`proptests.rs`, `timeline_proptest.rs`, inline `#[cfg(test)]` property tests), parser/validation micro-tests, and database/API/CLI/worker integration tests that require I/O. Their pure reusable kernels are still covered by Lean theorems and Kani bounded properties where the domain modules implement them, and new scenario-like tests added to the suites above must be registered.

### Registry gate

`scripts/formal/check_formal_scenario_registry.py` must:

- enumerate every native ID from every registered inventory source;
- require exactly one manifest entry per native scenario;
- reject duplicate scenario IDs and duplicate source references;
- verify generated Lean and Rust symbol names follow the deterministic naming convention:
  - sanitize registry ID by replacing every non-alphanumeric character with `_`;
  - Kani harness: `scenario_<sanitized>`;
  - Lean theorem: `scenario_<sanitized>`;
- run generator drift check (`generate_formal_cases.py --check`);
- fail with an explicit list of missing / orphan / duplicate scenario IDs.

The gate has a `--self-test` mode that creates temporary manifests missing each kind of entry and asserts failure.

---

## 4. Verification Architecture

### 4.1 Shared exact semantics

`portfolio-exact` is the single Rust arithmetic model:

- `Paise = i128` (2 decimal places of currency);
- `Units4 = i128` (units × 10^4);
- `Nav4 = i128` (NAV × 10^4);
- `Rate { numerator: i128, denominator: i128 }` (exact rational converted from a `Decimal` impulse, denominator a positive power of ten or reduced rational);
- `CivilDate { year: i32, month: u8, day: u8 }` with calendar-month arithmetic matching `chrono::Months` (including leap-day clamping);
- banker's rounding (round-half-to-even) implemented by a single `round_div_nearest_even` helper used by every money multiplication/rate application.

Lean mirrors these names and scales exactly:

- `roundDivEven (num den : Int) (h : 0 < den) : Int`;
- `navTimesUnits (units : Int) (nav : Int) : Int := roundDivEven (units * nav) 1_000_000`;
- `applyRate (amount : Int) (rate : Rate) : Int := roundDivEven (amount * rate.num) rate.den`;
- date and tax functions operate on the same integer scales and `CivilDate` shape.

Kernel inputs are checked before entry. Adapters convert `Money`/`Units`/`Nav` (already rounded to 2/4/4 decimals) exactly to scaled integers. If a value is outside the documented kernel domain or an intermediate checked operation would overflow, the existing decimal implementation is used unchanged as a fallback. Scenario and bounded property obligations cover the kernel domain; existing tests continue to cover adapter behavior and the fallback.

### 4.2 Lean 4 package

Location: `backend-rs/formal/lean/`

- Toolchain pinned with `lean-toolchain`: `leanprover/lean4:v4.37.1`.
- Lake project `portfolio_spec`, library `PortfolioSpec`; no Mathlib.
- No `native_decide`, `sorry`, `admit`, or custom axioms.
- Generated scenario file: `PortfolioSpec/Generated/Scenarios.lean`.
- Scenario certificates use ordinary kernel reduction, e.g. `example : certify... = true := by decide` or theorem form `theorem scenario_<id> : ... := by decide`.
- Local verification runs `lake build --wfail` and `lake env leanchecker`; CI additionally uses `lean-action`'s `axiom-audit`.

Modules and obligations:

| Module | Core declarations | Universal obligations |
| :--- | :--- | :--- |
| `PortfolioSpec.Arithmetic` | `Rate`, `roundDivEven`, `navTimesUnits`, `applyRate` | rounding error ≤ half a unit; tie-to-even; sign handling; composition of `navTimesUnits` |
| `PortfolioSpec.Dates` | `CivilDate`, `addMonths`, `daysBetween`, `financialYearStartYear`, `costInflationIndex`, `advanceTaxQuarter`, `elssLockInExpiry`, `isCheckpointDate` | month/leap-day anniversary, quarter partition exhaustiveness/disjointness, ELSS 3-year expiry, 90-day window and month-boundary checkpoint rules |
| `PortfolioSpec.Tax.Classification` | `classifyHolding` | Budget 2024 cutoff (pre/post 23-Jul-2024), Section 50AA purchase cutoff (01-Apr-2023), equity vs debt thresholds, rate table correctness, leap-year anniversary |
| `PortfolioSpec.Tax.Grandfathering` | `deemedCost`, `capitalGain`, `cess` | Section 55(2)(ac) bounds: `deemedCost ≥ actual`, `gain ≤ sale − actual`, loss-limitation branch yields zero gain, cess = 4% of positive tax, non-positive gains yield zero tax |
| `PortfolioSpec.Tax.LossSetOff` | `setOff` | LTCL offsets LTCG only; STCL waterfall order (slab → STCG → LTCG); outputs non-negative; no gain created; loss conservation |
| `PortfolioSpec.Tax.Rules` | `exitLoad`, `elssLockIn`, `harvestCap` | exit-load non-negativity and tier ordering; locked units never harvestable; harvest cap never exceeds remaining exemption; ELSS exemption rules |
| `PortfolioSpec.Tax.AdvanceTax` | `quarterOf`, `tableFTotals`, `itrInvariants` | Table F quarterly sum = total net gains; non-negative exemptions/taxable gains; Section 112A exemption limit bounds |
| `PortfolioSpec.Fifo` | `deplete`, `replayLots` | unit conservation (`remaining + depleted = acquired`), non-negative remaining, FIFO order, same-day buy-before-sell, deterministic ties |
| `PortfolioSpec.Xray` | `weightedOverlap`, `distributeBasisPoints`, `normalizeAllocation`, `resolveCatalog` | overlap symmetry, bounds `[0,100]`, self-overlap equals weight sum, basis-point allocation sums to target, catalog uniqueness/resolution precedence |
| `PortfolioSpec.Performance` | `absoluteReturnRatio`, `postTaxValue`, `xirrGuard` | absolute-return ratio identities; post-tax value ≤ pre-tax value for positive tax; short-duration fallback selection and clamp bounds (no analytic solver convergence claim) |
| `PortfolioSpec.Generated.Scenarios` | one theorem per registered scenario | each scenario's expected output follows from the model by `decide` |

### 4.3 Rust production kernels (`portfolio-exact`)

Location: `backend-rs/crates/portfolio-exact/`

Workspace additions:

- `portfolio-exact` added to `[workspace] members`;
- `[lints] workspace = true`, `#![forbid(unsafe_code)]`;
- workspace `unexpected_cfgs` extended with `cfg(kani)` (and `cfg(kani_host)` if required by Kani);
- `portfolio-core` depends on `portfolio-exact`; `portfolio-worker` depends on `portfolio-exact` for timeline policy if it delegates to the kernel;
- `deny.toml` clarifies private licenses for any new workspace crates if `cargo-deny` requires them.

Public surface (documented with Rust `///`):

- `portfolio_exact::arithmetic`: `Paise`, `Units4`, `Nav4`, `Rate`, `KernelError`/`Option` checked API, `round_div_nearest_even`, `nav_times_units`, `apply_rate`, `ratio_paise`.
- `portfolio_exact::date`: `CivilDate`, `add_months`, `days_between`, `financial_year_start_year`, `cost_inflation_index`, `advance_tax_quarter`, `elss_lock_in_expiry`, `is_checkpoint_date`.
- `portfolio_exact::tax`: classification, deemed cost, capital gain, loss set-off, ITR invariant predicates, exit-load/harvest arithmetic, advance-tax aggregation.
- `portfolio_exact::fifo`: fixed-capacity lot replay and depletion; caller supplies slices/buffers so no heap allocation is required inside the verified loop.
- `portfolio_exact::xray`: weighted overlap, basis-point distribution, allocation normalization, catalog lookup/resolution helper over generated entries.
- `portfolio_exact::performance`: absolute-return/post-tax arithmetic ratios and XIRR guard selection/clamping.

Production wiring rules:

- Existing public function signatures and return types in `portfolio-core` and `portfolio-worker` stay unchanged.
- Wrappers convert domain values to kernel scalars, call the kernel for all in-domain values, and map kernel enums back to existing enums/Strings.
- Out-of-domain/overflow cases use the existing decimal implementation as fallback. No new `unwrap`/`expect`/`panic` is allowed under workspace lints.
- `architecture_invariants_test.rs` is extended to assert `portfolio-exact` is Zero-I/O, safe, and free of decimal/chrono/serde/network/database dependencies, and that harness code is gated behind `cfg(kani)`.
- New direct tests cover kernel edge cases; existing portfolio tests prove wrapper parity.

### 4.4 Kani verification crate (`portfolio-formal`)

Location: `backend-rs/crates/portfolio-formal/`

- Workspace member; normal builds contain no harness code (modules gated by `#[cfg(kani)]`).
- Depends on `portfolio-exact` (primary) and `portfolio-core` only for pure classifier/catalog adapters that do not execute decimal arithmetic.
- Generated harness file: `src/generated_scenarios.rs`.
- Every registered scenario gets a generated harness named `scenario_<sanitized_id>` that:
  - builds kernel inputs from the canonical scenario data as compile-time literals (no file I/O, no serde at proof time);
  - calls the production kernel through the same adapter used by `portfolio-core`;
  - asserts the scenario's Lean-certified expected outputs;
  - is annotated with an appropriate `#[kani::unwind(N)]` where loops occur.
- Per-domain property harnesses use `kani::any()` with documented small bounds and assert safety (no overflow/panic in bounds) plus mirrored Lean properties.
- Harnesses never call `rust_decimal`, `chrono`, `serde`, or formatting/allocation-heavy functions.
- Expected verification budget: each scenario harness completes in seconds, not minutes; the whole suite fits comfortably in the CI job timeout. The runner measures and reports total Kani time.

### 4.5 Shared scenario manifest and generator

Canonical manifest: `backend-rs/formal/scenarios/manifest.json`

Schema:

```json
{
  "version": 1,
  "inventory": [
    {
      "kind": "fixture",
      "path": "backend-rs/crates/portfolio-core/tests/fixtures/golden_tax_vectors.json",
      "collection": "grandfathering_vectors",
      "prefix": "golden"
    },
    {
      "kind": "rust_tests",
      "path": "backend-rs/crates/portfolio-core/tests/tax_compliance_test.rs",
      "prefix": "compliance"
    }
  ],
  "scenarios": [
    {
      "id": "golden.gf_01_sale_gt_fmv_gt_cost",
      "domain": "tax.grandfathering",
      "obligation": "exact_value",
      "source": {
        "kind": "fixture",
        "path": "backend-rs/crates/portfolio-core/tests/fixtures/golden_tax_vectors.json",
        "collection": "grandfathering_vectors",
        "id": "gf_01_sale_gt_fmv_gt_cost"
      }
    }
  ]
}
```

- Existing fixture files remain the data source for golden and parity scenarios; inline-test scenarios are extracted to canonical JSON fixtures under `backend-rs/formal/scenarios/` and the existing tests are updated to read the same fixture while preserving every assertion value.
- `scripts/formal/generate_formal_cases.py` reads the manifest, loads the referenced fixture data, applies the per-domain template, and emits:
  - `backend-rs/formal/lean/PortfolioSpec/Generated/Scenarios.lean`;
  - `backend-rs/crates/portfolio-formal/src/generated_scenarios.rs`.
- `--check` compares generated content with files on disk and exits non-zero on drift. CI and local verification always run `--check`.
- Registry inventory groups are added as each domain lands; the final integration task enables all baseline groups so the gate enforces **102/102** coverage.

### 4.6 Obligation classes

Each manifest entry records one of:

- `exact_value` — Lean proves the scenario result matches the model; Kani asserts kernel result equals the expected fixture value.
- `invariant` — Lean proves the universal property for the scenario family; Kani checks a bounded symbolic property plus the scenario's concrete invariant.
- `guardrail` — used for XIRR/numeric-solver scenarios: Lean proves the branch/clamp/guard conditions; Kani asserts the production guard kernel selects the expected branch/clamps in bounds and checks the exact monetary components that feed the result. Solver tolerance remains tested by the existing suites.

---

## 5. Scenario-to-Obligation Matrix

| Domain | Scenario families / suites | Lean obligation | Kani obligation |
| :--- | :--- | :--- | :--- |
| Arithmetic & dates | all tax/core scenarios | rounding/date theorems | bounded arithmetic/date properties |
| Tax classification | golden `classification_vectors` (11); compliance/defensive classification; parity debt/equity classification | Budget/50AA/holding-period model + scenario theorems | exact classification kernel harness + bounded threshold properties |
| Tax grandfathering/gain | golden `grandfathering_vectors` (10); mock 8; parity 4; compliance/defensive grandfathering | deemed-cost formula, loss limitation, tax/cess bounds + scenario theorems | exact gain/deemed-cost kernel harness + bounded bounds |
| Loss set-off & advances | golden `loss_set_off_vectors` (6), `advance_tax_vectors` (6); compliance/ITR/table F; exhaustive set-off | waterfall, non-negativity, quarterly partition, ITR invariant theorems | exact set-off/quarter/table-total harnesses + bounded properties |
| Tax rules | mock 9; parity 5; compliance exit load/withdrawal/harvest; defensive rules | ELSS lock-in, exit-load tiers, harvest cap theorems | exact rule kernels + bounded cap/tier properties |
| Holdings/FIFO | mock 1, 2, 3, 7, 10; parity 1, 2, 3; defensive holdings | FIFO conservation/order/same-day theorems | fixed-buffer replay harnesses + bounded conservation/order |
| Performance/XIRR | mock 8; parity 8, 10; compliance performance/closed-position; xirr safeguards; exhaustive XIRR; defensive metrics | ratio/post-tax guard theorems; XIRR guardrail selection/bounds | guard/clamp/selected monetary kernels + concrete guardrail harnesses; no transcendental numeric proof |
| X-Ray | mock 4; parity 9; defensive overlap/hierarchy | overlap symmetry/bounds/self-overlap; normalization/bps conservation | overlap/normalization/bps harnesses + bounded properties |
| Security master | security-master suite (6) | catalog integrity and lookup-precedence model over generated catalog | concrete resolver harnesses on catalog/lookup decision helper |
| Worker timeline | timeline policy test (1) | checkpoint predicate model covering transaction/month/90-day/Friday rules | exact predicate harness + bounded exhaustive dates |

Specific scenario assignment to implementation tasks is in the plan. Mock/parity scenarios that combine several kernels are registered in the integration task after all component kernels exist.

---

## 6. Local Build and CI Integration

### Pinned tools

- Lean: `leanprover/lean4:v4.37.1` in `backend-rs/formal/lean/lean-toolchain`; installed via `elan`.
- Kani: `kani-verifier 0.68.0` (`cargo install --locked kani-verifier --version 0.68.0 && cargo kani setup`), matching the locally available line.

### Local

- New `backend-rs/scripts/setup-formal-tools.sh` installs/checks the pinned Lean and Kani tools; `setup.sh` invokes it.
- New `backend-rs/scripts/verify-formal.sh [all|lean|kani]` runs:
  1. generator drift check;
  2. registry completeness gate + self-test;
  3. Lean no-`sorry`/`native_decide` static check, `lake build --wfail`, `lake env leanchecker`;
  4. Kani on `portfolio-formal` with terse/parallel output.
- `backend-rs/scripts/verify.sh` gains two stages (Lean and Kani), becoming a 12-stage pipeline, and accepts `--skip-formal` for CI jobs that run the dedicated formal job. Default local invocation runs everything.
- `.husky/pre-push` already invokes `verify.sh`; it therefore gates pushes on formal verification without changing hook structure.
- Root `package.json` adds `verify:formal`, `verify:formal:lean`, `verify:formal:kani` scripts.
- Documentation updates: `backend-rs/formal/README.md`, `AGENTS.md` Section 4, `CONTRIBUTING.md` guardrails/testing sequence, and the `portfolio-core` test catalogue.

### CI

- `.github/workflows/e2e.yml` gains a `formal-verification` job (Ubuntu, timeout 30 minutes):
  - `leanprover/lean-action@v1` with `lake-package-directory: backend-rs/formal/lean`, `build: true`, `build-args: "--wfail"`, `axiom-audit: true`, `test: false`, `lint: false`;
  - pinned Kani install with cache keyed on `0.68.0` for `~/.kani/kani-0.68.0` and Kani binaries;
  - Rust cache for `backend-rs -> target`;
  - generator `--check`, registry gate, and `verify-formal.sh kani`.
- The existing `test` job calls `./scripts/verify.sh --skip-formal` to avoid running Kani twice; the formal job is a required part of the same workflow, so overall workflow failure blocks the downstream Docker/mobile publish workflows.
- The local full `verify.sh` remains the single command a developer can run to reproduce all CI Rust/formal gates.

---

## 7. Risks, Trade-offs, and Exit Criteria

- **Kernel refactor risk:** moving production arithmetic into `portfolio-exact` must not change rounding or results. Mitigation: wrappers preserve signatures; every existing oracle/golden/parity test stays unchanged; direct kernel tests and conformance/property tests compare wrapper and kernel outputs at boundaries; Kani harnesses exercise production kernels, not a shadow copy.
- **Kani cost risk:** any harness that pulls `rust_decimal` into reachable code will blow the verification budget. Mitigation: architecture test forbids decimal/chrono deps in `portfolio-exact`; harnesses assert only integer/rational kernels; CI timeout and local script report total Kani time.
- **Proof trust risk:** `sorry`/`native_decide`/custom axioms would silently weaken Lean certificates. Mitigation: `--wfail`, local static check, `leanchecker`, and CI `axiom-audit`.
- **Coverage drift risk:** new scenario tests or fixture vectors may be added without formal cases. Mitigation: inventory-based registry gate plus generator drift check; adding a scenario to a registered suite fails CI until Lean + Kani entries exist.
- **Overclaiming numeric solver/catalog proof:** XIRR solver convergence and arbitrary string parsing are not proven by this design. The manifest obligation class makes the exact scope explicit per scenario, while existing tolerance/parity and integration tests remain the authority for float numerics and formatting.

**Exit criteria:** all 102 baseline scenarios appear once in the registry; generator drift check is clean; Lean builds with zero warnings, no non-standard axioms, and `leanchecker` passes; every generated Kani harness verifies within budget; full local 12-stage `verify.sh` and CI `formal-verification` job pass; no existing oracle values or tolerances changed.
