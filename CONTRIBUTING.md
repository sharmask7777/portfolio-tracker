# Contributing to Portfolio Tracker

Thank you for contributing to Portfolio Tracker! This guide covers local development setup, workspace architecture, static build-time guardrails, testing, coverage gates, and Docker image publishing.

> [!IMPORTANT]
> Before contributing, please familiarize yourself with the shared domain vocabulary in [CONCEPTS.md](CONCEPTS.md) and the engineering rules in [AGENTS.md](AGENTS.md).

---

## 🛠️ Tech Stack & Prerequisites

- **Rust (1.85+ / Edition 2024) & Cargo** (`backend-rs`)
- **Node.js (v20+) & pnpm (v9+)** (`frontend`, `mobile`, `packages/core-view`)
- **Python 3.10+** (`casparser` PDF parsing bridge)
- **Docker & Docker Compose** (PostgreSQL 15, Redis 7, and containerized builds)

---

## 🚀 Local Development Setup

### Quick Initialization
```bash
chmod +x setup.sh
./setup.sh
```

Or using root `pnpm` workspace commands:
```bash
# Install workspace dependencies
pnpm install

# Start PostgreSQL and Redis
docker compose up -d postgres redis

# Run Rust API and Vite frontend concurrently
pnpm dev

# Build backend (release) and frontend (verified production bundle)
pnpm build
```

### Running Services Individually
- **Backend (`backend-rs`):** `cd backend-rs && cargo run --bin portfolio-api`
- **Frontend (`frontend`):** `pnpm --filter frontend dev`
- **Mobile (`mobile`):** `pnpm --filter mobile dev` (see [mobile/README.md](mobile/README.md) for iOS Simulator, Android Emulator, and native build scripts)

Database initialization is self-healing on startup via `portfolio_db::init_schema(&pool)`—no manual migration commands are required.

---

## 🏛️ Workspace Architecture

