---
title: "Cross-Tab Synchronous Portfolio Scope Propagation and Backend Purchasing Power SSoT Calculation"
date: "2026-11-30"
category: "mobile"
problem_type: "architecture_pattern"
module: "mobile"
component: "portfolio-scope-context"
severity: "high"
applies_when:
  - "Sharing active family member or PAN scope synchronously across decoupled tab navigators in React Native"
  - "Preserving asynchronous hardware keystore persistence (expo-secure-store) without UI hydration race conditions"
  - "Computing inflation purchasing power drag and deflators without violating View Layer Zero-Business-Logic boundaries"
tags:
  - "mobile"
  - "react-native"
  - "expo-router"
  - "portfolio-scope"
  - "subscriber-store"
  - "purchasing-power"
  - "cpi-deflator"
  - "backend-ssot"
  - "view-boundary"
---

# Cross-Tab Synchronous Portfolio Scope Propagation and Backend Purchasing Power SSoT Calculation

## Context
In our cross-platform portfolio tracking architecture, portfolio views can be filtered by **Active Portfolio Scope**: either `consolidated` (family-wide aggregation) or `member` (filtered to a specific investor PAN profile).

On mobile (`mobile/app/(tabs)/`), tabs (`index.tsx`, `analytics.tsx`, `holdings.tsx`, `insights.tsx`, `tax.tsx`) are mounted in parallel by Expo Router. Previously, each tab instantiated `usePortfolioScope({ storageAdapter: secureStoreScopeStorageAdapter })` independently from `@portfolio/core-view`. Because `usePortfolioScope` maintained its own local React state, selecting a family member on the Overview tab left sibling tabs on stale or consolidated scopes. Furthermore, reading from `expo-secure-store` is asynchronous, causing flashes of consolidated data before saved scopes hydrated.

Concurrently, the "Reality Check" presentation card displays nominal value, post-tax value, and real purchasing power value after factoring in compound CPI inflation drag over a statutory 3-year horizon. Previously, the backend `get_portfolio_summary` endpoint initialized `purchasing_power_value` and `purchasing_power_loss` to `None` or `Decimal::ZERO`, forcing client view layers to either perform deflator arithmetic or display unadjusted values—violating the static View Layer Zero-Business-Logic boundary.

---

## Guidance

### 1. Cross-Tab Singleton Subscriber Store (`PortfolioScopeContext.tsx`)
Rather than introducing heavy, top-level React context providers that trigger widespread tree re-renders, implement an external subscriber store pattern:
- **Module-Level State**: Maintain a single module-scoped `sharedScope: PortfolioScope` variable.
- **Synchronous Notification**: Maintain a `listeners = new Set<(scope: PortfolioScope) => void>()`. When any tab updates the scope (`setMemberScope`, `setConsolidated`, or `resetScope`), notify all registered listeners immediately in the same event loop tick.
- **Asynchronous Hardware Persistence**: Lazy-load the persisted scope from `expo-secure-store` once on first subscription (`ensureHydrated()`), and persist updates asynchronously without blocking UI transitions (`void secureStoreScopeStorageAdapter.setItem(...)`).

```typescript
// mobile/src/context/PortfolioScopeContext.tsx
let sharedScope: PortfolioScope = { type: 'consolidated' };
let hydrationStarted = false;
const listeners = new Set<(scope: PortfolioScope) => void>();

function notifyListeners(nextScope: PortfolioScope): void {
  sharedScope = nextScope;
  listeners.forEach((listener) => listener(nextScope));
}

export function useSharedPortfolioScope(): UsePortfolioScopeResult {
  const [scope, setScope] = useState<PortfolioScope>(() => {
    ensureHydrated();
    return sharedScope;
  });

  useEffect(() => {
    listeners.add(setScope);
    return () => {
      listeners.delete(setScope);
    };
  }, []);

  const setMemberScope = useCallback((profile: { readonly profileId: string; readonly pan?: string; readonly name?: string }) => {
    persistScopeToStorage({
      type: 'member',
      profileId: profile.profileId,
      ...(profile.pan ? { pan: profile.pan } : {}),
      ...(profile.name ? { name: profile.name } : {}),
    });
  }, []);

  // ...
}
```

