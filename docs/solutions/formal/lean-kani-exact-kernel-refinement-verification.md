---
module: formal-verification
tags:
  - lean4
  - kani
  - cbmc
  - formal-verification
  - portfolio-exact
  - statutory-ssot
  - refinement-corpus
  - tax-compliance
problem_type: architecture-pattern
date: 2026-12-24
---

# Formal Verification via Exact Integer Kernels, Statutory SSOT & Kernel-Checked Refinement

## Problem & Why Naive Verification Failed

When adding formal verification (Lean 4.37.1 + Kani 0.68.0) to `backend-rs`, running Kani directly against the existing `rust_decimal`-backed `calculate_gain` wrapper produced **6,328 CBMC checks and ~380 seconds for a single concrete scenario** on Apple Silicon. A second simple bounded `Decimal` multiplication timed out past 4 minutes.

Separately, auditing the first formal verification PR (#70) revealed a subtler soundness problem: **Lean and Kani were passing independently on two hand-written, parallel models.** Outside the concrete registered scenario points, Lean's Euclidean-floor `roundDivEven` and Rust's truncation-based `round_div_nearest_even` could silently diverge with both suites green. In addition:

- Statutory literals (dates, CII table, tax rates, cess, Section 112A limits) were duplicated by hand between `Dates.lean` / `Tax/*.lean` and `portfolio-exact`.
- `invariant` manifest labels were not mechanically checked against whether a cited Lean theorem was parameterized or whether a Kani harness contained `kani::any()`.
- New Rust integration test files could be added without ever being classified in the scenario registry.
- Several statutory branches (debt CII-indexed grandfathering, post-Budget 2024 debt without indexation, anchor lot bypass, missing FMV, missing-CII fallback) had no formal certificate.

## Solution Pattern (3-Stage Hardening: B → A → C)

1. **Exact Fixed-Width Production Kernels (`portfolio-exact`):**
   - Extract core math, date, tax, FIFO, X-Ray, performance-guard, and timeline logic into a pure Zero-I/O crate (`Paise = i128`, `Units4 = i128`, `Nav4 = i128`, `Rate { numerator: i128, denominator: i128 }`, `CivilDate`).
   - `#![forbid(unsafe_code)]`, zero `rust_decimal`, `chrono`, `serde`, async, or filesystem deps (enforced by `architecture_invariants_test.rs`).
   - `portfolio-core` and `portfolio-worker` stay as thin adapters; out-of-domain or checked-overflow inputs explicitly fall back to the legacy decimal path unchanged.

2. **Stage B — Structural Hardening (Eliminate Silent Drift):**
   - **Statutory SSOT:** `backend-rs/formal/data/statutory_constants.json` is the single writer for shared dates, CII table (2001–2025), tax rates, cess rate, and Section 112A exemptions, rendered by `scripts/formal/generate_formal_cases.py` into both `statutory_generated.rs` and `Generated/Statutory.lean`.
   - **Obligation Strength Enforcement:** `check_formal_scenario_registry.py` enforces `evidence.strength` (`universal` requires parameterized Lean theorem + `kani::any()` harness; `concrete` must cite its generated pair; `exact_value` forbids extra evidence).
   - **Source Coverage Policy:** Every `backend-rs/crates/*/tests/*.rs` file must be either in `inventory` or in `excluded_sources` with a closed-vocabulary reason and pinned native-test count (30 excluded sources currently).
   - **Generator Self-Test:** Mutation self-tests (`--self-test`) prove flipped fixtures, deleted theorems, unknown domains, and duplicate emissions all fail loudly.

3. **Stage A — Kani Property Hardening:**
   - Mirror Lean's universal theorems as bounded symbolic Kani harnesses (`property_rounding_error_bound`, `property_rounding_tie_even`, `property_rounding_monotone`, `property_classification_cutoffs`, `property_advance_tax_quarter_partition`, `property_itr_table_f_symmetry`, `property_loss_set_off_conservation`, `property_fifo_conservation_wide`, `property_dates_add_months_clamp`, `property_elss_lock_in_boundary`, `property_timeline_valid_days`, `property_xray_weights_wide`, catalog precedence/integrity).
   - Ban `day ≤ 28` shortcuts in new calendar harnesses (generate valid dates via `days_in_month`).
   - Derive `#[kani::unwind(N)]` from kernel capacity constants (`2 * MAX_TRANSACTIONS + 8`).
   - Static ArchUnit guard fails if any Kani property harness asserts only `is_ok()` / `is_some()`.

4. **Stage C — Kernel-Checked Refinement Corpus & Adapter Conformance:**
   - Deterministic seeded corpus (`backend-rs/formal/refinement/vectors.json`, **650 cases**: arithmetic 200, dates 100, classification 100, grandfathering 100, loss_set_off 50, advance_tax 50, performance_guard 50).
   - Canonical discriminant-free `List Int` observation encoding (bool → 0/1, Option → 0 or 1+vals, enum → explicit 1-based `match` on both sides).
   - Real Rust runner emits `rust_results.txt`; `Generated/Refinement.lean` proves one aggregate theorem per kernel (`refine_arithmetic`, `refine_dates`, `refine_classification`, `refine_grandfathering`, `refine_loss_set_off`, `refine_advance_tax`, `refine_performance_guard`) via kernel-checked `by decide` with zero `sorry`/`admit`/`native_decide`/custom `axiom`.
   - Staleness gate in `verify-formal.sh lean` re-runs the Rust runner and fails if committed `rust_results.txt` or `Refinement.lean` drift.
   - Seeded `proptest` conformance tests in `portfolio-core` assert exact-path vs legacy-decimal parity for classification, ELSS, set-off, `normalize_four`, overlap, and absolute return.

## Verified Baseline (Commit `2c4961f`)

| Metric | Verified Value |
| :--- | :--- |
| Registered scenarios | **113/113** (Lean: 113, Kani: 113) |
| Obligation breakdown | 88 `exact_value`, 6 `invariant`, 19 `guardrail` |
| Hand-written Lean theorems | **181** (0 `sorry`, `admit`, `native_decide`, custom `axiom`) |
| Total Kani `#[kani::proof]` harnesses | **139** (113 scenario + 26 property) |
| Refinement corpus | **650** cases across 7 kernels |
| Excluded test sources | **30** (closed-vocabulary reason + pinned test count) |
| `portfolio-exact` unit tests | **56/56** pass |
| ArchUnit invariants | **5/5** pass |
| Lean toolchain | `leanprover/lean4:v4.37.1` (`lake build --wfail` + `leanchecker`, 25s total) |
| Kani toolchain | `0.68.0` / CBMC `6.11.0` (~11–12 min with `--jobs 2`) |

## Known Remaining Gaps & Evolution Roadmap

When adapting to future Finance Ministry / Union Budget, CBDT, and RBI guideline changes:

1. **Unverified Adapter Fallback & Legacy Decimal Path:** Formal proofs cover `portfolio-exact`; out-of-domain overflows and `rust_decimal` fallbacks rely on seeded proptests, not proofs.
2. **XIRR Convergence & Floating-Point Numerics:** Only guard/clamp/branch selection is formally verified; Brent/Newton root-finding remains tolerance-tested (`Δ ≤ 1e-6`).
3. **Time-Indexed Regulatory Regimes:** `statutory_constants.json` currently encodes a static regime snapshot (pre/post July 23, 2024; April 1, 2023; Jan 31, 2018). Supporting arbitrary future Finance Acts (e.g., Union Budget 2025/2026+ surcharge tiers, revised CII, holding-period changes, or RBI LRS/TCS thresholds) requires evolving this schema into **effective-date-versioned rule tables** with automatic Lean disjointness/exhaustiveness proofs across date ranges.
4. **Surcharge, Rebate (Sec 87A), Cess & Slabs:** Currently uses a flat `default_slab` (30%) and 4% cess; progressive slab brackets, marginal relief, and surcharge caps are outside the current formal kernel.
5. **Cross-Border / RBI Rules (FEMA, LRS, TCS, Gold/SGB):** Sovereign Gold Bonds, foreign equity LRS limits, DTAA credits, and future RBI redemption circulars are not yet modeled in `portfolio-exact`.
6. **Direct Rust-to-Lean Extraction:** Today refinement checks 650 sampled + boundary vectors; full deductive equivalence (e.g., via Aeneas/Charon once mature for `i128` checked math) remains a longer-term opportunity.
7. **Doc Drift Prevention:** Commit `2c4961f` bumped scenarios from 112 → 113 and Kani harnesses from 138 → 139 while README/AGENTS/CONTRIBUTING kept older literals (fixed in the accompanying docs update). Adding a lightweight doc-count check to `check_formal_scenario_registry.py` would prevent future drift.
