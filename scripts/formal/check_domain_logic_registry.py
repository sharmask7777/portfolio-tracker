#!/usr/bin/env python3
"""Static domain-logic registry and formal-evidence gate."""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from check_formal_scenario_registry import (
    EVIDENCE_STRENGTHS,
    LEAN_BINDER_RE,
    theorem_statement,
)

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_REGISTRY = REPO_ROOT / "backend-rs" / "formal" / "domain_logic_registry.json"
LEAN_REL_DIR = Path("backend-rs/formal/lean")
KANI_REL_DIR = Path("backend-rs/crates/portfolio-formal/src")
VECTORS_REL_PATH = Path("backend-rs/formal/refinement/vectors.json")
REFINEMENT_RESULTS_REL = "backend-rs/formal/refinement/rust_results.txt"

ALLOWED_EXCLUDED_GENERATED = {
    "backend-rs/crates/portfolio-exact/src/statutory_generated.rs",
    "backend-rs/crates/portfolio-core/src/xray/generated_catalog.rs",
}
VALID_CLASSES = {"verified", "adapter_delegates_to_exact", "non_math"}
NON_MATH_REASONS = {
    "builder",
    "getter_accessor",
    "display_format",
    "serde_conversion",
    "type_wrapper",
    "error_mapping",
    "logging_telemetry",
}


@dataclass
class ValidationContext:
    """Cached Lean, Kani, and refinement-vector sources for one root tree."""

    lean_sources: list[tuple[str, str]]
    kani_sources: list[tuple[str, str]]
    refinement_kernels: set[str] | None
    lean_cache: dict[str, list[tuple[str, str]]] = field(default_factory=dict)
    kani_cache: dict[str, list[tuple[str, str]]] = field(default_factory=dict)


def resolve_gate_command() -> list[str]:
    """Return the fastest command to invoke the `formal-logic-gate` binary."""
    env_target = os.environ.get("CARGO_TARGET_DIR")
    target_dir = Path(env_target) if env_target else REPO_ROOT / "backend-rs" / "target"
    for profile in ("debug", "release"):
        candidate = target_dir / profile / "formal-logic-gate"
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return [str(candidate)]
    manifest = REPO_ROOT / "backend-rs" / "Cargo.toml"
    return ["cargo", "run", "-q", "-p", "formal-logic-gate", "--manifest-path", str(manifest), "--"]


def run_scanner(
    root: Path,
    excluded: list[str] | None,
) -> tuple[dict[str, dict[str, Any]], str | None]:
    """Run `formal-logic-gate` on `root` and return parsed `items`."""
    cmd = [*resolve_gate_command(), "--root", str(root)]
    # Passing `--exclude` replaces built-in defaults in formal-logic-gate.
    if excluded:
        for path_text in excluded:
            cmd.extend(["--exclude", path_text])
    result = subprocess.run(cmd, text=True, capture_output=True, check=False)
    if result.returncode != 0:
        detail = (result.stderr or result.stdout).strip()
        return {}, f"formal-logic-gate failed ({result.returncode}): {detail}"
    try:
        payload = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        return {}, f"formal-logic-gate emitted invalid JSON: {error}"
    items = payload.get("items") if isinstance(payload, dict) else None
    if not isinstance(items, dict):
        return {}, "formal-logic-gate JSON missing object field 'items'"
    return items, None


def collect_sources(root: Path, rel_dir: Path, suffix: str) -> list[tuple[str, str]]:
    """Read matching source files under `root / rel_dir`, skipping `.lake`."""
    base_dir = root / rel_dir
    if not base_dir.is_dir():
        return []
    sources: list[tuple[str, str]] = []
    for path in sorted(base_dir.rglob(f"*{suffix}")):
        if ".lake" in path.parts:
            continue
        rel = path.relative_to(root).as_posix()
        sources.append((rel, path.read_text(encoding="utf-8")))
    return sources


