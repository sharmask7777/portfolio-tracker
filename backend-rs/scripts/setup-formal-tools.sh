#!/usr/bin/env bash
# ==============================================================================
# Formal Verification Tool Setup (Lean 4 + Kani)
# ==============================================================================
# Idempotently installs elan (if needed), triggers the pinned Lean toolchain,
# and installs Kani 0.68.0 if missing or at a different version.
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
export PATH="${HOME}/.elan/bin:${HOME}/.cargo/bin:${PATH}"

LEAN_VERSION="4.37.1"
KANI_VERSION="0.68.0"

if ! command -v cargo >/dev/null 2>&1; then
  echo "❌ ERROR: cargo not found in PATH; install Rust before setting up formal tools." >&2
  exit 1
fi

if ! command -v lake >/dev/null 2>&1; then
  if ! command -v curl >/dev/null 2>&1; then
    echo "❌ ERROR: curl is required to install elan." >&2
    exit 1
  fi
  echo "▶ Installing elan (Lean 4 toolchain manager)..."
  curl -sSfL https://elan.lean-lang.org/elan-init.sh | sh -s -- -y --default-toolchain none
  export PATH="${HOME}/.elan/bin:${PATH}"
fi

if ! command -v lake >/dev/null 2>&1; then
  echo "❌ ERROR: lake still not found after elan installation (expected ${HOME}/.elan/bin/lake)." >&2
  exit 1
fi

echo "▶ Resolving pinned Lean ${LEAN_VERSION} toolchain..."
if ! LAKE_VERSION="$(cd "${REPO_ROOT}/backend-rs/formal/lean" && lake --version 2>&1)"; then
  echo "❌ ERROR: failed to resolve Lean ${LEAN_VERSION} toolchain: ${LAKE_VERSION}" >&2
  exit 1
fi
echo "  ${LAKE_VERSION}"
if [[ "${LAKE_VERSION}" != *"${LEAN_VERSION}"* ]]; then
  echo "❌ ERROR: expected Lean ${LEAN_VERSION} from backend-rs/formal/lean/lean-toolchain, got: ${LAKE_VERSION}" >&2
  exit 1
fi

echo "▶ Checking Kani ${KANI_VERSION}..."
KANI_VERSION_OUTPUT="$(cargo kani --version 2>/dev/null || true)"
if [[ "${KANI_VERSION_OUTPUT}" != *"${KANI_VERSION}"* ]]; then
  echo "  Installing Kani ${KANI_VERSION}..."
  cargo install --locked kani-verifier --version "${KANI_VERSION}" --force
  cargo kani setup
  export PATH="${HOME}/.cargo/bin:${PATH}"
fi

LAKE_VERSION="$(cd "${REPO_ROOT}/backend-rs/formal/lean" && lake --version)"
KANI_VERSION_OUTPUT="$(cargo kani --version 2>/dev/null || true)"
if [[ "${KANI_VERSION_OUTPUT}" != *"${KANI_VERSION}"* ]]; then
  KANI_VERSION_OUTPUT="$(kani --version 2>/dev/null || true)"
fi
if [[ "${KANI_VERSION_OUTPUT}" != *"${KANI_VERSION}"* ]]; then
  echo "❌ ERROR: expected Kani ${KANI_VERSION}, got: ${KANI_VERSION_OUTPUT:-<not found>}" >&2
  exit 1
fi
echo ""
echo "Formal verification tools ready:"
echo "  Lean/Lake: ${LAKE_VERSION}"
echo "  Kani:      ${KANI_VERSION_OUTPUT}"
