# Design: Static Formal-Logic Gate for Pure Domain Calculation Modules

**Date:** 2026-12-24  
**Status:** Draft for approval  
**Extends:** [2026-12-22-lean-kani-coverage-hardening-design.md](2026-12-22-lean-kani-coverage-hardening-design.md) (PR #71 / #72)

---

## 1. Intent and the Why

Today, `scripts/formal/check_formal_scenario_registry.py` enforces formal coverage over **test files and fixture JSONs** (`backend-rs/crates/*/tests/*.rs`, `golden_tax_vectors.json`, `portfolio_scenarios.json`). It has **zero visibility into production source files**.

As a result, a developer or AI agent can:
- add a brand-new tax rule, statutory branch, or financial calculation function in `portfolio-core/src/` or `portfolio-exact/src/` (or `portfolio-worker/src/jobs/timeline_policy.rs`), or
- alter an existing tax formula's edge case,

and as long as they do not add a new `tests/*.rs` file (or only add an inline unit test inside an existing file), **every formal verification gate stays green**.

The goal is to fail **statically and automatically** whenever new or changed pure-domain mathematical logic lacks Lean 4 + Kani verification—while **never blocking non-math edits** (comments, docstrings, formatting, `rustfmt` reflows, or logging).

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- Cover **every pure domain calculation module** in the workspace:
  - `backend-rs/crates/portfolio-exact/src/**/*.rs` (excluding generated files)
  - `backend-rs/crates/portfolio-core/src/**/*.rs` (excluding generated files)
  - `backend-rs/crates/portfolio-worker/src/jobs/timeline_policy.rs`
- Strip comments, docstrings, attributes irrelevant to semantics (e.g., `#[allow(...)]`, `#[doc = ...]`), and whitespace/formatting before hashing each function via a real Rust AST parser (`syn`, already in `backend-rs/Cargo.lock`).
- Fail immediately in `verify-formal.sh`, `verify.sh`, and CI if:
  1. a **new** function appears in scope without a registry entry;
  2. an existing function's **normalized AST fingerprint** changes without updating its entry in `backend-rs/formal/domain_logic_registry.json`;
  3. a registry entry becomes **stale** (points to a removed/renamed function);
  4. a `verified` entry cites a **non-existent** Lean theorem, Kani harness, or refinement kernel—or claims `universal` strength without a parameterized Lean theorem and a symbolic `kani::any()` harness;
  5. a `non_math` entry uses a reason outside the closed vocabulary.
- Make PR reviews unmistakably surface math/logic changes via the explicit fingerprint diff in `domain_logic_registry.json`.
- Keep the gate **simple and low-friction**: warn (do not hard-fail) when a `verified` function's fingerprint changes without touching its cited Lean/Kani/refinement files, so equivalent refactors and optimizations are never artificially blocked.

### Non-Goals
- Formally verifying SQL, HTTP/Axum handlers, auth middleware, CLI I/O, frontend, or mobile code.
- Requiring git-diff co-edits of `.lean` / `portfolio-formal` files as a hard CI failure when an existing proof still holds.
- Replacing `check_formal_scenario_registry.py`, `generate_formal_cases.py --check`, Lean proofs, Kani harnesses, or the 650-case refinement corpus.
- Building a custom Rust parser or fragile regex scanner when `syn` is already available in `Cargo.lock`.

### Anti-Goals
- Failing on comments, doc comments, blank lines, trailing commas, or `cargo fmt` changes.
- Allowing an open-ended free-text `skip` or `ignore` comment (like `// formal-ignore`) that lets math silently bypass review.
- Putting `#[cfg(test)]` functions into the registry—unit/property tests stay policed by `check_formal_scenario_registry.py`.
- Over-complicating the tool with inter-procedural call-graph proofs or symbolic equivalence checks; simple, deterministic AST fingerprinting plus existing proof gates is sufficient.

---

## 3. Scope & Current Surface (Recon)

Baseline scan at commit `486b604`:
- **~626 functions** across `portfolio-exact/src/**/*.rs`, `portfolio-core/src/**/*.rs`, and `portfolio-worker/src/jobs/timeline_policy.rs` (excluding `*_test` items).
  - `portfolio-exact/src/`: 104 functions (all pure integer/rational kernels; excluding `statutory_generated.rs`).
  - `portfolio-core/src/`: ~505 functions (including 140 wrapper/newtype helpers in `types.rs`, ~177 in `tax/`, ~73 in `holdings/`, ~63 in `performance/`, ~62 in `xray/`, plus small helpers in `classification.rs`, `insights.rs`, `parser.rs`; excluding `xray/generated_catalog.rs`).
  - `portfolio-worker/src/jobs/timeline_policy.rs`: 17 functions.
- **Excluded generated files** (already drift-gated by `generate_formal_cases.py --check`):
  - `backend-rs/crates/portfolio-exact/src/statutory_generated.rs`
  - `backend-rs/crates/portfolio-core/src/xray/generated_catalog.rs`
- **Excluded test code:** any `mod tests` or item annotated with `#[cfg(test)]` / `#[test]` / `#[kani::proof]`.

---

## 4. Architecture & How It Works

### 4.1 AST Hasher (Single Small Rust Binary or `cargo test` Guard)

Use `syn` (full AST) + `quote` + `sha2` (or a minimal helper binary in a dedicated tool crate / existing `portfolio-formal` non-`kani` bin—builder's choice). For every scoped `.rs` file:

1. Parse the file with `syn::parse_file`.
2. Skip `#[cfg(test)]` modules and items, and generated files listed in §3.
3. Visit every free `fn`, every `impl` method (`ImplItem::Fn`), and (in `tax/` modules) every `const`/`static` item, assigning a stable canonical key:
   `<repo-relative-path>::<NormalizedSelfType:: if impl><fn_name>`
   (handling trait impls as `<path>::<Trait as NormalizedSelfType>::<fn_name>` so keys never collide).
   Hashing non-generated `const`/`static` items in `tax/` ensures a stray `const NEW_SURCHARGE_RATE` cannot slip past without a registry entry (generated `statutory_generated.rs` remains excluded because `generate_formal_cases.py --check` already gates it).
4. **Normalize** each function before hashing:
   - **Keep:** signature (parameter types, return type, generics, visibility if `pub`), `unsafe` / `const` qualifiers, and the full normalized body token stream (`syn::Block`).
   - **Strip:** line/block comments, `#[doc = "..."]`, `///`, `//!`, `#[allow(...)]`, `#[warn(...)]`, `#[expect(...)]`, `#[inline]`, `#[must_use]`, and all whitespace/formatting differences (canonicalized via `quote::ToTokens` token spacing).
   - **Result:** Reformatting with `rustfmt`, fixing typos in comments, adding docstrings, or moving blank lines produce the **exact same SHA-256 hex digest**. Adding an `if`, changing `10` to `12`, swapping `+` for `-`, changing a cutoff date literal, or changing a return type produces a **different digest**.
5. Also record lightweight **structural metadata** (optional, informational in output): `branch_count` (`if`/`match` arms/`&&`/`||`) to help reviewers spot newly added edge cases immediately.

### 4.2 Registry Schema (`backend-rs/formal/domain_logic_registry.json`)

Every discovered function must have **exactly one** entry:

```json
{
  "version": 1,
  "excluded_generated": [
    "backend-rs/crates/portfolio-exact/src/statutory_generated.rs",
    "backend-rs/crates/portfolio-core/src/xray/generated_catalog.rs"
  ],
  "functions": {
    "backend-rs/crates/portfolio-exact/src/tax/grandfathering.rs::compute_deemed_cost": {
      "sha256": "a1b2c3...",
      "class": "verified",
      "evidence": {
        "strength": "universal",
        "lean": ["deemedCost_ge_actual", "deemedCost_loss_limitation"],
        "kani": ["property_grandfathering_bounds"],
        "refinement_kernel": "grandfathering"
      }
    },
    "backend-rs/crates/portfolio-core/src/tax/grandfathering.rs::compute_deemed_cost": {
      "sha256": "d4e5f6...",
      "class": "adapter_delegates_to_exact",
      "delegates_to": "backend-rs/crates/portfolio-exact/src/tax/grandfathering.rs::compute_deemed_cost"
    },
    "backend-rs/crates/portfolio-core/src/tax/mod.rs::TaxReport::with_pan": {
      "sha256": "789abc...",
      "class": "non_math",
      "reason": "builder"
    }
  }
}
```

#### Closed Vocabulary for `class`
- **`verified`**: Core mathematical/rule logic proven directly by Lean 4 + Kani. Requires `evidence`:
  - `strength`: `"universal"` (parameterized Lean theorem + `kani::any()` harness) or `"concrete"` (scenario certificate pair; allowed for guardrails/decision tables).
  - `lean`: non-empty list of Lean theorem names (verified to exist in `backend-rs/formal/lean/`).
  - `kani`: non-empty list of `#[kani::proof]` harness names (verified to exist in `backend-rs/crates/portfolio-formal/src/`).
  - `refinement_kernel`: optional kernel name in `backend-rs/formal/refinement/vectors.json`.
- **`adapter_delegates_to_exact`**: Production wrapper in `portfolio-core` / `portfolio-worker` that converts domain types and delegates to a `verified` `portfolio-exact` function. Must set `delegates_to` pointing to a valid `verified` key in the registry.
- **`non_math`**: Purely non-mathematical code. Must set `reason` from this **closed vocabulary**:
  - `builder` (`new`, `with_*` fluent constructors)
  - `getter_accessor` (trivial field reads, `as_str`, `is_empty`)
  - `display_format` (`Display`, formatting, CSV/JSON rendering strings)
  - `serde_conversion` (`From`, `Into`, `Serialize`, `Deserialize`, DTO mapping)
  - `type_wrapper` (newtype arithmetic/validation boilerplate in `types.rs`)
  - `error_mapping` (error construction/conversion)
  - `logging_telemetry` (pure tracing/diagnostic helpers)

No function in `portfolio-exact/src/tax/` or `portfolio-core/src/tax/` may silently default to `non_math` without an explicit registry entry visible in PR review.

### 4.3 Non-Math Bypass & Review Ergonomics

- **Comments, docstrings, blank lines, `rustfmt`:** Pass automatically with **zero edits** to `domain_logic_registry.json`.
- **Renaming/moving a non-math helper or adding a builder:** Requires one-line `non_math` entry with a closed-vocabulary `reason` (easy to spot in diff review).
- **Adding new tax/domain math or changing an existing formula/branch:** Fails hard until:
  1. the function's entry is added/updated in `domain_logic_registry.json` (with its new SHA-256);
  2. its cited Lean theorem(s) and Kani harness(es) exist and satisfy `strength` rules;
  3. `verify-formal.sh` (Lean, refinement staleness gate, Kani) passes.
- **Advisory warning (non-blocking):** In CI/PR mode, if a `verified` function's `sha256` changed while its cited Lean/Kani/refinement files have no diff against base branch, print a clear warning reminding the reviewer to double-check proof coverage—without blocking legitimate math-preserving refactors.

### 4.4 CLI & Pipeline Integration

Add a single fast command (sub-second on all ~626 functions):
- `--check` (default in CI & `verify-formal.sh`): fails on any unregistered function, hash mismatch, stale key, invalid `class`/`reason`, or missing/weak Lean/Kani/refinement citation.
- `--update-hashes`: updates `sha256` **only** for already-classified functions whose `class`/`evidence` is already present (never auto-classifies new functions—new functions must be classified deliberately).
- `--self-test`: creates a temporary fixture tree and asserts that:
  1. adding a comment/doc/whitespace **passes** with identical hash;
  2. changing `+` to `-` or adding an `if` branch **fails** and names the function;
  3. adding an unregistered `pub fn` **fails**;
  4. removing a registered function **fails** (stale entry);
  5. citing a missing Lean theorem or weak `invariant` proof **fails**.

Wired into:
- `backend-rs/scripts/verify-formal.sh` (runs in **all** modes: `all`, `lean`, `kani`, right after `check_formal_scenario_registry.py`) — therefore automatically runs in `verify.sh`, `.husky/pre-push`, and CI's `formal-verification` job.

---

## 5. Constraints

- Must reuse `syn` from the existing `backend-rs/Cargo.lock` (no fragile Python regex parsing of Rust).
- Must stay strictly sub-second for `--check` so it adds negligible latency to local verification and pre-push.
- Must not touch `proptests.rs`, `tax_oracle_test.rs`, `fixtures/golden_tax_vectors.json`, or any oracle tolerances.
- Zero PII / synthetic data only in `--self-test` fixtures.

---

## 6. Calls Made by the Designer (For Review)

- **Advisory warning vs. hard fail on Lean/Kani co-edit:** Hard-failing when an already-verified function changes without editing `.lean` files would block valid optimizations/refactors whose existing proofs still hold. Per your direction ("don't over complicate"), this is a **non-blocking warning** while the **SHA-256 registry update + passing Lean/Kani/refinement** remain hard blockers.
- **One unified registry JSON (`domain_logic_registry.json`)** rather than splitting per crate, matching the single-manifest pattern of `backend-rs/formal/scenarios/manifest.json`.
- **Closed-vocabulary `non_math` reasons** so a reviewer can immediately see if someone tries to mislabel tax math as `getter_accessor`.
- **Hashing `const`/`static` items inside `tax/` modules** (in addition to all `fn`/method items) so new hardcoded tax literals outside `statutory_constants.json` are caught immediately.
- **No `--auto-classify` flag:** `--update-hashes` only refreshes hashes for existing entries; brand-new functions require an explicit human/agent classification entry.

---

## 7. What's Left to the Builder

- Exact packaging of the AST hasher (small standalone binary crate under `backend-rs/crates/formal-logic-gate` vs. a helper binary target in an existing workspace crate) — choose whichever minimizes Cargo workspace churn and `cargo-machete` / `cargo-deny` friction.
- Exact reuse of the Lean theorem / Kani harness discovery logic from `scripts/formal/check_formal_scenario_registry.py` (either invoke a shared Python validator on the emitted JSON or validate in Rust directly—prefer sharing the existing validator to avoid duplicating theorem/harness regex logic).
- Initial baseline seeding of `backend-rs/formal/domain_logic_registry.json` covering all ~626 functions across `portfolio-exact`, `portfolio-core`, and `timeline_policy.rs`.
- Optional follow-up: documenting the new gate in `AGENTS.md`, `CONTRIBUTING.md`, and `backend-rs/formal/README.md` once merged.