def load_refinement_kernels(root: Path) -> set[str] | None:
    """Load array-valued kernel names from `vectors.json`, or `None` if absent."""
    vectors_path = root / VECTORS_REL_PATH
    if not vectors_path.is_file():
        return None
    try:
        data = json.loads(vectors_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return None
    if not isinstance(data, dict):
        return None
    return {key for key, value in data.items() if isinstance(value, list)}


def build_context(root: Path) -> ValidationContext:
    """Build a reusable source-lookup context rooted at `root`."""
    return ValidationContext(
        lean_sources=collect_sources(root, LEAN_REL_DIR, ".lean"),
        kani_sources=collect_sources(root, KANI_REL_DIR, ".rs"),
        refinement_kernels=load_refinement_kernels(root),
    )


def find_lean_theorems(ctx: ValidationContext, name: str) -> list[tuple[str, str]]:
    """Find `(repo_rel_path, statement)` pairs for Lean theorem `name`."""
    if name in ctx.lean_cache:
        return ctx.lean_cache[name]
    matches: list[tuple[str, str]] = []
    for rel_path, source in ctx.lean_sources:
        if name not in source:
            continue
        statement = theorem_statement(source, name)
        if statement is not None:
            matches.append((rel_path, statement))
    ctx.lean_cache[name] = matches
    return matches


def _skip_string_or_char(source: str, idx: int) -> int | None:
    """If a string or char literal starts at `idx`, return the index after it."""
    ch = source[idx]
    if ch == '"':
        pos = idx + 1
        while pos < len(source):
            if source[pos] == "\\":
                pos += 2
                continue
            if source[pos] == '"':
                return pos + 1
            pos += 1
        return len(source)
    if ch == "'" and idx + 2 < len(source):
        if source[idx + 1] == "\\" and idx + 3 < len(source) and source[idx + 3] == "'":
            return idx + 4
        if source[idx + 2] == "'":
            return idx + 3
    return None


def _skip_rust_literal_or_comment(source: str, idx: int) -> int | None:
    """If a comment or string/char literal starts at `idx`, return the index after it."""
    if source.startswith("//", idx):
        newline = source.find("\n", idx + 2)
        return len(source) if newline == -1 else newline + 1
    if source.startswith("/*", idx):
        end = source.find("*/", idx + 2)
        return len(source) if end == -1 else end + 2
    return _skip_string_or_char(source, idx)


def _extract_brace_body(source: str, open_brace: int) -> int | None:
    """Return index of the matching `}` for `open_brace`, or `None` if unbalanced."""
    depth = 0
    idx = open_brace
    while idx < len(source):
        skipped = _skip_rust_literal_or_comment(source, idx)
        if skipped is not None:
            idx = skipped
            continue
        ch = source[idx]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return idx
        idx += 1
    return None


def strict_kani_harness_body(kani_source: str, name: str) -> str | None:
    """Match a `#[kani::proof]` harness by adjacent attribute and brace-balanced body."""
    pattern = re.compile(
        rf"^[ \t]*#\[kani::proof\]\s*(?:#\[[^\]]*\]\s*)*fn\s+{re.escape(name)}\s*\(",
        re.MULTILINE,
    )
    match = pattern.search(kani_source)
    if match is None:
        return None
    open_brace = kani_source.find("{", match.end())
    if open_brace == -1:
        return None
    close_brace = _extract_brace_body(kani_source, open_brace)
    if close_brace is None:
        return None
    return kani_source[match.start() : close_brace + 1]


def find_kani_harnesses(ctx: ValidationContext, name: str) -> list[tuple[str, str]]:
    """Find `(repo_rel_path, body)` pairs for Kani proof harness `name`."""
    if name in ctx.kani_cache:
        return ctx.kani_cache[name]
    matches: list[tuple[str, str]] = []
    for rel_path, source in ctx.kani_sources:
        if name not in source:
            continue
        body = strict_kani_harness_body(source, name)
        if body is not None:
            matches.append((rel_path, body))
    ctx.kani_cache[name] = matches
    return matches


def load_registry(path: Path) -> tuple[dict[str, Any] | None, list[str]]:
    """Parse and validate top-level registry structure."""
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        return None, [f"Cannot read registry {path}: {error}"]
    if not isinstance(data, dict):
        return None, [f"Registry root must be a JSON object: {path}"]
    errors: list[str] = []
    if data.get("version") != 1:
        errors.append(f"Unsupported registry version: {data.get('version')!r}")
    if not isinstance(data.get("functions"), dict):
        errors.append("Registry field 'functions' must be a JSON object")
    return data, errors


def extract_excluded(registry: dict[str, Any]) -> tuple[list[str] | None, list[str]]:
    """Return allowlisted `excluded_generated` paths, or `None` when omitted."""
    if "excluded_generated" not in registry:
        return None, []
    raw = registry["excluded_generated"]
    if (
        not isinstance(raw, list)
        or not raw
        or not all(isinstance(item, str) and item for item in raw)
    ):
        return None, [
            "Registry field 'excluded_generated' must be a non-empty list of non-empty strings"
        ]
    disallowed = sorted({item for item in raw if item not in ALLOWED_EXCLUDED_GENERATED})
    if disallowed:
        joined = ", ".join(disallowed)
        return None, [f"Disallowed excluded_generated path(s): {joined}"]
    return raw, []


def format_hash_mismatch(key: str, entry: dict[str, Any], item: dict[str, Any]) -> str:
    """Describe a SHA-256 mismatch including `branch_count` delta when available."""
    actual_branches = item.get("branch_count")
    prior_branches = entry.get("branch_count")
    if isinstance(prior_branches, int) and not isinstance(prior_branches, bool):
        delta = actual_branches - prior_branches
        branch_info = f"branch_count={actual_branches} (delta {delta:+d} from {prior_branches})"
    else:
        branch_info = f"branch_count={actual_branches}"
    return (
        f"SHA-256 mismatch for {key}: expected {entry.get('sha256')!r}, "
        f"got {item.get('sha256')!r} ({branch_info})"
    )


def is_parameterized_statement(statement: str) -> bool:
    """Return True if a Lean theorem declares a binder before its top-level `:`."""
    depth = 0
    header = statement
    for index, ch in enumerate(statement):
        if ch in "({[":
            depth += 1
        elif ch in ")}]":
            depth = max(0, depth - 1)
        elif ch == ":" and depth == 0:
            header = statement[:index]
            break
    return bool(LEAN_BINDER_RE.search(header))


def validate_lean_citations(
    key: str,
    strength: str,
    lean_names: Any,
    ctx: ValidationContext,
) -> list[str]:
    """Validate Lean theorem existence and parameterization for `universal` strength."""
    if not isinstance(lean_names, list) or not lean_names:
        return [f"Evidence for {key} must cite a non-empty 'lean' list"]
    errors: list[str] = []
    has_parameterized = False
    for name in lean_names:
        if not isinstance(name, str) or not name:
            errors.append(f"Invalid Lean theorem name {name!r} cited by {key}")
            continue
        matches = find_lean_theorems(ctx, name)
        if not matches:
            errors.append(f"Unknown Lean theorem {name} cited by {key}")
            continue
        if any(is_parameterized_statement(statement) for _, statement in matches):
            has_parameterized = True
    if strength == "universal" and not has_parameterized:
        errors.append(f"Universal evidence for {key} cites no parameterized Lean theorem")
    return errors


def validate_kani_citations(
    key: str,
    strength: str,
    kani_names: Any,
    ctx: ValidationContext,
) -> list[str]:
    """Validate Kani harness existence and symbolic `kani::any()` usage."""
    if not isinstance(kani_names, list) or not kani_names:
        return [f"Evidence for {key} must cite a non-empty 'kani' list"]
    errors: list[str] = []
    has_symbolic = False
    for name in kani_names:
        if not isinstance(name, str) or not name:
            errors.append(f"Invalid Kani harness name {name!r} cited by {key}")
            continue
        matches = find_kani_harnesses(ctx, name)
        if not matches:
            errors.append(f"Unknown Kani harness {name} cited by {key}")
            continue
        if any("kani::any()" in body for _, body in matches):
            has_symbolic = True
    if strength == "universal" and not has_symbolic:
        errors.append(f"Universal evidence for {key} cites no symbolic Kani harness (kani::any())")
    return errors


def validate_verified_evidence(
    key: str,
    entry: dict[str, Any],
    ctx: ValidationContext,
) -> list[str]:
    """Validate the `evidence` block of a `verified` registry entry."""
    evidence = entry.get("evidence")
    if not isinstance(evidence, dict):
        return [f"Verified entry {key} missing object field 'evidence'"]
    strength = evidence.get("strength")
    if not isinstance(strength, str) or strength not in EVIDENCE_STRENGTHS:
        return [f"Invalid evidence strength for {key}: {strength!r}"]
    errors: list[str] = []
    errors.extend(validate_lean_citations(key, strength, evidence.get("lean"), ctx))
    errors.extend(validate_kani_citations(key, strength, evidence.get("kani"), ctx))
    kernel = evidence.get("refinement_kernel")
    if kernel is not None:
        if not isinstance(kernel, str) or not kernel:
            errors.append(f"Invalid refinement_kernel {kernel!r} cited by {key}")
        elif ctx.refinement_kernels is None:
            errors.append(
                f"Cannot verify refinement_kernel {kernel!r} for {key}: "
                f"missing or invalid {VECTORS_REL_PATH}"
            )
        elif kernel not in ctx.refinement_kernels:
            errors.append(f"Unknown refinement_kernel {kernel!r} cited by {key}")
    return errors


def validate_adapter_entry(key: str, entry: dict[str, Any], functions: dict[str, Any]) -> list[str]:
    """Validate that an adapter entry delegates to an existing `verified` key."""
    target = entry.get("delegates_to")
    if not isinstance(target, str) or not target:
        return [f"Adapter entry {key} missing string field 'delegates_to'"]
    target_entry = functions.get(target)
    if not isinstance(target_entry, dict) or target_entry.get("class") != "verified":
        return [f"Adapter entry {key} delegates_to non-verified or missing key {target!r}"]
    return []


def validate_entry(
    key: str,
    entry: Any,
    functions: dict[str, Any],
    ctx: ValidationContext,
) -> list[str]:
    """Validate classification and class-specific obligations for one entry."""
    if not isinstance(entry, dict):
        return [f"Registry entry for {key} must be a JSON object"]
    entry_class = entry.get("class")
    if not isinstance(entry_class, str) or entry_class not in VALID_CLASSES:
        return [f"Invalid class for {key}: {entry_class!r}"]
    if entry_class == "verified":
        return validate_verified_evidence(key, entry, ctx)
    if entry_class == "adapter_delegates_to_exact":
        return validate_adapter_entry(key, entry, functions)
    reason = entry.get("reason")
    if not isinstance(reason, str) or reason not in NON_MATH_REASONS:
        return [f"Invalid non_math reason for {key}: {reason!r}"]
    return []


def validate_registry(
    registry_path: Path,
    root: Path,
) -> tuple[list[str], dict[str, Any], dict[str, dict[str, Any]], ValidationContext]:
    """Run all registry completeness, hash, and evidence checks against `root`."""
    ctx = build_context(root)
    registry, errors = load_registry(registry_path)
    if registry is None:
        return errors, {}, {}, ctx
    excluded, excl_errors = extract_excluded(registry)
    errors.extend(excl_errors)
    discovered, scan_error = run_scanner(root, excluded)
    if scan_error is not None:
        errors.append(scan_error)
        return errors, registry, {}, ctx
    functions = registry.get("functions")
    if not isinstance(functions, dict):
        return errors, registry, discovered, ctx

    registered_keys = set(functions)
    discovered_keys = set(discovered)
    for key in sorted(discovered_keys - registered_keys):
        item = discovered[key]
        errors.append(
            f"Unregistered domain logic item: {key} "
            f"(sha256={item['sha256']}, kind={item['kind']}, branch_count={item['branch_count']})"
        )
    for key in sorted(registered_keys - discovered_keys):
        errors.append(f"Stale registry entry (item no longer exists): {key}")
    for key in sorted(registered_keys & discovered_keys):
        entry = functions[key]
        if isinstance(entry, dict) and entry.get("sha256") != discovered[key].get("sha256"):
            errors.append(format_hash_mismatch(key, entry, discovered[key]))
    for key in sorted(registered_keys):
        errors.extend(validate_entry(key, functions[key], functions, ctx))
    return errors, registry, discovered, ctx


def _refresh_entry_metadata(entry: dict[str, Any], item: dict[str, Any]) -> bool:
    """Update `sha256` (and existing `branch_count`) in place; return True if changed."""
    changed = False
    new_hash = item["sha256"]
    if entry.get("sha256") != new_hash:
        entry["sha256"] = new_hash
        changed = True
    if "branch_count" in entry and entry.get("branch_count") != item["branch_count"]:
        entry["branch_count"] = item["branch_count"]
        changed = True
    return changed


def update_hashes(registry_path: Path, root: Path) -> int:
    """Refresh `sha256` ONLY on existing classified entries; refuse new items."""
    registry, errors = load_registry(registry_path)
    if registry is None or errors:
        for error in errors:
            print(error, file=sys.stderr)
        return 1
    excluded, excl_errors = extract_excluded(registry)
    if excl_errors:
        for error in excl_errors:
            print(error, file=sys.stderr)
        return 1
    discovered, scan_error = run_scanner(root, excluded)
    if scan_error is not None:
        print(scan_error, file=sys.stderr)
        return 1

    functions: dict[str, Any] = registry["functions"]
    updated = 0
    refused = 0
    for key in sorted(set(discovered) - set(functions)):
        print(f"Refusing to auto-classify unregistered item: {key}", file=sys.stderr)
        refused += 1
    for key in sorted(set(functions) - set(discovered)):
        print(f"Stale registry entry (not modified): {key}", file=sys.stderr)
        refused += 1
    for key in sorted(set(functions) & set(discovered)):
        entry = functions[key]
        entry_class = entry.get("class") if isinstance(entry, dict) else None
        if not isinstance(entry_class, str) or entry_class not in VALID_CLASSES:
            print(f"Refusing to update unclassified entry: {key}", file=sys.stderr)
            refused += 1
            continue
        if _refresh_entry_metadata(entry, discovered[key]):
            updated += 1

    if updated:
        registry_path.write_text(json.dumps(registry, indent=2) + "\n", encoding="utf-8")
    print(f"Updated {updated} hash(es) in {registry_path}")
    return 1 if refused else 0


def cited_proof_files(entry: dict[str, Any], ctx: ValidationContext) -> set[str]:
    """Return repo-relative Lean, Kani, and refinement files cited by `entry`."""
    evidence = entry.get("evidence")
    if not isinstance(evidence, dict):
        return set()
    files: set[str] = set()
    for name in evidence.get("lean") or []:
        if isinstance(name, str) and name:
            files.update(rel for rel, _ in find_lean_theorems(ctx, name))
    for name in evidence.get("kani") or []:
        if isinstance(name, str) and name:
            files.update(rel for rel, _ in find_kani_harnesses(ctx, name))
    if evidence.get("refinement_kernel"):
        files.add(VECTORS_REL_PATH.as_posix())
        files.add(REFINEMENT_RESULTS_REL)
    return files


def emit_advisory_diff(
    registry_path: Path,
    root: Path,
    git_ref: str,
    registry: dict[str, Any],
    ctx: ValidationContext,
) -> None:
    """Warn (non-blocking) when verified hashes change without proof-file diffs."""
    try:
        rel_registry = registry_path.resolve().relative_to(root.resolve()).as_posix()
    except ValueError:
        print(f"Advisory diff skipped: registry {registry_path} is outside {root}", file=sys.stderr)
        return
    base_cmd = subprocess.run(
        ["git", "-C", str(root), "show", f"{git_ref}:{rel_registry}"],
        text=True,
        capture_output=True,
        check=False,
    )
    if base_cmd.returncode != 0:
        print(
            f"Advisory diff skipped: {rel_registry} not readable at {git_ref}",
            file=sys.stderr,
        )
        return
    try:
        base_data = json.loads(base_cmd.stdout)
    except json.JSONDecodeError:
        print(f"Advisory diff skipped: invalid registry JSON at {git_ref}", file=sys.stderr)
        return
    base_functions = base_data.get("functions") if isinstance(base_data, dict) else None
    if not isinstance(base_functions, dict):
        print(f"Advisory diff skipped: invalid registry JSON at {git_ref}", file=sys.stderr)
        return
    diff_cmd = subprocess.run(
        ["git", "-C", str(root), "diff", "--name-only", git_ref],
        text=True,
        capture_output=True,
        check=False,
    )
    if diff_cmd.returncode != 0:
        print(f"Advisory diff skipped: git diff against {git_ref} failed", file=sys.stderr)
        return
    changed_files = {line.strip() for line in diff_cmd.stdout.splitlines() if line.strip()}
    for key, entry in sorted(registry.get("functions", {}).items()):
        if not isinstance(entry, dict) or entry.get("class") != "verified":
            continue
        base_entry = base_functions.get(key)
        if not isinstance(base_entry, dict) or base_entry.get("sha256") == entry.get("sha256"):
            continue
        proof_files = cited_proof_files(entry, ctx)
        if proof_files and proof_files.isdisjoint(changed_files):
            joined = ", ".join(sorted(proof_files))
            print(
                f"WARNING: verified function {key} changed sha256 vs {git_ref} "
                f"without diff in cited Lean/Kani/refinement files ({joined}). "
                "Double-check proof coverage.",
                file=sys.stderr,
            )


def _write_fixture_tree(root: Path) -> tuple[Path, Path, str]:
    """Create a synthetic self-test workspace and return `(rs_path, registry_path, key)`."""
    rs_path = root / "backend-rs" / "crates" / "portfolio-exact" / "src" / "tax" / "sample.rs"
    rs_path.parent.mkdir(parents=True, exist_ok=True)
    rs_path.write_text(
        "pub fn add_amount(a: i64, b: i64) -> i64 {\n"
        "    a + b\n"
        "}\n\n"
        "pub fn zero_helper() -> i64 {\n"
        "    0\n"
        "}\n",
        encoding="utf-8",
    )
    lean_path = root / "backend-rs" / "formal" / "lean" / "Sample.lean"
    lean_path.parent.mkdir(parents=True, exist_ok=True)
    lean_path.write_text(
        "theorem addAmount_comm (a b : Int) : a + b = b + a := by omega\n"
        "theorem concrete_only : (1 : Int) + 1 = 2 := by omega\n",
        encoding="utf-8",
    )
    kani_path = root / "backend-rs" / "crates" / "portfolio-formal" / "src" / "sample.rs"
    kani_path.parent.mkdir(parents=True, exist_ok=True)
    kani_path.write_text(
        "#[kani::proof]\n"
        "fn property_add_amount() {\n"
        "    let a: i8 = kani::any();\n"
        "    let b: i8 = kani::any();\n"
        "    let _ = a.wrapping_add(b);\n"
        "}\n\n"
        "#[kani::proof]\n"
        "#[kani::unwind(4)]\n"
        "fn concrete_after_symbolic() {\n"
        "    let _ = 1i8 + 1i8;\n"
        "}\n\n"
        "fn non_proof_helper() {\n"
        "    let _ = 2i8 + 2i8;\n"
        "}\n",
        encoding="utf-8",
    )
    vectors_path = root / VECTORS_REL_PATH
    vectors_path.parent.mkdir(parents=True, exist_ok=True)
    vectors_path.write_text(json.dumps({"version": 1, "arithmetic": []}), encoding="utf-8")

    items, err = run_scanner(root, [])
    if err is not None:
        raise RuntimeError(err)
    add_key = "backend-rs/crates/portfolio-exact/src/tax/sample.rs::add_amount"
    zero_key = "backend-rs/crates/portfolio-exact/src/tax/sample.rs::zero_helper"
    registry = {
        "version": 1,
        "excluded_generated": [
            "backend-rs/crates/portfolio-exact/src/statutory_generated.rs",
            "backend-rs/crates/portfolio-core/src/xray/generated_catalog.rs",
        ],
        "functions": {
            add_key: {
                "sha256": items[add_key]["sha256"],
                "branch_count": items[add_key]["branch_count"],
                "class": "verified",
                "evidence": {
                    "strength": "universal",
                    "lean": ["addAmount_comm"],
                    "kani": ["property_add_amount"],
                    "refinement_kernel": "arithmetic",
                },
            },
            zero_key: {
                "sha256": items[zero_key]["sha256"],
                "class": "non_math",
                "reason": "getter_accessor",
            },
        },
    }
    registry_path = root / "backend-rs" / "formal" / "domain_logic_registry.json"
    registry_path.parent.mkdir(parents=True, exist_ok=True)
    registry_path.write_text(json.dumps(registry, indent=2) + "\n", encoding="utf-8")
    return rs_path, registry_path, add_key


def _invoke_cli(root: Path, registry_path: Path, *extra: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [
            sys.executable,
            __file__,
            "--root",
            str(root),
            "--registry",
            str(registry_path),
            *extra,
        ],
        text=True,
        capture_output=True,
        check=False,
    )


def _check_mutation(
    base: Path,
    label: str,
    mutate: Any,
    expect_ok: bool,
    expected_substrings: tuple[str, ...],
) -> str | None:
    """Clone `base`, apply `mutate`, run `--check`, and return failure detail if wrong."""
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp) / "repo"
        shutil.copytree(base, tree)
        rs_path = tree / "backend-rs/crates/portfolio-exact/src/tax/sample.rs"
        reg_path = tree / "backend-rs/formal/domain_logic_registry.json"
        mutate(rs_path, reg_path)
        result = _invoke_cli(tree, reg_path, "--check")
        ok = result.returncode == 0
        if ok != expect_ok:
            expected_rc = "== 0" if expect_ok else "!= 0"
            return f"{label}: expected rc {expected_rc}, got {result.returncode}"
        output = result.stderr + result.stdout
        for needle in expected_substrings:
            if needle not in output:
                return f"{label}: expected {needle!r} in output, got: {output!r}"
    return None


