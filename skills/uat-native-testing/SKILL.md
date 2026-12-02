---
name: uat-native-testing
description: Use when writing, debugging, or running Maestro native mobile flows, Playwright Web UAT specs, or scripts/run-uat-suite.sh in Portfolio Tracker.
---

# UAT Native & Web Testing

## Overview

Practical guide for authoring reliable Maestro native E2E flows (`mobile/e2e/flows/`), Playwright Web UAT specs (`frontend/tests/`), and running the full UAT certification suites without stale-cache or simulator hangs.

## When to Use

- Adding or updating a Maestro flow under `mobile/e2e/flows/`
- Registering flows in `mobile/scripts/run-native-e2e.sh`
- Running `scripts/run-uat-suite.sh` (`pnpm run test:uat`) or debugging flaky emulator runs

## Maestro Authoring Rules

1. **Handle Both Biometric Lock & Fresh Login:**
   iOS Keychain and Android upgrades can retain credentials across runs. Keep `clearState: true` in `01-credential-login.yaml`, and start feature flows (`02+`) with `clearState: false` plus conditional unlock and login blocks:
   ```yaml
   - launchApp:
       clearState: false
   - runFlow:
       when:
         visible: "Unlock Portfolio"
       commands:
         - tapOn: "Unlock Portfolio"
   - runFlow:
       when:
         visible: "Pair with Server"
       commands:
         - tapOn:
             id: "tab-credentials"
         - tapOn:
             id: "login-submit-button"
   ```
2. **Match Sibling `<Text>` Elements Separately:**
   React Native rows like `WaterfallRow` render `{item.step}.` and `{item.label}` in sibling `<Text>` nodes. Assert `"1."` and `"Nominal Gross XIRR"` separately rather than `"1. Nominal Gross XIRR"`.
3. **Prevent Stale SQLite Cache (`₹0` / Old Metrics):**
   `adb install -r` preserves `expo-sqlite` (`portfolio.db`) and `expo-secure-store`. Always run `01-credential-login.yaml` (`clearState: true`)—or `adb shell pm clear com.portfolio.mobile`—after rebuilding the APK or changing backend DTOs.
4. **Avoid iOS XCTest `scrollUntilVisible` Hangs:**
   Verify both Android (`Medium_Phone_API_37.0`) and iOS (`iPhone 17 Pro`) native binaries per `AGENTS.md` §4. On iOS 26.5 Simulator, deep `scrollUntilVisible` loops can stall `XCTestDriverClient.viewHierarchy`; run `scrollUntilVisible` flows on `Medium_Phone_API_37.0` (`maestro --device emulator-5554 test ...`), and use tap/assert Maestro flows + `xcrun simctl io booted screenshot` on iOS.
5. **Register Every New Flow:**
   Add new flows to `mobile/scripts/run-native-e2e.sh` with a corresponding `adb exec-out screencap -p` artifact under `${SCREENSHOTS_DIR}/`.

## Web & Full UAT Commands

| Suite | Command | Scope |
|-------|---------|-------|
| **Full UAT Certification** | `pnpm run test:uat` (`scripts/run-uat-suite.sh`) | Privacy/view guardrails, Web Playwright UAT, Mobile E2E simulation, Rust `portfolio-parity` |
| **Web Reality Check E2E** | `pnpm --filter frontend exec playwright test tests/reality-check.spec.ts` | Drag waterfall, harvesting ticket, assumptions |
| **Native Android Maestro** | `bash mobile/scripts/run-native-e2e.sh` | Full native APK flows on `Medium_Phone_API_37.0` |
| **Mobile Simulation E2E** | `pnpm --filter mobile test:e2e` | Hermetic Vitest E2E runner (`mobile/src/e2e/`) |

## Troubleshooting

- **Docker container name conflict on pre-push:** Stop containers from any other checkout (`docker compose down`) before `git push` runs `.husky/pre-push`.
- **Missing `.env` in worktree:** Copy `.env` from the primary repo root so `VOLUME_PREFIX_GLOBAL` resolves in `docker-compose.yml`.
- **Android backend URL:** Android Emulator reaches host `:8080`/`:8082` via `10.0.2.2`; iOS Simulator uses `localhost`.