### 2. Backend Purchasing Power Deflator SSoT (`backend-rs/crates/portfolio-api/src/routes/portfolio/mod.rs`)
In accordance with the Zero-Logic View Layer mandate, the client presentation layer must never compute financial formulas (such as compound inflation deflators $(1 + \text{CPI})^T$).

The backend calculation engine in `portfolio-core` computes the percentage drag rates, while `portfolio-api` computes the currency-conserving valuation figures directly in `get_portfolio_summary`:
```rust
// backend-rs/crates/portfolio-api/src/routes/portfolio/mod.rs
if let Some(ref mut d) = drags {
    let horizon_years = 3.0_f64;
    let cpi_f64 = cpi_rate.to_string().parse::<f64>().unwrap_or(0.06);
    let deflator = (1.0 + cpi_f64).powf(horizon_years);
    let post_tax_f64 = post_tax_total_value
        .to_string()
        .parse::<f64>()
        .unwrap_or(0.0);
    let total_f64 = total_current_value
        .to_string()
        .parse::<f64>()
        .unwrap_or(0.0);
    let pp_val = if deflator > 0.0 {
        post_tax_f64 / deflator
    } else {
        post_tax_f64
    };
    let pp_loss = (total_f64 - pp_val).max(0.0);
    d.post_tax_value = Some(post_tax_total_value);
    d.purchasing_power_value = Decimal::from_f64_retain((pp_val * 100.0).round() / 100.0);
    d.purchasing_power_loss = Decimal::from_f64_retain((pp_loss * 100.0).round() / 100.0);
}
```

---

## Why This Matters
1. **Zero Scope Incoherence Across Tabs**: When an investor switches from "All Accounts" to "Aarav Sharma" on the Overview screen, navigating to Holdings or Tax instantly renders Aarav's holdings and tax harvesting schedules without requiring re-selection or showing mismatched family data.
2. **Zero View Layer Business Logic**: View layer components strictly consume precomputed `purchasing_power_value` and `purchasing_power_loss` from `stats.dragDecomposition`. This maintains compliance with `scripts/check-view-layer-boundaries.py` and avoids subtle mathematical discrepancies between web and mobile implementations.
3. **Hardware Storage Resiliency**: Scope preferences survive cold app restarts via `expo-secure-store` while completely isolating asynchronous I/O from synchronous React rendering.

---

## When to Apply
- When coordinating global client-side filters (such as active account, member scope, or currency toggle) across decoupled Expo Router navigation tabs.
- When persisting filter state to mobile secure hardware storage without incurring flash-of-unhydrated-content (FOUC).
- When exposing statutory financial or inflation-adjusted projections in API payloads consumed across multi-platform presentation layers.

---

## Examples

### Cross-Tab React Native Verification
```tsx
// mobile/src/context/PortfolioScopeContext.test.tsx
it('synchronizes selected PAN scope across sibling tabs immediately', () => {
  render(() => (
    <View>
      <TabA />
      <TabB />
    </View>
  ));

  expect(screen.getByTestId('tab-a-scope').props['children']).toBe('consolidated');
  expect(screen.getByTestId('tab-b-scope').props['children']).toBe('consolidated');

  fireEvent.press(screen.getByTestId('select-pan-btn'));

  expect(screen.getByTestId('tab-a-scope').props['children']).toBe('member-1');
  expect(screen.getByTestId('tab-b-scope').props['children']).toBe('member-1');
  expect(screen.getByTestId('tab-b-consolidated').props['children']).toBe('false');
});
```

---

## Related
- [docs/solutions/developer-experience/cross-platform-presentation-architecture-and-display-ready-apis.md](file:///Users/shaleensharma/workplace/gemini_ws/portfolio-tracker/docs/solutions/developer-experience/cross-platform-presentation-architecture-and-display-ready-apis.md)
- [docs/solutions/mobile/offline-first-mobile-architecture-with-decoupled-valuation.md](file:///Users/shaleensharma/workplace/gemini_ws/portfolio-tracker/docs/solutions/mobile/offline-first-mobile-architecture-with-decoupled-valuation.md)
