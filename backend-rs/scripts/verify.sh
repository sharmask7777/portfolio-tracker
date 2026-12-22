#!/usr/bin/env bash
# ==============================================================================
# Unified Hermetic Verification Pipeline Script for Rust Backend
# ==============================================================================
# Enforces strict formatting, type checking, lints, rustdoc guardrails,
# workspace tests, dependency audit (cargo-deny), unused dependency checks,
# Lean 4 proofs and Kani bounded verification, parity validation, contract
# bindings, and privacy guardrails.
# ==============================================================================

set -euo pipefail

# Unset git hook env vars so git commands inside backend-rs resolve the worktree/repo root
unset GIT_DIR GIT_WORK_TREE

usage() {
  echo "Usage: $0 [--skip-formal]" >&2
}

SKIP_FORMAL="false"
if [ "$#" -gt 1 ]; then
  usage
  exit 2
fi
if [ "$#" -eq 1 ]; then
  case "$1" in
    --skip-formal)
      SKIP_FORMAL="true"
      ;;
    *)
      echo "Unknown argument: $1" >&2
      usage
      exit 2
      ;;
  esac
fi

# Ensure standard cargo, homebrew, and developer tools binary paths are included in PATH
if [ -d "/Library/Developer/CommandLineTools" ]; then
  export DEVELOPER_DIR="/Library/Developer/CommandLineTools"
  export SDKROOT="/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk"
fi
export PATH="/Library/Developer/CommandLineTools/usr/bin:/opt/homebrew/bin:${HOME}/.cargo/bin:${PATH}"

# Auto-cd to backend-rs root directory
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "${SCRIPT_DIR}/.."

echo "================================================================================"
echo "Starting Unified Rust Backend Verification Pipeline"
echo "Working directory: $(pwd)"
echo "================================================================================"

echo ""
echo "▶ [1/12] Formatting Check: cargo fmt --check"
cargo fmt --check

echo ""
echo "▶ [2/12] Type Checking: cargo check --workspace --all-targets"
cargo check --workspace --all-targets

echo ""
echo "▶ [3/12] Strict Clippy Lints: cargo clippy --workspace --all-targets -- -D warnings"
cargo clippy --workspace --all-targets -- -D warnings

echo ""
echo "▶ [4/12] Static Rustdoc Guardrails: RUSTDOCFLAGS=\"-D warnings\" cargo doc --workspace --no-deps"
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps

echo ""
echo "▶ [5/12] Workspace Tests: cargo test --workspace"
cargo test --workspace

echo ""
echo "▶ [6/12] Dependency Auditing: cargo deny check"
if command -v cargo-deny >/dev/null 2>&1 || command -v cargo-deny.exe >/dev/null 2>&1 || cargo deny --version >/dev/null 2>&1; then
    cargo deny check
else
    echo "❌ ERROR: cargo-deny not found in PATH (install via 'cargo install --locked cargo-deny' or 'brew install cargo-deny')"
    exit 1
fi

echo ""
echo "▶ [7/12] Unused Dependency Checking: cargo machete"
if command -v cargo-machete >/dev/null 2>&1 || cargo machete --version >/dev/null 2>&1; then
    cargo machete
else
    if [ "${CI:-false}" = "true" ]; then
        echo "❌ ERROR: cargo-machete is required in CI (install via 'cargo install cargo-machete')"
        exit 1
    else
        echo "ℹ️  cargo-machete is optional locally and not installed; skipping unused dependency check"
    fi
fi

if [ "${SKIP_FORMAL}" = "true" ]; then
    echo ""
    echo "▶ [8/12] Lean Formal Verification & Scenario Registry (skipped via --skip-formal)"
    echo "▶ [9/12] Kani Bounded Verification (skipped via --skip-formal)"
    echo "ℹ️  --skip-formal: CI's dedicated formal-verification job covers stages 8-9."
else
    echo ""
    echo "▶ [8/12] Lean Formal Verification & Scenario Registry"
    ./scripts/verify-formal.sh lean

    echo ""
    echo "▶ [9/12] Kani Bounded Verification"
    ./scripts/verify-formal.sh kani
fi

echo ""
echo "▶ [10/12] Parity Validation Harness: cargo run --package portfolio-parity"
cargo run --package portfolio-parity

echo ""
echo "▶ [11/12] TypeScript Contract Parity Export & Drift Gate"
cargo test --package portfolio-api --test export_bindings
git diff --exit-code "${SCRIPT_DIR}/../../frontend/src/types/generated" "${SCRIPT_DIR}/../../mobile/src/types/generated"
if [ -n "$(git status --porcelain "${SCRIPT_DIR}/../../frontend/src/types/generated" "${SCRIPT_DIR}/../../mobile/src/types/generated")" ]; then
    echo "❌ ERROR: Untracked or modified files detected in generated types!"
    git status --porcelain "${SCRIPT_DIR}/../../frontend/src/types/generated" "${SCRIPT_DIR}/../../mobile/src/types/generated"
    exit 1
fi

echo ""
echo "▶ [12/12] Static Privacy & Anti-PII Guardrail: scripts/check-privacy-and-pii.py"
python3 "${SCRIPT_DIR}/../../scripts/check-privacy-and-pii.py"

echo ""
echo "================================================================================"
echo "✅ All verification pipeline stages passed successfully!"
echo "================================================================================"
