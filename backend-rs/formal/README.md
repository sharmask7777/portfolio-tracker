# Formal Scenario Verification (`backend-rs/formal`)

This directory holds the Lean 4 specifications/proofs and the shared scenario manifest for the backend's formal verification layer. Every one of the **113** named domain scenarios in `backend-rs` (and its parity fixture) has a Lean 4 certificate and a Kani bounded-verification harness backed by the production `portfolio-exact` kernels.

- **Lean toolchain (pinned):** `leanprover/lean4:v4.37.1` (`backend-rs/formal/lean/lean-toolchain`)
- **Kani toolchain (pinned):** `0.68.0` (CBMC bundled via `cargo kani setup`)

## Architecture

The formal layer never verifies the legacy `rust_decimal` wrappers directly: a single Kani probe over `Decimal` takes minutes per case because of 96-bit decimal arithmetic and allocation/formatting paths. Instead, verification targets small, pure, fixed-width production kernels.

- **`backend-rs/crates/portfolio-exact/`** — production integer/rational kernels used by `portfolio-core` and `portfolio-worker`:
  - `Paise = i128`, `Units4 = i128`, `Nav4 = i128`, `Rate { numerator: i128, denominator: i128 }`, and `CivilDate`, with checked arithmetic;
  - banker's rounding (`round_div_nearest_even`) shared by money/rate operations;
  - tax classification, grandfathering, loss set-off, advance tax/ITR invariants, rules (exit load, ELSS, harvesting), FIFO lot replay, X-Ray overlap/allocation/catalog resolution, performance/XIRR guards, timeline policy, and allocation-free decision kernels;
  - strictly synchronous, Zero-I/O, `#![forbid(unsafe_code)]`, with no `rust_decimal`, `chrono`, `serde`, async, filesystem, or environment dependencies.
- **`backend-rs/crates/portfolio-core/` & `portfolio-worker/` adapters** — public APIs keep their existing signatures and convert domain values into kernel scalars inside the documented domain. Out-of-domain or checked-overflow cases fall back to the existing decimal path unchanged.
- **`backend-rs/formal/lean/`** — Mathlib-free Lake package `portfolioSpec` with library `PortfolioSpec`:
  - hand-written models and universal theorems in `PortfolioSpec/{Arithmetic,Dates,Fifo,Performance,Timeline,Xray,CrossDomain}.lean` and `PortfolioSpec/Tax/{Classification,Grandfathering,LossSetOff,AdvanceTax,Rules,Regimes,Slabs,Regulatory}.lean`;
  - generated certificates in `PortfolioSpec/Generated/Scenarios.lean` (`113` `theorem scenario_<symbol>` proofs by kernel reduction) and `PortfolioSpec/Generated/SecurityCatalog.lean`;
  - built with `lake build --wfail` and checked with `lake env leanchecker`.
- **`backend-rs/crates/portfolio-formal/`** — `#[cfg(kani)]` verification crate:
  - generated scenario harnesses in `src/generated_scenarios.rs` (`113` `scenario_<symbol>` harnesses);
  - domain properties and shared adapters in `src/arithmetic_harness.rs` and `src/scenarios/{holdings,tax,tax_rules,performance,timeline,xray,cross_domain}.rs` (31 additional harnesses, **144 total**);
  - harnesses invoke `portfolio-exact` kernels (or pure decision/catalog adapters that never execute decimal arithmetic).
- **`backend-rs/formal/refinement/`** – the refinement corpus: shared vectors executed by both the Rust kernels and the Lean models, with `Generated/Refinement.lean` proving `model(input) = rustObservation` per case by `decide`. `rust_results.txt` is generated and staleness-gated; see `refinement/README.md`.
- **`backend-rs/formal/scenarios/manifest.json`** — canonical registry of all 113 scenarios with `id`, `domain`, `obligation`, and `source`. Supporting fixtures live beside it (and inline scenario data is canonicalized into JSON under `backend-rs/formal/scenarios/`), while `backend-rs/formal/data/sebi_top_equities.json` is the canonical security-master catalog input.
- **`scripts/formal/generate_formal_cases.py`** — renders generated artifacts from the manifest and fixtures. `--check` fails on any drift:
  - `backend-rs/formal/lean/PortfolioSpec/Generated/Scenarios.lean`
  - `backend-rs/formal/lean/PortfolioSpec/Generated/SecurityCatalog.lean`
  - `backend-rs/crates/portfolio-formal/src/generated_scenarios.rs`
  - `backend-rs/crates/portfolio-core/src/xray/generated_catalog.rs`