def _check_update_refusal(base: Path) -> str | None:
    """Assert `--update-hashes` refuses to auto-classify a new unregistered function."""
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp) / "repo"
        shutil.copytree(base, tree)
        rs_path = tree / "backend-rs/crates/portfolio-exact/src/tax/sample.rs"
        reg_path = tree / "backend-rs/formal/domain_logic_registry.json"
        add_key = "backend-rs/crates/portfolio-exact/src/tax/sample.rs::add_amount"
        rogue_key = "backend-rs/crates/portfolio-exact/src/tax/sample.rs::rogue_fn"
        rs_path.write_text(
            "pub fn add_amount(a: i64, b: i64) -> i64 {\n"
            "    a.wrapping_add(b)\n"
            "}\n\n"
            "pub fn zero_helper() -> i64 {\n"
            "    0\n"
            "}\n\n"
            "pub fn rogue_fn(x: i64) -> i64 {\n"
            "    x * 2\n"
            "}\n",
            encoding="utf-8",
        )
        old_data = json.loads(reg_path.read_text(encoding="utf-8"))
        old_hash = old_data["functions"][add_key]["sha256"]

        upd = _invoke_cli(tree, reg_path, "--update-hashes")
        new_data = json.loads(reg_path.read_text(encoding="utf-8"))
        if rogue_key in new_data["functions"]:
            return "update-hashes: auto-classified unregistered rogue_fn"
        if new_data["functions"][add_key]["sha256"] == old_hash:
            return "update-hashes: did not refresh sha256 for existing add_amount"
        if upd.returncode == 0 or "Refusing to auto-classify" not in upd.stderr:
            return f"update-hashes: expected non-zero refusal, got rc={upd.returncode}"

        chk = _invoke_cli(tree, reg_path, "--check")
        if chk.returncode == 0 or "rogue_fn" not in chk.stderr:
            return f"update-hashes: follow-up --check did not fail on rogue_fn: {chk.stderr!r}"
    return None


