# Static Formal-Logic Gate Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Statically fail CI and local verification whenever new or modified pure-domain Rust calculation logic (or `tax/` constants) lacks Lean 4 + Kani verification, while never blocking non-math edits (comments, docstrings, lint attributes, formatting).

**Architecture:** A small standalone Rust crate (`backend-rs/crates/formal-logic-gate`) parses scoped `.rs` files with `syn` and emits canonical JSON containing normalized SHA-256 fingerprints for every non-test function, impl method, and `tax/` `const`/`static` item. A companion Python gate (`scripts/formal/check_domain_logic_registry.py`) validates that JSON against `backend-rs/formal/domain_logic_registry.json`, reusing the Lean theorem / Kani harness / `evidence.strength` validators from `scripts/formal/check_formal_scenario_registry.py`, and wires into `backend-rs/scripts/verify-formal.sh`.

**Tech Stack:** Rust (`syn`, `quote`, `sha2`, `serde_json`, edition `2024`), Python 3 (`argparse`, `json`, `subprocess`, `tempfile`), existing `verify-formal.sh` / GitHub Actions.

**Spec:** [2026-12-24-static-formal-logic-gate-design.md](../specs/2026-12-24-static-formal-logic-gate-design.md)

## Global Constraints

- Reuse `syn` from `backend-rs/Cargo.lock` (no regex-based Rust parsing).
- Workspace lints apply (`unsafe_code = "forbid"`, `clippy::all = deny`, `unwrap_used`/`expect_used`/`panic = deny` in non-test code, `missing_docs = "warn"`).
- Excluded generated files (already drift-checked by `generate_formal_cases.py --check`):
  - `backend-rs/crates/portfolio-exact/src/statutory_generated.rs`
  - `backend-rs/crates/portfolio-core/src/xray/generated_catalog.rs`
- Skip `#[cfg(test)]` modules/items, `#[test]`, and `#[kani::proof]` functions.
- Closed-vocabulary `class`: `verified`, `adapter_delegates_to_exact`, `non_math`.
- Closed-vocabulary `non_math` `reason`: `builder`, `getter_accessor`, `display_format`, `serde_conversion`, `type_wrapper`, `error_mapping`, `logging_telemetry`.
- `--check` must run sub-second over all ~626 functions.
- Never touch `proptests.rs`, `tax_oracle_test.rs`, `fixtures/golden_tax_vectors.json`, or any oracle tolerances.
- Zero PII / synthetic data only in `--self-test` fixtures.

## Review Focus

1. **Comments, docstrings, lint attributes, and `rustfmt` reflows** inside a verified function must produce the exact same SHA-256 digest and pass `--check` with zero registry edits.
2. **Trait impl key collisions** (`impl Display for Foo` vs `impl Foo` or two generic impls `impl Foo<A>` vs `impl Foo<B>`) must produce distinct canonical keys without panicking or overwriting.
3. **Inline `#[cfg(test)]` helper functions inside a `mod tests { ... }` block** (even without `#[test]` on the helper itself) must be skipped so test helpers never pollute the registry.
4. **Stray `const` / `static` tax rate literals** added in `tax/` outside `statutory_generated.rs` must be hashed and rejected unless registered.
5. **`--update-hashes` on a tree with a brand-new unregistered function** must leave the new function unregistered (refuse to auto-classify) and fail a subsequent `--check`.

---

### File Structure