- **`scripts/formal/check_formal_scenario_registry.py`** — completeness gate: enumerates native scenarios from every inventory source, rejects missing/duplicate/orphan IDs and source mismatches, verifies deterministic symbol names, and has a `--self-test` mutation suite.
- **`backend-rs/crates/formal-logic-gate/`** — `syn`-based AST fingerprinter CLI that normalizes away comments, docs, formatting, and lint attributes, skips `#[cfg(test)]`/`#[test]`/`#[kani::proof]` items, ignores the allowlisted generated files, and emits canonical SHA-256 fingerprints and branch counts for every domain item in `portfolio-exact`, `portfolio-core`, and `portfolio-worker/src/jobs/timeline_policy.rs` (plus `const`/`static` items under `tax/` paths).
- **`backend-rs/formal/domain_logic_registry.json`** — static classification registry of all **531** domain logic items (`215` `verified`, `73` `adapter_delegates_to_exact`, `243` `non_math`) with SHA-256 fingerprints, proof citations, delegation targets, and closed-vocabulary `non_math` reasons.
- **`scripts/formal/check_domain_logic_registry.py`** — static domain-logic gate validating registry completeness, SHA-256 freshness, Lean/Kani/refinement citations, delegation targets, and `excluded_generated` allowlisting (`--check`, `--self-test`, `--update-hashes`, `--advisory-diff`).

## Scenario Coverage Matrix (113/113)

| Inventory source | Scenarios | Registry prefix |
| :--- | ---: | :--- |
| `backend-rs/crates/portfolio-core/tests/mock_portfolios.rs` | 10 | `mock.` |
| `backend-rs/crates/portfolio-core/tests/fixtures/golden_tax_vectors.json` | 33 | `golden.` |
| `tests/fixtures/synthetic/portfolio_scenarios.json` | 10 | `parity.` |
| `backend-rs/crates/portfolio-core/tests/tax_compliance_test.rs` | 27 | `compliance.` |
| `backend-rs/crates/portfolio-core/tests/auditor_defensive_test.rs` | 16 | `defensive.` |
| `backend-rs/crates/portfolio-core/tests/xirr_safeguards_test.rs` | 3 | `xirr.` |
| `backend-rs/crates/portfolio-core/tests/security_master_test.rs` | 6 | `security.` |
| `backend-rs/crates/portfolio-core/tests/exhaustive_coverage_test.rs` | 2 | `exhaustive.` |
| `backend-rs/crates/portfolio-worker/src/jobs/timeline_policy.rs` | 1 | `timeline.` |
| `backend-rs/crates/portfolio-core/tests/xray_invariants_test.rs` | 5 | `wrapper.` |
| **Total** | **113** | |

## Source Coverage Policy

Every Rust integration-test file under `backend-rs/crates/*/tests/*.rs` MUST be either registered in `inventory` or listed in the manifest's `excluded_sources` with a `reason` from the closed vocabulary (`property_suite`, `oracle`, `display_labels`, `primitive_types`, `architecture_guard`, `io_integration`, `contract_export`, `kernel_unit_tests`, `parity_harness`, `wrapper_invariants`, `refinement_harness`) and its current `native_tests` count. The registry gate fails when a file is unclassified, when an exclusion's count changed (a suite grew and must be re-classified), or when an excluded path no longer exists. Registering a suite without formal cases is therefore impossible to do silently.

## Static Domain Logic Registry (531/531)