def _mutate_evidence(reg_path: Path, lean_name: str) -> None:
    data = json.loads(reg_path.read_text(encoding="utf-8"))
    add_key = "backend-rs/crates/portfolio-exact/src/tax/sample.rs::add_amount"
    data["functions"][add_key]["evidence"]["lean"] = [lean_name]
    reg_path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")


def _mutate_kani_evidence(reg_path: Path, kani_name: str) -> None:
    data = json.loads(reg_path.read_text(encoding="utf-8"))
    add_key = "backend-rs/crates/portfolio-exact/src/tax/sample.rs::add_amount"
    data["functions"][add_key]["evidence"]["kani"] = [kani_name]
    reg_path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")


def _mutate_excluded(reg_path: Path, paths: list[str]) -> None:
    data = json.loads(reg_path.read_text(encoding="utf-8"))
    data["excluded_generated"] = paths
    reg_path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")


def run_self_test() -> int:
    """Execute isolated mutation checks proving every gate failure mode."""
    failures: list[str] = []
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp) / "base"
        _write_fixture_tree(base)
        cases = [
            ("baseline", lambda _r, _g: None, True, ()),
            (
                "comment-and-whitespace",
                lambda r, _g: r.write_text(
                    "/// Doc comment explaining addition.\n"
                    "pub fn add_amount(\n"
                    "    a: i64,\n"
                    "    b: i64,\n"
                    ") -> i64 {\n"
                    "    // Inline comment\n"
                    "    a + b\n\n"
                    "}\n\n"
                    "pub fn zero_helper() -> i64 { 0 }\n",
                    encoding="utf-8",
                ),
                True,
                (),
            ),
            (
                "operator-change",
                lambda r, _g: r.write_text(
                    "pub fn add_amount(a: i64, b: i64) -> i64 { a - b }\n"
                    "pub fn zero_helper() -> i64 { 0 }\n",
                    encoding="utf-8",
                ),
                False,
                ("SHA-256 mismatch", "add_amount"),
            ),
            (
                "added-if-branch",
                lambda r, _g: r.write_text(
                    "pub fn add_amount(a: i64, b: i64) -> i64 {\n"
                    "    if a < 0 { return 0; }\n"
                    "    a + b\n"
                    "}\n"
                    "pub fn zero_helper() -> i64 { 0 }\n",
                    encoding="utf-8",
                ),
                False,
                ("SHA-256 mismatch", "add_amount", "delta +1"),
            ),
            (
                "unregistered-fn",
                lambda r, _g: r.write_text(
                    "pub fn add_amount(a: i64, b: i64) -> i64 { a + b }\n"
                    "pub fn zero_helper() -> i64 { 0 }\n"
                    "pub fn new_tax_rule(x: i64) -> i64 { x * 3 }\n",
                    encoding="utf-8",
                ),
                False,
                ("Unregistered", "new_tax_rule"),
            ),
            (
                "stale-entry",
                lambda r, _g: r.write_text(
                    "pub fn add_amount(a: i64, b: i64) -> i64 { a + b }\n",
                    encoding="utf-8",
                ),
                False,
                ("Stale registry entry", "zero_helper"),
            ),
            (
                "missing-lean-theorem",
                lambda _r, g: _mutate_evidence(g, "nonexistent_theorem"),
                False,
                ("Unknown Lean theorem", "nonexistent_theorem"),
            ),
            (
                "non-universal-theorem",
                lambda _r, g: _mutate_evidence(g, "concrete_only"),
                False,
                ("no parameterized Lean theorem",),
            ),
            (
                "concrete-kani-after-symbolic",
                lambda _r, g: _mutate_kani_evidence(g, "concrete_after_symbolic"),
                False,
                ("no symbolic Kani harness",),
            ),
            (
                "non-proof-kani-helper",
                lambda _r, g: _mutate_kani_evidence(g, "non_proof_helper"),
                False,
                ("Unknown Kani harness", "non_proof_helper"),
            ),
            (
                "disallowed-excluded-generated",
                lambda _r, g: _mutate_excluded(
                    g, ["backend-rs/crates/portfolio-exact/src/tax/sample.rs"]
                ),
                False,
                ("Disallowed excluded_generated", "sample.rs"),
            ),
            (
                "empty-excluded-generated",
                lambda _r, g: _mutate_excluded(g, []),
                False,
                ("excluded_generated", "non-empty list"),
            ),
        ]
        for label, mutate, expect_ok, expected in cases:
            failure = _check_mutation(base, label, mutate, expect_ok, expected)
            if failure is not None:
                failures.append(failure)
        refusal_failure = _check_update_refusal(base)
        if refusal_failure is not None:
            failures.append(refusal_failure)

    if failures:
        for failure in failures:
            print(f"self-test FAILED: {failure}", file=sys.stderr)
        return 1
    print(
        "domain logic registry self-test passed "
        "(baseline, comments/whitespace, operator change, added branch, "
        "unregistered fn, stale entry, missing Lean theorem, non-universal theorem, "
        "concrete Kani after symbolic, non-proof Kani helper, disallowed/empty excluded_generated, "
        "update-hashes refusal)"
    )
    return 0


def parse_args(argv: list[str] | None) -> argparse.Namespace:
    """Parse CLI arguments."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--registry", default=str(DEFAULT_REGISTRY))
    parser.add_argument("--root", default=str(REPO_ROOT))
    parser.add_argument(
        "--advisory-diff",
        default=None,
        help="git ref to compare verified hash changes against for non-blocking proof warnings",
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="validate registry (default mode)")
    mode.add_argument(
        "--update-hashes",
        action="store_true",
        help="refresh sha256 only for existing classified entries",
    )
    mode.add_argument("--self-test", action="store_true", help="run isolated mutation suite")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    """CLI entry point."""
    args = parse_args(argv)
    if args.self_test:
        return run_self_test()

    root = Path(args.root).resolve()
    registry_path = Path(args.registry)
    if not registry_path.is_absolute():
        registry_path = Path.cwd() / registry_path

    if args.update_hashes:
        return update_hashes(registry_path, root)

    errors, registry, discovered, ctx = validate_registry(registry_path, root)
    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        return 1
    if args.advisory_diff:
        emit_advisory_diff(registry_path, root, args.advisory_diff, registry, ctx)
    print(f"{len(discovered)}/{len(registry.get('functions', {}))} domain logic items verified")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