| File | Responsibility |
| :--- | :--- |
| `backend-rs/crates/formal-logic-gate/Cargo.toml` | Standalone crate manifest (`syn` with `full`/`visit`, `quote`, `sha2`, `serde`, `serde_json`, `clap`). |
| `backend-rs/crates/formal-logic-gate/src/lib.rs` | `syn` AST walker, normalizer, SHA-256 hasher, canonical key builder, `branch_count` metadata. |
| `backend-rs/crates/formal-logic-gate/src/main.rs` | Thin CLI (`--root <path> --output json`) emitting `{ "items": { "<key>": { "sha256": "...", "kind": "fn"|"const"|"static", "branch_count": N } } }`. |
| `backend-rs/Cargo.toml` | Register `crates/formal-logic-gate` in `[workspace] members`. |
| `scripts/formal/check_domain_logic_registry.py` | `--check`, `--update-hashes`, `--advisory-diff <base>`, `--self-test`; reuses Lean/Kani validators from `check_formal_scenario_registry.py`. |
| `backend-rs/formal/domain_logic_registry.json` | Canonical committed registry covering all pure-domain functions + `tax/` `const`/`static` items. |
| `backend-rs/scripts/verify-formal.sh` | Run `check_domain_logic_registry.py --self-test` and `--check` across all modes (`all`, `lean`, `kani`). |
| `.github/workflows/e2e.yml` | Pass `--advisory-diff origin/${{ github.base_ref }}` on PRs in the `formal-verification` job. |
| `AGENTS.md`, `CONTRIBUTING.md`, `backend-rs/formal/README.md` | Document the new gate, closed vocabulary, and update commands. |

---

### Task 1: Rust AST Fingerprinter Crate (`formal-logic-gate`)

**Files:**
- Create: `backend-rs/crates/formal-logic-gate/Cargo.toml`
- Create: `backend-rs/crates/formal-logic-gate/src/lib.rs`
- Create: `backend-rs/crates/formal-logic-gate/src/main.rs`
- Modify: `backend-rs/Cargo.toml:3-12` (add `"crates/formal-logic-gate"` to `members`)
- Test: `backend-rs/crates/formal-logic-gate/tests/fingerprinter_test.rs`

**Interfaces:**
- Produces library API in `formal_logic_gate`:
  - `pub struct ItemRecord { pub sha256: String, pub kind: ItemKind, pub branch_count: usize }`
  - `pub enum ItemKind { Fn, Const, Static }`
  - `pub struct ScanReport { pub items: BTreeMap<String, ItemRecord> }`
  - `pub fn scan_workspace(repo_root: &Path, excluded_generated: &[String]) -> Result<ScanReport, String>`
  - `pub fn scan_source_file(rel_path: &str, source: &str) -> Result<BTreeMap<String, ItemRecord>, String>`
- Produces CLI output on stdout: JSON matching `ScanReport` (`{ "items": { "<key>": { "sha256": "...", "kind": "fn"|"const"|"static", "branch_count": N } } }`).

- [ ] **Step 1: Scaffold `Cargo.toml` and register workspace member**

Create `backend-rs/crates/formal-logic-gate/Cargo.toml` inheriting `version`, `edition`, and `[lints] workspace = true`. Depend on `syn = { version = "2", features = ["full", "visit"] }`, `quote = "1"`, `sha2 = "0.10"`, `serde = { workspace = true }`, `serde_json = { workspace = true }`, `clap = { workspace = true }`. Add `"crates/formal-logic-gate"` to `backend-rs/Cargo.toml`.

- [ ] **Step 2: Write failing unit tests in `tests/fingerprinter_test.rs`**

