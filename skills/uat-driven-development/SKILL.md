---
name: uat-driven-development
description: Use when building, debugging, or verifying Portfolio Tracker features that span backend APIs, web, or mobile views and require synthetic CAS seeding, emulator UAT, and multimodal visual validation.
---

# UAT-Driven Development

## Overview

End-to-end development loop for Portfolio Tracker that grounds every backend, web, and mobile change in synthetic CAS data, live API JSON inspection, and dual-platform (Android + iOS) multimodal visual verification before opening a PR.

## When to Use

- Fixing a UI/API data translation bug (e.g., mismatched signs, rates, or missing DTO fields)
- Adding or modifying Dashboard, Analytics, Tax, Goals, or Upload user flows
- Preparing a non-trivial PR that must pass `scripts/run-uat-suite.sh` and native emulator UAT

**When NOT to use:** Pure `portfolio-core` math refactors with no API or UI surface (use `cargo test --workspace` + `portfolio-parity`).

## The Loop

### 1. Isolate in a Git Worktree
Create a worktree from `origin/main` and copy `.env` (gitignored, required by Docker Compose in pre-push hooks):
```bash
git worktree add -b <branch> .worktrees/<name> origin/main
cp .env .worktrees/<name>/.env
(cd .worktrees/<name> && pnpm install --frozen-lockfile)
```

### 2. Seed Synthetic CAS Data & Verify API JSON First
Never debug UI before confirming what the backend API actually returns:
1. Start Postgres & Redis: `docker compose up -d postgres redis`
2. Start `portfolio-api` on `:8080` (pointing to `127.0.0.1:5432` & `127.0.0.1:6379`)
3. Seed the Zero-PII master synthetic dataset:
   ```bash
   set -a && source .env && set +a
   docker exec -i portfolio_tracker_db psql -U "${PORTFOLIO_DB_USER}" -d "${PORTFOLIO_DB_NAME}" < scripts/seed_master_synthetic_dataset.sql
   ```
4. **Password hash gotcha:** `seed_master_synthetic_dataset.sql` inserts plaintext `'password123'` for `synthetic.master@example.com`. Register `admin@example.com` (`password123`) via `POST /api/auth/register` and copy its hashed password to `synthetic.master@example.com` in `psql` before logging in:
   ```sql
   UPDATE "User"
   SET password = (SELECT password FROM "User" WHERE email = 'admin@example.com')
   WHERE email = 'synthetic.master@example.com';
   ```
5. Fetch `/api/portfolio/summary?cpiInflationRate=0.06&marginalTaxBracket=0.30` with the bearer token and record exact expected DTO values (`metrics.drags.stages`, `purchasingPowerValue`, `benchmarkSpread`, etc.).

### 3. Implement with Contract Parity & Guardrails
- Follow `AGENTS.md`:
  - Re-export TS bindings after any Rust DTO change: `(cd backend-rs && cargo test --package portfolio-api --test export_bindings)`
  - Keep Web (`frontend/src/components/`) and Mobile (`mobile/src/components/`, `mobile/app/`) as pure rendering layers (`python3 scripts/check-view-layer-boundaries.py`)
  - Enforce Zero-PII (`python3 scripts/check-privacy-and-pii.py`)
- Mandatory per `AGENTS.md` §3: execute all 4 specialist review roles (`cx-frontend-auditor`, `finance-visual-auditor`, `code-quality-auditor`, `mobile-offline-auditor`) before merging non-trivial features, and invoke `tax-statutory-auditor` for any tax or statutory logic changes.
- Prefer subagent-driven implementation with per-task spec/quality reviews.

### 4. Dual-Platform Native Emulator UAT & Multimodal Inspection
Never rely on unit tests or web mocks alone for mobile features:
1. **iOS Simulator (`iPhone 17 Pro`):** Build/launch via `bash mobile/scripts/emulate-ios.sh` (Debug builds pair with Metro: `cd mobile && npx expo start --port 8081 --clear`), run Maestro tap/assert flows, and capture `xcrun simctl io booted screenshot <path>`.
2. **Android Emulator (`Medium_Phone_API_37.0`):** Rebuild release APK (`./gradlew assembleRelease --no-daemon` or `bash mobile/scripts/emulate-android.sh --rebuild`), install (`adb install -r`), run `01-credential-login.yaml` (`clearState: true`) to wipe stale SQLite (`portfolio.db`) and SecureStore state, then run your feature Maestro flow and capture `adb -s emulator-5554 exec-out screencap -p > <path>`.
3. **Multimodal Visual Audit (up to 5 passes):** Inspect every screenshot with `read_file` and verify:
   - Exact numerical & sign parity against the live API JSON from Step 2
   - Correct semantic colors (e.g., positive vs. negative returns/drags)
   - No clipping, overlap, or `NaN` across `375px`+ viewports

### 5. Full Hermetic Gate & PR
1. Stop any local `:8080` / Docker `postgres`/`redis` started in Step 2 (`docker compose down`) so `.husky/pre-push` can bring up the clean full Docker Compose stack on `:8082`.
2. Run `pnpm test:coverage` and `pnpm run test:uat` (`scripts/run-uat-suite.sh`).
3. Run `git push -u origin <branch>` (never `--no-verify`) so `.husky/pre-push` validates all 12 stages (ruff, anti-PII, view-layer boundaries, Rust verify, `llvm-cov >= 78%`, `portfolio-parity`, `core-view`, `mobile build:verify` & `test:e2e`, `frontend build` & `test:unit`, `check-diff-coverage.py >= 85%`, Docker Compose build & parity).
