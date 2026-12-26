# Cross-Platform Visual Parity & Shared Data-Layer Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (inline execution) or superpowers:subagent-driven-development. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Eliminate every live visual, layout, terminology, and correctness discrepancy between Desktop Web (Playwright @ `1280×900`) and Native Mobile (Android `Medium_Phone_API_37.0` / iOS `iPhone 17 Pro Max`) by moving shared view-model logic into `@portfolio/core-view` and hardening the pure view layers.

**Architecture:** Extract duplicated currency/date formatters, canonical asset classification/colors, scope breakdown aggregation, dynamic Indian Financial Year utilities, history range/sampling helpers, and shared UI terminology into `@portfolio/core-view` (`packages/core-view/src/`). Keep both `frontend/` and `mobile/` view layers strictly pure rendering layers (`check-view-layer-boundaries.py`) with zero business logic duplication.

**Tech Stack:** TypeScript (`strict`, `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`), React 19 + Vite (Web), React Native / Expo Router (Mobile), Vitest, Playwright, Maestro + ADB, `xcrun simctl`.

## Global Constraints

- Zero `any` in `frontend/src/`, `mobile/src/`, and `packages/core-view/src/`.
- View layers must pass `python3 scripts/check-view-layer-boundaries.py`.
- Mobile files must stay ≤ 300 lines, functions ≤ 50 lines, params ≤ 3, cyclomatic complexity ≤ 10.
- Zero real PII; only synthetic data (`synthetic.master@example.com`, `Aarav Sharma`, `Priya Sharma`).
- Keep backend/oracle invariants untouched (no modifications to `proptests.rs`, `tax_oracle_test.rs`, or `golden_tax_vectors.json`).

## Review Focus

- Single-point historical snapshot (`1` data point) renders a clear value/date callout instead of a lone floating dot on both Web and Mobile.
- Narrow treemap cells (`width < 90px`) suppress clipped secondary labels cleanly on both Web and Mobile.
- Mobile status bar icons remain legible (`style="light"`) on `#09090b` dark background across all routes.
- Bottom tab bar renders all 7 tab labels without ellipsis truncation (`Dashb...`, `Analyti...`).
- Modal dialogs close cleanly on `Escape` key press (Web) and handle keyboard insets cleanly (Mobile).

---

### Task 1: Shared `@portfolio/core-view` Modules (TDD)

**Files:**
- Create: `packages/core-view/src/assets/asset-classification.ts`
- Create: `packages/core-view/src/assets/asset-classification.test.ts`
- Create: `packages/core-view/src/scope/scope-breakdowns.ts`
- Create: `packages/core-view/src/scope/scope-breakdowns.test.ts`
- Create: `packages/core-view/src/tax/financial-year.ts`
- Create: `packages/core-view/src/tax/financial-year.test.ts`
- Create: `packages/core-view/src/history/history-utils.ts`
- Create: `packages/core-view/src/history/history-utils.test.ts`
- Create: `packages/core-view/src/formatters/date.ts`
- Create: `packages/core-view/src/formatters/date.test.ts`
- Create: `packages/core-view/src/constants/labels.ts`
- Modify: `packages/core-view/src/index.ts`

- [ ] Add `ASSET_CLASSES`, `ALLOCATION_COLORS`, `normalizeAssetClass`, `hasToken`, `matchCategory`, `matchTokens` to `core-view`.
- [ ] Add `computeScopeBreakdowns` (total valuation, PAN map, total folio count, unique PAN count, corpus share %) to `core-view`.
- [ ] Add `getCurrentFinancialYear` and `getRecentFinancialYears` (Indian FY April–March) to `core-view`.
- [ ] Add `HISTORY_RANGE_PRESETS`, `filterHistoryByRange`, and `sampleHistoryPoints` to `core-view`.
- [ ] Add `formatDisplayDate` (short Indian date format) to `core-view`.
- [ ] Add canonical `UI_LABELS` (`BROKER_VIEW`, `REALITY_CHECK`, `NET_WORTH`, `CONSOLIDATED_FAMILY`, etc.) to `core-view`.
- [ ] Re-export all new modules from `packages/core-view/src/index.ts` and verify `pnpm --filter @portfolio/core-view test`.

### Task 2: Wire Mobile to `@portfolio/core-view` & Fix P0 Mobile Bugs