```rust
#[test]
fn comments_docs_lint_attrs_and_whitespace_preserve_hash() {
    let a = "pub fn add_tax(x: i64) -> i64 { x + 1 }";
    let b = "/// Doc\n#[allow(clippy::all)]\n#[inline]\npub fn add_tax( x : i64 ) -> i64 {\n  // comment\n  x  +  1\n}\n";
    let ra = scan_source_file("backend-rs/crates/portfolio-core/src/tax/sample.rs", a).unwrap();
    let rb = scan_source_file("backend-rs/crates/portfolio-core/src/tax/sample.rs", b).unwrap();
    assert_eq!(ra, rb);
}

#[test]
fn operator_and_branch_changes_change_hash_and_branch_count() {
    let a = "pub fn calc(x: i64) -> i64 { x + 1 }";
    let b = "pub fn calc(x: i64) -> i64 { if x > 0 { x - 1 } else { 0 } }";
    let ra = scan_source_file("backend-rs/crates/portfolio-core/src/tax/sample.rs", a).unwrap();
    let rb = scan_source_file("backend-rs/crates/portfolio-core/src/tax/sample.rs", b).unwrap();
    let k = "backend-rs/crates/portfolio-core/src/tax/sample.rs::calc";
    assert_ne!(ra[k].sha256, rb[k].sha256);
    assert!(rb[k].branch_count > ra[k].branch_count);
}

#[test]
fn cfg_test_modules_and_helpers_are_skipped() {
    let src = "pub fn real(x: i64) -> i64 { x }\n#[cfg(test)]\nmod tests { fn helper() {} #[test] fn t() {} }";
    let r = scan_source_file("backend-rs/crates/portfolio-exact/src/sample.rs", src).unwrap();
    assert_eq!(r.len(), 1);
    assert!(r.contains_key("backend-rs/crates/portfolio-exact/src/sample.rs::real"));
}

#[test]
fn trait_impls_and_generic_impls_produce_distinct_keys() {
    let src = "struct Boxed<T>(T);\nimpl Boxed<i32> { pub fn val(&self) -> i32 { self.0 } }\nimpl Boxed<i64> { pub fn val(&self) -> i64 { self.0 } }\nimpl core::fmt::Display for Boxed<i32> { fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result { write!(f, \"{}\", self.0) } }";
    let r = scan_source_file("backend-rs/crates/portfolio-core/src/types.rs", src).unwrap();
    assert_eq!(r.len(), 3);
}

#[test]
fn const_and_static_items_in_tax_paths_are_hashed() {
    let src = "pub const NEW_SURCHARGE_RATE: i64 = 15;\npub static FLAG: bool = true;";
    let r = scan_source_file("backend-rs/crates/portfolio-core/src/tax/rules.rs", src).unwrap();
    assert_eq!(r.len(), 2);
}
```

- [ ] **Step 3: Run tests to verify failure**

Run: `(cd backend-rs && cargo test -p formal-logic-gate)`
Expected: FAIL (library functions not yet implemented).

- [ ] **Step 4: Implement `src/lib.rs` and `src/main.rs`**

Strip attributes matching `doc`, `allow`, `warn`, `expect`, `inline`, `must_use`, `rustfmt`, `cfg_attr` (when wrapping `allow`/`warn`/`doc`). Normalize tokens via `quote::quote!(#item).to_string()` with `syn` spans ignored, then SHA-256 hex digest. Canonical keys:
- Free `fn`: `<rel_path>::<fn_name>`
- Inherent `impl`: `<rel_path>::<normalized_self_ty>::<fn_name>`
- Trait `impl`: `<rel_path>::<<normalized_trait> as <normalized_self_ty>>::<<fn_name>>` (without extra angle brackets: `<rel_path>::<trait> as <self_ty>::<fn_name>`)
- `const` / `static` (only when `rel_path` contains `/tax/`): `<rel_path>::<item_name>`

Skip any module or item carrying `#[cfg(test)]`, `#[test]`, or `#[kani::proof]`. Count `if`, `match` arms, `&&`, and `||` inside `syn::Block` for `branch_count`.

Scoped directories in `scan_workspace`:
- `backend-rs/crates/portfolio-exact/src/` (recursive `.rs`)
- `backend-rs/crates/portfolio-core/src/` (recursive `.rs`)
- `backend-rs/crates/portfolio-worker/src/jobs/timeline_policy.rs`

- [ ] **Step 5: Verify tests and clippy**

Run: `(cd backend-rs && cargo test -p formal-logic-gate && cargo clippy -p formal-logic-gate --all-targets -- -D warnings)`
Expected: 5/5 PASS, 0 clippy warnings.

- [ ] **Step 6: Commit Task 1**

```bash
git add backend-rs/Cargo.toml backend-rs/Cargo.lock backend-rs/crates/formal-logic-gate
git commit -m "feat(formal): add syn-based AST fingerprinter crate (formal-logic-gate)"
```

---

### Task 2: Python Registry & Evidence Gate (`check_domain_logic_registry.py`)

**Files:**
- Create: `scripts/formal/check_domain_logic_registry.py`
- Modify: `scripts/formal/check_formal_scenario_registry.py` (only if needed to export existing Lean/Kani/evidence helper functions cleanly without changing behavior)

