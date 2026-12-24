#!/usr/bin/env bash
# ==============================================================================
# Formal Verification Runner (Lean 4 + Kani) for Portfolio Tracker
# ==============================================================================
# Modes:
#   all  - run generator/registry gates, Lean proofs, and Kani harnesses
#   lean - run generator/registry gates and Lean proofs
#   kani - run generator/registry gates and Kani bounded verification
# ==============================================================================

set -euo pipefail

MODE="${1:-all}"
if [ "$#" -gt 1 ]; then
  echo "Usage: $0 [all|lean|kani]" >&2
  exit 2
fi
case "${MODE}" in
  all|lean|kani) ;;
  *)
    echo "Usage: $0 [all|lean|kani]" >&2
    exit 2
    ;;
esac

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
export PATH="${HOME}/.elan/bin:${HOME}/.cargo/bin:${PATH}"
cd "${REPO_ROOT}"

if ! command -v python3 >/dev/null 2>&1; then
  echo "❌ ERROR: python3 not found in PATH" >&2
  exit 1
fi

echo "================================================================================"
echo "Starting Formal Verification (${MODE})"
echo "Working directory: $(pwd)"
echo "================================================================================"

echo ""
echo "▶ Generator Drift Check"
python3 scripts/formal/generate_formal_cases.py --check

echo ""
echo "▶ Generator Self-Test"
python3 scripts/formal/generate_formal_cases.py --self-test

echo ""
echo "▶ Refinement Vector Drift Check"
python3 scripts/formal/generate_refinement_vectors.py --check

echo ""
echo "▶ Scenario Registry Gate Self-Test"
python3 scripts/formal/check_formal_scenario_registry.py --self-test

echo ""
echo "▶ Scenario Registry Completeness Gate"
python3 scripts/formal/check_formal_scenario_registry.py

echo ""
echo "▶ Domain Logic Gate Build"
(cd backend-rs && cargo build -q -p formal-logic-gate)

echo ""
echo "▶ Domain Logic Gate Self-Test"
python3 scripts/formal/check_domain_logic_registry.py --self-test

echo ""
echo "▶ Domain Logic Registry Gate"
python3 scripts/formal/check_domain_logic_registry.py --check

echo ""
echo "▶ Doc-Count Drift Gate Self-Test"
python3 scripts/formal/check_doc_counts.py --self-test

echo ""
echo "▶ Doc-Count Drift Gate"
python3 scripts/formal/check_doc_counts.py --check

if [ "${MODE}" = "all" ] || [ "${MODE}" = "lean" ]; then
  echo ""
  echo "▶ Lean 4 Toolchain Check"
  if ! command -v lake >/dev/null 2>&1; then
    echo "❌ ERROR: lake not found in PATH (install Lean via 'bash backend-rs/scripts/setup-formal-tools.sh')" >&2
    exit 1
  fi
  if ! LAKE_VERSION="$(cd backend-rs/formal/lean && lake --version 2>&1)"; then
    echo "❌ ERROR: failed to resolve the pinned Lean toolchain (run 'bash backend-rs/scripts/setup-formal-tools.sh'): ${LAKE_VERSION}" >&2
    exit 1
  fi
  echo "  ${LAKE_VERSION}"
  if [[ "${LAKE_VERSION}" != *"4.37.1"* ]]; then
    echo "❌ ERROR: expected pinned Lean 4.37.1, got: ${LAKE_VERSION}" >&2
    exit 1
  fi

  echo ""
  echo "▶ Lean No-Shortcut Scan (sorry, admit, native_decide, custom axiom)"
  python3 - <<'PY'
from pathlib import Path
import re
import sys

root = Path("backend-rs/formal/lean")
forbidden = {
    "sorry": re.compile(r"\bsorry\b"),
    "admit": re.compile(r"\badmit\b"),
    "native_decide": re.compile(r"\bnative_decide\b"),
    "axiom": re.compile(r"\baxiom\b"),
}