**Files:**
- Modify: `mobile/src/services/asset-classification.ts` (re-export from `@portfolio/core-view`)
- Modify: `mobile/src/components/AssetAllocationCard.tsx` (use `ALLOCATION_COLORS` from `@portfolio/core-view` — eliminates `#38bdf8` vs `#3b82f6` mismatch and missing `Hybrid`)
- Modify: `mobile/src/components/Navigation/ScopeSelectorHeader.tsx` (use `computeScopeBreakdowns` from `@portfolio/core-view`)
- Modify: `mobile/src/components/Holdings/holding-adapters.ts` (normalize asset class badge via `normalizeAssetClass` so Arbitrage/Debt funds stop rendering `EQUITY`)
- Modify: `mobile/src/components/NetWorthCard.tsx` (use `formatIndianRupee` integer precision matching Web, stop mixing absolute ₹ gain with annualized XIRR %, add `+` sign on positive gain, use canonical `UI_LABELS`)
- Modify: `mobile/src/components/Dashboard/RealityCheckModeToggle.tsx` (use canonical `UI_LABELS.BROKER_VIEW` / `REALITY_CHECK`)
- Modify: `mobile/src/components/Tax/TaxSummaryCard.tsx` (derive default `availableFYs` dynamically from `getRecentFinancialYears()`)
- Modify: `mobile/src/components/Auth/CredentialLoginForm.tsx` (fix `Docker (:8082)` vs `Local Dev (:8080)` preset URL constants so both don't collide!)
- Modify: `mobile/app/_layout.tsx` (`<StatusBar style="light" />` for dark theme legibility)
- Modify: `mobile/app/(tabs)/_layout.tsx` (fix tab label truncation on 7-tab bottom bar)
- Modify: `mobile/app/(tabs)/upload.tsx` & `mobile/app/(tabs)/settings.tsx` (add safe-area top inset padding)
- Modify: `mobile/src/components/Analytics/SvgTreemap.tsx` (suppress clipped secondary text on narrow cells)
- Modify: `mobile/src/components/Dashboard/chart-components.tsx` (clean single-snapshot callout instead of lone floating dot)
- Modify: `mobile/app/(tabs)/index.tsx` (dynamic Online/Offline header eyebrow instead of hardcoded `OFFLINE PORTFOLIO`)
- Modify: `mobile/e2e/flows/04-analytics-tax-ssot.yaml` (update hardcoded `"18 Companies"` assertion to live `"14 Companies"` or generic regex)

### Task 3: Wire Web to `@portfolio/core-view` & Fix P0/P2 Web Visual Bugs

**Files:**
- Modify: `frontend/src/components/Dashboard/DashboardHeaderBar.tsx` (add gap between `LayoutDashboard` icon and `Portfolio Tracker` text)
- Modify: `frontend/src/components/Family/FamilySelector.tsx` (use `computeScopeBreakdowns` from `@portfolio/core-view`)
- Modify: `frontend/src/App.css` (prevent `.family-selector-container` from clipping `Priya Sharma BLPAC2002B` underneath action buttons at `1280px` width)
- Modify: `frontend/src/components/Dashboard/HistoryChart.tsx` (use `HISTORY_RANGE_PRESETS`, `filterHistoryByRange`, `sampleHistoryPoints`, `formatDisplayDate` from `@portfolio/core-view`, default to `'ALL'` or clean single-point snapshot card)
- Modify: `frontend/src/components/Dashboard/HistoricalHighlightsCard.tsx` (use `formatIndianRupee` and `formatDisplayDate` from `@portfolio/core-view`)
- Modify: `frontend/src/components/Dashboard/CasUploadModal.tsx` (add `Escape` key handler & backdrop click close)
- Modify: `frontend/src/components/Tax/HarvestOpportunitiesTable.tsx` (remove clipping `maxHeight: 260px` cutoff and add `whiteSpace: 'nowrap'` on Gain cell)
- Modify: `frontend/src/components/Tax/TaxHeader.tsx` (prevent right-edge overflow on FY dropdown)
- Modify: `frontend/src/components/Analytics/IntersectionControls.tsx` (widen search input so placeholder doesn't clip)
- Modify: `frontend/src/components/Analytics/IntersectionTable.tsx` (`whiteSpace: 'nowrap'` on sector badges)
- Modify: `frontend/src/components/Analytics/TreemapSvgCanvas.tsx` (suppress clipped labels on narrow cells)

### Task 4: Re-Capture & Verify All Gates

- [ ] Run `pnpm --filter @portfolio/core-view test`
- [ ] Run `python3 scripts/check-view-layer-boundaries.py`
- [ ] Run `pnpm --filter frontend build:verify && pnpm --filter frontend test:unit`
- [ ] Run `pnpm --filter mobile build:verify && pnpm --filter mobile test:e2e`
- [ ] Rebuild/capture fresh Web Playwright screenshots into `screenshots/audit/`
- [ ] Perform final multimodal visual check of every fixed screen
