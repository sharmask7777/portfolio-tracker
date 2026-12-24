---
module: formal-verification
tags:
  - lean4
  - kani
  - aeneas
  - charon
  - refinement
problem_type: architecture-assessment
date: 2026-12-24
---

# Aeneas / Charon Direct Rust-to-Lean Extraction Assessment

**Decision:** Defer direct Rust-to-Lean extraction via Aeneas/Charon for now. Keep the kernel-checked refinement corpus + Kani bounded verification architecture.

## Current Baseline

- **Refinement corpus (`backend-rs/formal/refinement/`):** **650 cases** across 7 `portfolio-exact` kernels (`arithmetic` 200, `dates` 100, `classification` 100, `grandfathering` 100, `loss_set_off` 50, `advance_tax` 50, `performance_guard` 50). Both sides flatten observations into discriminant-free `List Int` encodings; `Generated/Refinement.lean` proves agreement per kernel via `by decide`, staleness-gated against the live Rust runner in `backend-rs/scripts/verify-formal.sh`.
- **Scenario & domain gates:** **113/113** registered domain scenarios (Lean certificates + Kani harnesses), **523/523** AST-fingerprinted items in `domain_logic_registry.json`, and **139** Kani `#[kani::proof]` harnesses (`0.68.0`, ~11–12 min with `--jobs 2`) over `portfolio-exact`.
- **Lean toolchain:** Mathlib-free Lean `v4.37.1`, verified via `lake build --wfail` and `lake env leanchecker` with zero `sorry`, `admit`, `native_decide`, or custom `axiom`.

## Concrete Blockers Today

1. **`i128` Checked Arithmetic Coverage:** `portfolio-exact` (`src/arithmetic.rs`, `src/date.rs`) relies heavily on `i128::checked_add`, `checked_sub`, `checked_mul`, `checked_div`, `checked_rem`, `checked_abs`, `i64::div_euclid`/`rem_euclid`, and `TryFrom` conversions to guarantee overflow-safe exact math. Translating those kernels cleanly without rewriting them away from idiomatic Rust checked `i128` ops remains a blocker for off-the-shelf Aeneas/Charon extraction.
2. **External OCaml & Toolchain Coupling:** Charon couples to a specific nightly `rustc` MIR frontend, and Aeneas requires an OCaml/`opam` toolchain and a compatible Lean target version. The repository already pins Rust (Edition 2024), Lean `v4.37.1`, and Kani `0.68.0`; adding OCaml/`opam` plus a separate Charon nightly increases contributor onboarding friction, platform drift (macOS ARM vs. Linux CI), and supply-chain maintenance.
3. **CI Build-Time & Proof-Maintenance Cost:** Extracted monadic Lean (`Result α`) definitions are verbose and regenerate whenever kernel code shifts, creating recurring proof-repair churn across PRs on top of existing `lake build --wfail`, `leanchecker`, and Kani (`--jobs 2`) CI runtimes. Note also that legacy `rust_decimal` fallback paths in `portfolio-core` remain outside `portfolio-exact`, so extraction would not eliminate the existing `proptest` conformance boundary.

## Upgrade Triggers to Revisit

Re-evaluate direct Rust-to-Lean extraction when one or more of the following hold:

1. Aeneas/Charon ships prebuilt binaries (no local OCaml/`opam` build) supporting Rust Edition 2024 and our pinned Lean version (or a straightforward bump).
2. Checked `i128` arithmetic and Euclidean division/remainder (`div_euclid`/`rem_euclid`) translate directly into clean Lean lemmas without reshaping `portfolio-exact`.
3. A real defect escapes both the 650-case refinement corpus and the 139 Kani harnesses (indicating sampled refinement + bounded model checking is no longer sufficient).
4. Statutory scope expands to higher-risk branching logic (e.g., progressive surcharge/marginal-relief brackets or cross-border FEMA/DTAA rules) where unbounded Rust↔Lean equivalence justifies the CI and maintenance budget.