### Rust Backend (`backend-rs`)
Organized as a 9-crate Cargo workspace following hexagonal architecture:
1. **`portfolio-core`**: Pure, synchronous, deterministic domain engine (**Zero-I/O** — no database, network, async runtime, or filesystem access; `#![forbid(unsafe_code)]`). Handles holdings aggregation, FIFO lot depletion, Section 112A/111A/50AA/55(2)(ac) tax rules, Brent's method XIRR, CAGR, and Jaccard overlap.
2. **`portfolio-db`**: SQLx PostgreSQL persistence layer (`PortfolioRepository`, `TransactionRepository`, `FamilyRepository`) plus `InMemoryDatabase` for fast Docker-free hermetic testing.
3. **`portfolio-api`**: Axum REST API gateway with camelCase JSON contract parity, JWT authentication, and CORS.
4. **`portfolio-worker`**: Asynchronous job worker supporting BullMQ-compatible Redis queues (`bull:*`) and in-memory fallback for CAS PDF parsing and NAV refreshes.
5. **`portfolio-parity`**: Differential parity harness validating numerical equivalence across synthetic scenarios within strict tolerances: Units $\Delta \le 0.0001$, Money $\Delta \le ₹0.01$, Returns & XIRR $\Delta \le 10^{-6}$.
6. **`portfolio-exact`**: Pure fixed-width integer/rational kernels shared by `portfolio-core`/`portfolio-worker` (banker's rounding, civil dates, statutory tax, FIFO, X-Ray/catalog, performance guards, timeline/decision rules); Zero-I/O, `#![forbid(unsafe_code)]`, with no `rust_decimal`, `chrono`, `serde`, or async dependencies.
7. **`portfolio-formal`**: `#[cfg(kani)]` bounded Kani verification harnesses over `portfolio-exact` and pure decision kernels (generated scenario harnesses + domain properties), never executing decimal arithmetic.
8. **`portfolio-cli`**: Agent-native CLI and REPL for deterministic capital gains tax, performance/XIRR, X-Ray/overlap, CAS parsing/anonymization, synthetic mock scenarios, stateful planning sessions, and repository quality gatekeeping.
9. **`formal-logic-gate`**: `syn`-based AST fingerprinter producing normalized SHA-256 hashes and branch counts for `portfolio-exact`, `portfolio-core`, and `portfolio-worker/src/jobs/timeline_policy.rs` to enforce `domain_logic_registry.json`.

### Web Frontend (`frontend`) & Shared View Core (`packages/core-view`)
- React, TypeScript, Vite, Recharts, Lucide Icons.
- Strict zero-logic view layer: UI components paint pre-computed backend/domain state without performing tax math or persistence calls.

### Mobile App (`mobile`)
- React Native / Expo with Expo Router, `expo-sqlite` offline cache, `expo-secure-store` hardware-backed credentials, biometric unlock, and direct AMFI NAV refreshes (`api.mfapi.in`). See [mobile/README.md](mobile/README.md).

---

## 🛡️ Static Build-Time Guardrails

Portfolio Tracker enforces strict static verification across all workspaces so broken contracts, architectural leaks, dead code, and PII fail at build time:

### Cross-Repo & Privacy Guardrails
- **Anti-PII Static Scan (`scripts/check-privacy-and-pii.py`):** Blocks real PAN patterns, non-synthetic investor identifiers, or real CAS PDF/JSON files. All tests and fixtures must use synthetic data (e.g., `ABCDE1234F`, `ALPAC1001A`, "Aarav Sharma", "Neha Patel").
- **View Layer Boundary Scan (`scripts/check-view-layer-boundaries.py`):** Statically enforces zero business logic in `frontend/src/components/` and `mobile/src/components/` / `mobile/app/` (no statutory tax multiplications, Fisher deflator compounding, tax/drag subtractions, direct DB imports, or calculation engine imports).

### Rust Backend Guardrails
- **ArchUnit Boundary Oracle (`architecture_invariants_test.rs`):** Enforces Zero-I/O and `#![forbid(unsafe_code)]` in `portfolio-core` and `portfolio-exact`, and `#[cfg(kani)]` gating in `portfolio-formal`.
- **Cross-Stack Contract Parity:** TypeScript types in `frontend/src/types/generated/` and `mobile/src/types/generated/` are generated from `backend-rs`. Any API struct change must be re-exported via:
  ```bash
  (cd backend-rs && cargo test --package portfolio-api --test export_bindings)
  git diff --exit-code frontend/src/types/generated mobile/src/types/generated
  ```
- **12-Stage Backend Gate (`backend-rs/scripts/verify.sh`):** `cargo fmt --check`, `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`, `cargo test --workspace`, `cargo deny check`, `cargo machete`, Lean 4 proofs + scenario registry gate (`./scripts/verify-formal.sh lean`), Kani bounded verification (`./scripts/verify-formal.sh kani`), differential parity harness, TypeScript contract bindings drift gate, and privacy guardrail. `--skip-formal` skips stages 8-9 for CI's main `test` job; CI's dedicated `formal-verification` job runs Lean 4.37.1 (`axiom-audit`) and Kani 0.68.0 on every push/PR. Install pinned tools locally with `bash backend-rs/scripts/setup-formal-tools.sh`.
- **Lean 4.37.1 / Kani 0.68.0 Formal Scenario Layer:** All **113** named domain scenarios have a manifest entry, generated Lean 4 certificate, and Kani harness over `portfolio-exact` kernels, backed by a **650-case** Lean↔Rust refinement corpus and statutory SSOT constants (see [backend-rs/formal/README.md](backend-rs/formal/README.md)). Lean rejects `sorry`/`admit`/`native_decide`/custom `axiom`; Kani harnesses never reach `rust_decimal`/`chrono`/`serde`/formatting/allocation code or unbounded loops (full 139-harness suite ~11–12 min with `--jobs 2`). Never edit oracle assertions or tolerances to pass formal checks; generated Lean/Rust files are committed and verified with `--check`.
- **Static Domain Logic Registry (`backend-rs/formal/domain_logic_registry.json`):** `scripts/formal/check_domain_logic_registry.py` (backed by `formal-logic-gate`) enforces **523/523** fingerprinted items (`207` `verified` [`44` `universal` / `163` `concrete`], `73` `adapter_delegates_to_exact`, `243` `non_math`) with closed `non_math` reasons (`builder`, `getter_accessor`, `display_format`, `serde_conversion`, `type_wrapper`, `error_mapping`, `logging_telemetry`). Run `--update-hashes` to refresh `sha256` on already-classified entries only (it refuses to auto-classify new items or touch stale entries); CI PR runs add `--advisory-diff "origin/${{ github.base_ref }}"` to warn when verified hashes change without cited proof-file diffs.

### TypeScript Frontend & Mobile Guardrails
- **Zero-Any & Compiler Rigor (`tsconfig.app.json`):** `strict: true`, `noImplicitAny: true`, `noUncheckedIndexedAccess: true`, `exactOptionalPropertyTypes: true`.
- **Layer Boundaries (`eslint-plugin-boundaries`) & Naming (`eslint-plugin-check-file`):** Utilities cannot import UI components; sibling UI domains cannot import each other's private internals; `PascalCase.tsx` for components and `kebab-case.ts` for utilities.
- **Validated Env Vars (`frontend/src/env.ts`):** Centralized `@t3-oss/env-core` + `zod` validation; direct `import.meta.env` access is prohibited.
- **Dead-Code Auditing (`knip --production`):** Zero unused files, exports, or dependencies (generated Rust bindings preserved).
- **Mobile Maintainability Sensors (`mobile/eslint.config.js`):** File $\le 300$ lines, function $\le 50$ lines, params $\le 3$ (no `eslint-disable max-params`), cyclomatic complexity $\le 10$, zero `any`.

---

## Testing, Coverage & Verification Sequence

### Test Catalogs
- **Backend Test Catalog:** [backend-rs/crates/portfolio-core/tests/README.md](backend-rs/crates/portfolio-core/tests/README.md) (7 suites + 33-vector `golden_tax_vectors.json`)
- **Frontend Test Catalog:** [frontend/tests/README.md](frontend/tests/README.md) (16 Playwright E2E specs + 12 Vitest suites + Page Object Models)

### Full Hermetic Verification Sequence
Run and pass these checks before committing or opening a PR:

```bash
# 0. Privacy & View Layer Boundaries
python3 scripts/check-privacy-and-pii.py
python3 scripts/check-view-layer-boundaries.py --self-test
python3 scripts/check-view-layer-boundaries.py

# 1-9. Rust Backend Verification (or run: cd backend-rs && ./scripts/verify.sh)
# Stages 1-7: formatting, check, clippy, rustdoc, workspace tests, cargo deny, cargo machete
(cd backend-rs && cargo fmt --check)
(cd backend-rs && cargo check --workspace --all-targets)
(cd backend-rs && cargo clippy --workspace --all-targets -- -D warnings)
(cd backend-rs && RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps)
(cd backend-rs && cargo test --workspace)
(cd backend-rs && cargo deny check)
(cd backend-rs && cargo machete)
# Stages 8-9: Lean 4 proofs/registry gate and Kani bounded verification
(cd backend-rs && ./scripts/verify-formal.sh lean)
(cd backend-rs && ./scripts/verify-formal.sh kani)
# Or run both formal stages via root scripts: pnpm run verify:formal (all), pnpm run verify:formal:lean, pnpm run verify:formal:kani
# The formal stages also run the generator drift check + self-test, registry self-test,
# source-coverage policy, obligation-evidence gate, and domain-logic registry gate
# (--self-test / --check after building formal-logic-gate)
# Refresh hashes on already-classified domain_logic_registry.json entries only:
python3 scripts/formal/check_domain_logic_registry.py --update-hashes
# Refinement certificates: regenerate and check the Lean/Rust shared corpus
python3 scripts/formal/generate_refinement_vectors.py --check
# Install pinned Lean 4.37.1 / Kani 0.68.0 tools: bash backend-rs/scripts/setup-formal-tools.sh
# CI main job skips these two stages: (cd backend-rs && ./scripts/verify.sh --skip-formal)

# 10. Differential Parity Harness
(cd backend-rs && cargo run --package portfolio-parity)

# 11. TypeScript Contract Parity
(cd backend-rs && cargo test --package portfolio-api --test export_bindings) && git diff --exit-code frontend/src/types/generated mobile/src/types/generated

# 12. Static Privacy Guardrail (also stage 12 of verify.sh)
python3 scripts/check-privacy-and-pii.py

# 13. Frontend Build & Unit Tests
pnpm --filter frontend build && pnpm --filter frontend test:unit

# 14. Mobile Build Verify & Simulation E2E
pnpm --filter mobile build:verify && pnpm --filter mobile test:e2e

# 15. Blocking Coverage Gates
pnpm test:coverage
```

**Blocking Coverage Thresholds:**
- **Backend (`cargo llvm-cov`):** `portfolio-core` $\ge 93\%$ lines; workspace $\ge 78\%$ lines.
- **Frontend (`vitest`):** Lines $\ge 89\%$, Statements $\ge 87\%$, Funcs $\ge 86\%$, Branches $\ge 72\%$.
- **Mobile (`vitest`):** Lines $\ge 89\%$, Statements $\ge 87\%$, Funcs $\ge 86\%$, Branches $\ge 75\%$.
- **Incremental Diff Coverage (`scripts/check-diff-coverage.py`):** $\ge 85\%$.

### E2E & UAT Suites
- **Web E2E (Local):** `pnpm --filter frontend test:e2e`
- **Web E2E (Docker):** `pnpm --filter frontend test:e2e:docker`
- **Native Mobile Emulators:** `bash mobile/scripts/emulate-android.sh`, `bash mobile/scripts/emulate-ios.sh`, `bash mobile/scripts/run-native-e2e.sh`
- **Full Product UAT Suite:** `pnpm run test:uat` (or `bash scripts/run-uat-suite.sh`) — required before non-trivial PRs.

---

## 🐳 Building & Publishing Docker Images

Ensure `DOCKER_REGISTRY_USER` is set in `.env` (e.g., `shaleenks`).

```bash
# Single-platform build & push
docker compose build
docker compose push

# Multi-architecture build & push (linux/amd64 + linux/arm64)
docker buildx create --use
docker buildx build --platform linux/amd64,linux/arm64 \
  -t ${DOCKER_REGISTRY_USER:-shaleenks}/portfolio-backend:latest ./backend-rs --push
docker buildx build --platform linux/amd64,linux/arm64 \
  -t ${DOCKER_REGISTRY_USER:-shaleenks}/portfolio-frontend:latest -f frontend/Dockerfile . --push
```

---

## 🔀 Git & Commit Rules

- Never use `git push --no-verify`. Husky pre-push hooks and CI workflows enforce mock portfolio, privacy, and build gates.
- Updating tax rules: modify `backend-rs/crates/portfolio-core/src/tax/` and update `tax_oracle_test.rs` + `golden_tax_vectors.json`.