While the scenario manifest tracks end-to-end test scenarios, `backend-rs/formal/domain_logic_registry.json` fingerprints every production function/method in `portfolio-exact`, `portfolio-core`, and `portfolio-worker/src/jobs/timeline_policy.rs` (plus `const`/`static` items under `tax/` paths) using `formal-logic-gate` (`syn` AST normalization). Only the allowlisted generated files `backend-rs/crates/portfolio-exact/src/statutory_generated.rs` and `backend-rs/crates/portfolio-core/src/xray/generated_catalog.rs` may appear in `excluded_generated`.

| Class | Count | Requirement |
| :--- | ---: | :--- |
| `verified` | 215 | Must carry `evidence` (`strength`: **52** `universal` / **163** `concrete`) citing existing Lean theorems, Kani harnesses, and optional `refinement_kernel`. `universal` requires a parameterized Lean theorem and a Kani harness containing `kani::any()`. |
| `adapter_delegates_to_exact` | 73 | Must set `delegates_to` to an existing `verified` entry in the registry. |
| `non_math` | 243 | Must set `reason` from the closed vocabulary below. |
| **Total** | **531** | |

Closed `non_math` reasons: `builder`, `getter_accessor`, `display_format`, `serde_conversion`, `type_wrapper`, `error_mapping`, `logging_telemetry`.

Managing the registry:
- `python3 scripts/formal/check_domain_logic_registry.py --check` — fail on unregistered items, stale entries, SHA-256 mismatches (reporting `branch_count` delta), broken evidence citations, invalid `delegates_to` targets, invalid `non_math` reasons, or disallowed `excluded_generated` paths.
- `python3 scripts/formal/check_domain_logic_registry.py --self-test` — run the isolated mutation suite covering every failure mode.
- `python3 scripts/formal/check_domain_logic_registry.py --update-hashes` — refresh `sha256` (and existing `branch_count`) **only** on already-classified entries; refuses to auto-classify unregistered items or touch stale entries (exits non-zero).
- `python3 scripts/formal/check_domain_logic_registry.py --check --advisory-diff origin/<base>` — emit a non-blocking warning when a `verified` entry's `sha256` changes relative to `origin/<base>` without a diff in its cited Lean, Kani, or refinement files. Enabled on `pull_request` events in CI's `formal-verification` job.

## Statutory Single Source

`backend-rs/formal/data/statutory_constants.json` is the single source for every statutory literal duplicated between the Lean models and the Rust kernels: the three statutory dates, the CII table, the tax-rate table, the cess rate, and the Section 112A exemption limits. `generate_formal_cases.py` renders it into `portfolio-exact/src/statutory_generated.rs` and `Generated/Statutory.lean`; both are drift-checked. Constants that live on only one side, or that are span arithmetic rather than year-indexed tables (holding-period months, ELSS 3-year lock-in, advance-tax boundaries), stay hand-written and are guarded by the partition/anniversary theorems (`addMonths_leapDay_anniversary`, `advanceTaxQuarter_partition`, `elssLockInExpiry_leapDay`).

## Obligation Classes

Each manifest entry declares one obligation class (currently 88 `exact_value`, 6 `invariant`, 19 `guardrail`). `invariant` and `guardrail` entries also carry `evidence` with an explicit `strength`: `universal` requires a parameterised Lean theorem and a harness containing `kani::any()`; `concrete` must cite the scenario's own generated certificate pair. The registry gate validates every citation against the Lean and Kani sources.

- **`exact_value`** — Lean proves the scenario result matches the model; Kani asserts the production kernel returns the expected fixture value.
- **`invariant`** — Lean proves a universal property for the scenario family; Kani checks a bounded symbolic property plus the scenario's concrete invariant.
- **`guardrail`** — used for XIRR/numeric-solver, string/classification/catalog, or report projections: Lean proves branch/clamp/guard and pure projection conditions; Kani checks the guard/projection kernel in bounds. Solver convergence and formatting/string tolerance remain covered by existing hermetic tests and tolerances; these entries do not claim analytic solver correctness.

## Adding a Scenario