def strip_comments_and_strings(text: str) -> str:
    """Blank out Lean comments and string literals while preserving line numbers."""
    out: list[str] = []
    i = 0
    n = len(text)
    depth = 0
    in_string = False
    while i < n:
        if depth:
            if text.startswith("/-", i):
                depth += 1
                out.append("  ")
                i += 2
            elif text.startswith("-/", i):
                depth -= 1
                out.append("  ")
                i += 2
            elif text[i] == "\n":
                out.append("\n")
                i += 1
            else:
                out.append(" ")
                i += 1
        elif in_string:
            if text[i] == "\\" and i + 1 < n:
                out.append("  ")
                i += 2
            elif text[i] == '"':
                in_string = False
                out.append(" ")
                i += 1
            elif text[i] == "\n":
                out.append("\n")
                i += 1
            else:
                out.append(" ")
                i += 1
        elif text.startswith("/-", i):
            depth = 1
            out.append("  ")
            i += 2
        elif text.startswith("--", i):
            end = text.find("\n", i)
            if end == -1:
                out.append(" " * (n - i))
                i = n
            else:
                out.append(" " * (end - i))
                i = end
        elif text[i] == '"':
            in_string = True
            out.append(" ")
            i += 1
        else:
            out.append(text[i])
            i += 1
    return "".join(out)


violations: list[str] = []
for path in sorted(root.rglob("*.lean")):
    if ".lake" in path.parts:
        continue
    stripped = strip_comments_and_strings(path.read_text(encoding="utf-8"))
    for token, pattern in forbidden.items():
        for match in pattern.finditer(stripped):
            line = stripped[: match.start()].count("\n") + 1
            violations.append(f"{path}:{line}: forbidden Lean token '{token}'")

if violations:
    for violation in violations:
        print(violation, file=sys.stderr)
    sys.exit(1)
print("Lean no-shortcut scan passed (0 forbidden tokens)")
PY

  echo ""
  echo "▶ Refinement Staleness Gate"
  TMP_RESULTS="$(mktemp)"
  (cd backend-rs && cargo test -p portfolio-exact --test refinement_runner -- --ignored --nocapture --test-threads=1) | grep -oE 'REFINE\|[a-z]+\.[0-9]{4}\|[-0-9,]+' | sort > "${TMP_RESULTS}"
  python3 scripts/formal/generate_refinement_lean.py --check --rust-results "${TMP_RESULTS}"
  rm -f "${TMP_RESULTS}"

  echo ""
  echo "▶ Lean 4 Build (--wfail) and Kernel Check (leanchecker)"
  (cd backend-rs/formal/lean && lake build --wfail && lake env leanchecker)
fi

if [ "${MODE}" = "all" ] || [ "${MODE}" = "kani" ]; then
  echo ""
  echo "▶ Kani 0.68.0 Toolchain Check"
  if ! command -v cargo >/dev/null 2>&1; then
    echo "❌ ERROR: cargo not found in PATH" >&2
    exit 1
  fi
  if ! command -v cargo-kani >/dev/null 2>&1 && ! command -v kani >/dev/null 2>&1; then
    echo "❌ ERROR: Kani not found in PATH (install via 'bash backend-rs/scripts/setup-formal-tools.sh')" >&2
    exit 1
  fi
  KANI_VERSION="$(cargo kani --version 2>&1 || true)"
  echo "  ${KANI_VERSION}"
  if [[ "${KANI_VERSION}" != *"0.68.0"* ]]; then
    echo "❌ ERROR: expected pinned Kani 0.68.0, got: ${KANI_VERSION}" >&2
    exit 1
  fi

  echo ""
  echo "▶ Kani Bounded Verification (portfolio-formal)"
  SECONDS=0
  (cd backend-rs && cargo kani --package portfolio-formal --output-format terse --jobs 2)
  KANI_ELAPSED="${SECONDS}"
  KANI_MAX_SECONDS="${KANI_MAX_SECONDS:-900}"
  echo "  Kani wall time: ${KANI_ELAPSED}s (budget ~360s, hard ceiling ${KANI_MAX_SECONDS}s)"
  if [ "${KANI_ELAPSED}" -gt "${KANI_MAX_SECONDS}" ]; then
    echo "❌ ERROR: Kani exceeded KANI_MAX_SECONDS (${KANI_ELAPSED}s > ${KANI_MAX_SECONDS}s)" >&2
    exit 1
  elif [ "${KANI_ELAPSED}" -gt 360 ]; then
    echo "⚠️  WARNING: Kani took longer than the 6-minute budget" >&2
  fi
fi

echo ""
echo "================================================================================"
echo "✅ Formal verification (${MODE}) passed successfully!"
echo "================================================================================"