**Interfaces:**
- Consumes:
  - `formal-logic-gate` binary stdout JSON (`ScanReport`)
  - `check_formal_scenario_registry.py` helpers for scanning Lean theorems (`theorem <name>` + parameterized check) and Kani harnesses (`#[kani::proof] fn <name>` + `kani::any()` check)
- CLI flags:
  - `--registry <path>` (default: `backend-rs/formal/domain_logic_registry.json`)
  - `--root <path>` (default: repo root)
  - `--check` (default mode)
  - `--update-hashes` (refresh `sha256` ONLY for existing classified entries; never add new entries)
  - `--advisory-diff <git-ref>` (print non-blocking warning if a `verified` function's `sha256` changed while its cited Lean/Kani/refinement files have no diff against `<git-ref>`)
  - `--self-test` (runs isolated temp-tree mutation suite)

- [ ] **Step 1: Write `check_domain_logic_registry.py` including `--self-test`**

Implement validation rules from Spec §4.2–§4.4:
- Reject any discovered key missing from `functions` (new unverified logic).
- Reject any key in `functions` absent from discovered items (stale entry).
- Reject any `sha256` mismatch (naming exact key and `branch_count` delta).
- Validate `class` is in `{"verified", "adapter_delegates_to_exact", "non_math"}`.
- For `verified`: require `evidence.strength` in `{"universal", "concrete"}`, non-empty `lean` and `kani` lists existing in the repo; for `universal`, enforce parameterized Lean theorem and `kani::any()` inside cited Kani harness; validate optional `refinement_kernel` exists in `backend-rs/formal/refinement/vectors.json`.
- For `adapter_delegates_to_exact`: require `delegates_to` referencing an existing `verified` key in `functions`.
- For `non_math`: require `reason` in the 7-item closed vocabulary (`builder`, `getter_accessor`, `display_format`, `serde_conversion`, `type_wrapper`, `error_mapping`, `logging_telemetry`).

Implement `--self-test` covering all 5 spec mutations plus Review Focus #5:
1. Adding a comment/doc/whitespace passes with unchanged hash.
2. Changing `+` to `-` or adding an `if` branch fails and names the function.
3. Adding an unregistered `pub fn` fails.
4. Removing a registered function fails (stale entry).
5. Citing a missing Lean theorem or non-universal theorem on `strength: "universal"` fails.
6. Running `--update-hashes` with a new unregistered function refuses to classify it, and subsequent `--check` fails.

- [ ] **Step 2: Run `--self-test` and ruff**

Run: `python3 scripts/formal/check_domain_logic_registry.py --self-test && ruff check scripts/formal/check_domain_logic_registry.py`
Expected: PASS, 0 lint errors.

- [ ] **Step 3: Commit Task 2**

```bash
git add scripts/formal/check_domain_logic_registry.py scripts/formal/check_formal_scenario_registry.py
git commit -m "feat(formal): add domain logic registry validator with self-test"
```

---

### Task 3: Seed Baseline `backend-rs/formal/domain_logic_registry.json`

**Files:**
- Create: `backend-rs/formal/domain_logic_registry.json`

**Interfaces:**
- Consumes: `formal-logic-gate` scan output + existing Lean theorems (`backend-rs/formal/lean/PortfolioSpec/`), Kani harnesses (`backend-rs/crates/portfolio-formal/src/`), and refinement kernels (`backend-rs/formal/refinement/vectors.json`).

- [ ] **Step 1: Generate initial skeleton of discovered keys + hashes (scratch script, not committed)**

Run `cargo run -q -p formal-logic-gate -- --root ..` and inspect the full list of discovered items across `portfolio-exact/src/`, `portfolio-core/src/`, and `portfolio-worker/src/jobs/timeline_policy.rs`.

- [ ] **Step 2: Deliberately classify every entry**

- **`portfolio-exact/src/`** items: classify as `verified` citing the exact matching Lean theorem(s), Kani harness(es), and `refinement_kernel` (`arithmetic`, `dates`, `classification`, `grandfathering`, `loss_set_off`, `advance_tax`, `performance_guard`).
- **`portfolio-core/src/` & `timeline_policy.rs`** wrappers that call `portfolio-exact`: classify as `adapter_delegates_to_exact` with exact `delegates_to` key.
- **Trivial helpers / `types.rs` wrappers / formatters / builders**: classify as `non_math` with the exact closed-vocabulary `reason`.
- Any `tax/` or calculation function that lacks a matching proof citation **must** be surfaced in the Task 3 report rather than mislabeled as `non_math`.

- [ ] **Step 3: Verify `--check` passes cleanly and quickly**

Run: `time python3 scripts/formal/check_domain_logic_registry.py --check`
Expected: PASS in `< 1s` (after binary is built).

- [ ] **Step 4: Commit Task 3**

```bash
git add backend-rs/formal/domain_logic_registry.json
git commit -m "feat(formal): seed domain_logic_registry.json baseline"
```

---

### Task 4: Wire Into `verify-formal.sh`, CI, and Documentation

**Files:**
- Modify: `backend-rs/scripts/verify-formal.sh` (add `--self-test` and `--check` steps right after `check_formal_scenario_registry.py`)
- Modify: `.github/workflows/e2e.yml` (pass `--advisory-diff origin/${{ github.base_ref }}` in `formal-verification` job on PRs)
- Modify: `backend-rs/formal/README.md`, `AGENTS.md`, `CONTRIBUTING.md`

- [ ] **Step 1: Add the gate to `backend-rs/scripts/verify-formal.sh`**

Right after `▶ Scenario Registry Completeness Gate`, add:
- `▶ Domain Logic Gate Self-Test`: `python3 scripts/formal/check_domain_logic_registry.py --self-test`
- `▶ Domain Logic Registry Gate`: `python3 scripts/formal/check_domain_logic_registry.py --check`

(Build `formal-logic-gate` with `cargo build -q -p formal-logic-gate` if missing/stale so repeated runs stay sub-second.)

- [ ] **Step 2: Wire advisory diff mode in `.github/workflows/e2e.yml`**

In the `formal-verification` job, on `pull_request` events, run `python3 scripts/formal/check_domain_logic_registry.py --check --advisory-diff "origin/${{ github.base_ref }}"`.

- [ ] **Step 3: Update docs (`backend-rs/formal/README.md`, `AGENTS.md`, `CONTRIBUTING.md`)**

Document `domain_logic_registry.json`, the three `class` values, the closed `non_math` reasons, and `--update-hashes`.

- [ ] **Step 4: Run full fast verification**

Run: `bash backend-rs/scripts/verify-formal.sh lean && python3 scripts/check-privacy-and-pii.py`
Expected: PASS (exit 0), confirming generator drift, scenario registry, domain logic gate, refinement staleness, `lake build --wfail`, and `leanchecker` all pass together.

- [ ] **Step 5: Commit Task 4**

```bash
git add backend-rs/scripts/verify-formal.sh .github/workflows/e2e.yml backend-rs/formal/README.md AGENTS.md CONTRIBUTING.md
git commit -m "ci(formal): enforce domain logic gate in verify-formal and CI"
```

---

## Self-Review Check

- **Spec coverage:** §2 goals (AST normalization, new/changed/stale/citation checks, closed vocabulary, advisory diff warning) → Tasks 1–4. §3 scope (`portfolio-exact`, `portfolio-core`, `timeline_policy.rs`, excluded generated files, `#[cfg(test)]`) → Task 1 & 3. §4.4 CLI (`--check`, `--update-hashes`, `--self-test`) → Task 2. `tax/` `const`/`static` hashing → Task 1.
- **No over-complication:** Advisory warning on missing Lean/Kani co-edit (non-blocking), zero duplicated Lean/Kani regex logic (reuses `check_formal_scenario_registry.py`), zero custom Rust parser (reuses `syn`).
- **Proportion:** Concise task list with exact interfaces, assertions, and verification commands; zero full-file code dumps.