1. Add the test/fixture entry to a registered suite or fixture (synthetic, PII-free data only). Keep all existing expected values and tolerances unchanged.
2. If the suite is inline Rust tests, add/canonicalize the data in the appropriate JSON fixture under `backend-rs/formal/scenarios/` and keep the Rust test assertions unchanged.
3. Add exactly one manifest entry in `backend-rs/formal/scenarios/manifest.json` with the deterministic `id`, `domain`, `obligation`, and `source` reference. Update an inventory entry only if a new source file/collection is introduced.
4. Extend the generator's Lean certifier and Kani adapter for a new domain family (reuse existing ones for existing domains). Hand-written Lean models live under `backend-rs/formal/lean/PortfolioSpec/`; adapters live in `backend-rs/crates/portfolio-formal/src/scenarios/` and must only call `portfolio-exact` or pure decision kernels.
5. Regenerate committed artifacts:
   ```bash
   python3 scripts/formal/generate_formal_cases.py
   python3 scripts/formal/generate_formal_cases.py --check
   ```
   Never hand-edit generated Lean/Rust files.
6. Run the registry gate and full local formal verification:
   ```bash
   python3 scripts/formal/check_formal_scenario_registry.py --self-test
   python3 scripts/formal/check_formal_scenario_registry.py
   bash backend-rs/scripts/verify-formal.sh all
   ```
   Expect `113/113` (or the updated total) and Lean + Kani PASS.

## Local and CI Commands

Install/update pinned tools idempotently (also called by `setup.sh`):
```bash
bash backend-rs/scripts/setup-formal-tools.sh
```

Run formal verification directly (from repository root):
```bash
bash backend-rs/scripts/verify-formal.sh all
bash backend-rs/scripts/verify-formal.sh lean
bash backend-rs/scripts/verify-formal.sh kani
```

Or via root package scripts:
```bash
pnpm run verify:formal
pnpm run verify:formal:lean
pnpm run verify:formal:kani
```

`verify-formal.sh` always runs the generator `--check`, registry `--self-test`, registry completeness gate, `formal-logic-gate` build, and domain-logic gate `--self-test` / `--check` first. `lean` adds the Lean toolchain pin check, no-shortcut scan (`sorry`, `admit`, `native_decide`, custom `axiom`), refinement staleness gate, `lake build --wfail`, and `lake env leanchecker`. `kani` adds the Kani `0.68.0` pin check and `cargo kani --package portfolio-formal --output-format terse --jobs 2`.

The full 12-stage backend pipeline includes both formal stages:
```bash
(cd backend-rs && ./scripts/verify.sh)
```
CI's main `test` job runs `./scripts/verify.sh --skip-formal`; the dedicated CI `formal-verification` job runs Lean (`lean-action` with `axiom-audit`) and Kani (`verify-formal.sh kani`) so stages 8-9 are gated on every push/PR without duplicating Kani execution.

## Guardrails

- **No forbidden Lean shortcuts:** `sorry`, `admit`, `native_decide`, and custom `axiom` declarations are rejected by the static scan, `lake build --wfail`, `leanchecker`, and CI's axiom audit. Generated certificates use kernel-checked `decide`/`rfl` proofs only.
- **No oracle edits:** Never change expected values, tolerances, or golden/parity vectors to make Lean or Kani pass. Fix the implementation/kernel or the formal model instead.
- **Generated code is committed:** `generate_formal_cases.py --check` must pass locally and in CI.

## Kani Budget Warning

The full 144-harness Kani suite measures roughly **11-12 minutes** with `--jobs 2` (693s wall locally on Apple Silicon); each generated scenario harness should finish in seconds. A single harness that reaches `rust_decimal`, `chrono`, `serde`, formatting, allocation, or an unbounded loop can blow the budget to many minutes per harness (a single raw `Decimal` probe took ~380 seconds). Keep harnesses on `portfolio-exact` fixed-width kernels or pure decision paths, use small symbolic bounds and explicit `#[kani::unwind(N)]`, and never relax oracle assertions or tolerances to fit the budget. If a harness becomes slow, optimize the harness/kernel boundary rather than widening timeouts or adding decimal execution.
