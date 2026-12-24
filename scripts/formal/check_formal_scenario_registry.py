#!/usr/bin/env python3
"""Completeness and drift gate for the formal scenario registry."""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_MANIFEST = REPO_ROOT / "backend-rs" / "formal" / "scenarios" / "manifest.json"
GENERATOR = Path(__file__).resolve().parent / "generate_formal_cases.py"
LEAN_GENERATED = (
    REPO_ROOT
    / "backend-rs"
    / "formal"
    / "lean"
    / "PortfolioSpec"
    / "Generated"
    / "Scenarios.lean"
)
RUST_GENERATED = (
    REPO_ROOT
    / "backend-rs"
    / "crates"
    / "portfolio-formal"
    / "src"
    / "generated_scenarios.rs"
)

RUST_COMMENT_OR_STRING_RE = re.compile(
    r"//[^\n]*"
    r"|/\*[\s\S]*?\*/"
    r'|(?:[bc]?r)(#*)".*?"\1'
    r'|"(?:\\.|[^"\\])*"'
    r"|b?'(?:\\.|[^'\\])'",
    re.DOTALL,
)
RUST_TEST_RE = re.compile(
    r"#\[test\]\s*\n\s*(?:#\[[^\]]*\]\s*\n\s*)*fn\s+([A-Za-z0-9_]+)",
    re.MULTILINE,
)

TEST_SOURCE_GLOB = "backend-rs/crates/*/tests/*.rs"
LEAN_ROOT = REPO_ROOT / "backend-rs" / "formal" / "lean"
KANI_ROOT = REPO_ROOT / "backend-rs" / "crates" / "portfolio-formal" / "src"
EVIDENCE_STRENGTHS = {"universal", "concrete"}
LEAN_BINDER_RE = re.compile(r"[\(\{\[][^\)\}\]]*:")
EXCLUSION_REASONS = {
    "property_suite",
    "oracle",
    "display_labels",
    "primitive_types",
    "architecture_guard",
    "io_integration",
    "contract_export",
    "kernel_unit_tests",
    "parity_harness",
    "wrapper_invariants",
    "refinement_harness",
}


def sanitize(identifier: str) -> str:
    """Return the deterministic formal symbol suffix for a registry id."""
    return re.sub(r"[^A-Za-z0-9]", "_", identifier)


def resolve_repo_path(path_text: str) -> Path:
    path = Path(path_text)
    return path if path.is_absolute() else REPO_ROOT / path


def strip_rust_comments_and_strings(source: str) -> str:
    """Blank out Rust comments and string/char literals so fixture text is not parsed as tests."""
    return RUST_COMMENT_OR_STRING_RE.sub(
        lambda match: re.sub(r"[^\n]", " ", match.group(0)),
        source,
    )


def parse_rust_tests(path: Path) -> list[str]:
    text = strip_rust_comments_and_strings(path.read_text(encoding="utf-8"))
    names = []
    for match in RUST_TEST_RE.finditer(text):
        name = match.group(1)
        names.append(name[5:] if name.startswith("test_") else name)
    return names


def normalize_selector(name: object) -> str:
    if not isinstance(name, str) or not name:
        raise ValueError(f"Invalid rust_tests selector entry: {name!r}")
    return name[5:] if name.startswith("test_") else name


def reject_unknown_selectors(
    entry: dict,
    selector_kind: str,
    requested: set[str],
    available: set[str],
) -> None:
    unknown = sorted(requested - available)
    if unknown:
        raise ValueError(
            f"rust_tests {selector_kind} selector names not found in "
            f"{entry.get('path')}: {', '.join(unknown)}"
        )


def select_rust_tests(entry: dict, names: list[str]) -> list[str]:
    include = entry.get("include")
    exclude = entry.get("exclude")
    selected = list(names)
    available = set(names)
    if include is not None:
        if not isinstance(include, list):
            raise ValueError(f"rust_tests include selector must be a list: {entry!r}")
        included = {normalize_selector(name) for name in include}
        reject_unknown_selectors(entry, "include", included, available)
        selected = [name for name in selected if name in included]
    if exclude is not None:
        if not isinstance(exclude, list):
            raise ValueError(f"rust_tests exclude selector must be a list: {entry!r}")
        excluded = {normalize_selector(name) for name in exclude}
        reject_unknown_selectors(entry, "exclude", excluded, available)
        selected = [name for name in selected if name not in excluded]
    return selected


def parse_inventory(inventory: list[dict]) -> tuple[dict[str, tuple], dict[tuple, str], list[str]]:
    expected_by_id: dict[str, tuple] = {}
    expected_source_to_id: dict[tuple, str] = {}
    errors: list[str] = []
    for entry in inventory:
        kind = entry.get("kind")
        path_text = entry.get("path")
        prefix = entry.get("prefix")
        valid_fields = (
            isinstance(kind, str)
            and isinstance(path_text, str)
            and isinstance(prefix, str)
        )
        if not valid_fields:
            errors.append(f"Invalid inventory entry: {entry!r}")
            continue
        path = resolve_repo_path(path_text)
        if not path.exists():
            errors.append(f"Inventory path does not exist: {path_text}")
            continue
        if kind == "fixture":
            collection = entry.get("collection")
            if not isinstance(collection, str):
                errors.append(f"Fixture inventory entry missing collection: {path_text}")
                continue
            try:
                fixture = json.loads(path.read_text(encoding="utf-8"))
            except (OSError, json.JSONDecodeError) as error:
                errors.append(f"Cannot parse fixture {path_text}: {error}")
                continue
            items = fixture.get(collection)
            if not isinstance(items, list):
                errors.append(f"Fixture {path_text} has no array collection {collection!r}")
                continue
            for item in items:
                native_id = item.get("id") if isinstance(item, dict) else None
                if not isinstance(native_id, str) or not native_id:
                    errors.append(f"Fixture {path_text}::{collection} contains item without id")
                    continue
                expected_id = f"{prefix}.{native_id}"
                source_key = (kind, path_text, collection, native_id)
                add_expected(expected_id, source_key, expected_by_id, expected_source_to_id, errors)
        elif kind == "rust_tests":
            try:
                names = parse_rust_tests(path)
            except OSError as error:
                errors.append(f"Cannot read Rust test file {path_text}: {error}")
                continue
            try:
                selected_names = select_rust_tests(entry, names)
            except ValueError as error:
                errors.append(str(error))
                continue
            if not isinstance(selected_names, list):
                errors.append(f"Invalid rust_tests selection in {entry!r}")
                continue
            for native_id in selected_names:
                expected_id = f"{prefix}.{native_id}"
                source_key = (kind, path_text, None, native_id)
                add_expected(expected_id, source_key, expected_by_id, expected_source_to_id, errors)
        else:
            errors.append(f"Unsupported inventory kind {kind!r} in {entry!r}")
    return expected_by_id, expected_source_to_id, errors


def add_expected(
    expected_id: str,
    source_key: tuple,
    expected_by_id: dict[str, tuple],
    expected_source_to_id: dict[tuple, str],
    errors: list[str],
) -> None:
    if expected_id in expected_by_id:
        errors.append(f"Duplicate inventory scenario id: {expected_id}")
    else:
        expected_by_id[expected_id] = source_key
    if source_key in expected_source_to_id:
        errors.append(f"Duplicate inventory source: {source_key}")
    else:
        expected_source_to_id[source_key] = expected_id


def enumerate_test_sources() -> list[str]:
    """Return every workspace integration-test file, repo-relative."""
    return sorted(
        path.relative_to(REPO_ROOT).as_posix() for path in REPO_ROOT.glob(TEST_SOURCE_GLOB)
    )


def validate_excluded_sources(manifest: dict) -> list[str]:
    """Require every test source to be registered or excluded with a reason and pinned count."""
    errors: list[str] = []
    excluded = manifest.get("excluded_sources")
    if not isinstance(excluded, list):
        return ["Manifest excluded_sources must be a list"]
    registered = {
        entry.get("path")
        for entry in manifest.get("inventory", [])
        if isinstance(entry, dict) and entry.get("kind") == "rust_tests"
    }
    excluded_paths: set[str] = set()
    for entry in excluded:
        if not isinstance(entry, dict):
            errors.append(f"Excluded source entry must be an object: {entry!r}")
            continue
        path_text = entry.get("path")
        reason = entry.get("reason")
        recorded = entry.get("native_tests")
        if not isinstance(path_text, str) or not isinstance(recorded, int):
            errors.append(f"Invalid excluded source entry: {entry!r}")
            continue
        if reason not in EXCLUSION_REASONS:
            errors.append(f"Invalid exclusion reason for {path_text}: {reason!r}")
        if path_text in excluded_paths:
            errors.append(f"Duplicate excluded source: {path_text}")
        excluded_paths.add(path_text)
        if path_text in registered:
            errors.append(f"Source is both registered and excluded: {path_text}")
        path = resolve_repo_path(path_text)
        if not path.exists():
            errors.append(f"Excluded source does not exist: {path_text}")
            continue
        actual = len(parse_rust_tests(path))
        if actual != recorded:
            errors.append(
                f"Excluded source count changed: {path_text} has {actual} native tests, "
                f"manifest records {recorded}"
            )
    for path_text in enumerate_test_sources():
        if path_text not in excluded_paths and path_text not in registered:
            errors.append(
                f"Unclassified test source: {path_text} "
                "(register it in inventory or add it to excluded_sources)"
            )
    return errors


def read_tree_sources(root: Path) -> str:
    """Concatenate every Lean or Rust source under a root, skipping build output."""
    parts: list[str] = []
    for path in sorted(root.rglob("*")):
        if path.suffix not in {".lean", ".rs"} or ".lake" in path.parts:
            continue
        parts.append(path.read_text(encoding="utf-8"))
    return "\n".join(parts)


def theorem_statement(lean_source: str, name: str) -> str | None:
    match = re.search(rf"theorem\s+{re.escape(name)}\b([\s\S]*?):=", lean_source)
    return match.group(1) if match else None


def kani_harness_body(kani_source: str, name: str) -> str | None:
    match = re.search(
        rf"#\[kani::proof\][\s\S]*?fn\s+{re.escape(name)}\s*\([\s\S]*?\n\}}",
        kani_source,
    )
    return match.group(0) if match else None


def validate_evidence(manifest: dict) -> list[str]:
    """Check that invariant/guardrail evidence is real and as strong as claimed."""
    errors: list[str] = []
    lean_source = read_tree_sources(LEAN_ROOT)
    kani_source = read_tree_sources(KANI_ROOT)
    for scenario in manifest.get("scenarios", []):
        if not isinstance(scenario, dict):
            continue
        scenario_id = scenario.get("id", "<unknown>")
        obligation = scenario.get("obligation")
        evidence = scenario.get("evidence")
        if obligation == "exact_value":
            if evidence is not None:
                errors.append(f"Evidence is not allowed on exact_value scenario {scenario_id}")
            reclassified = scenario.get("reclassified_from")
            if reclassified is not None and reclassified not in {"invariant", "guardrail"}:
                errors.append(
                    f"Invalid reclassified_from for {scenario_id}: {reclassified!r}"
                )
            continue
        if not isinstance(evidence, dict):
            errors.append(f"Missing evidence for {obligation} scenario {scenario_id}")
            continue
        strength = evidence.get("strength")
        if strength not in EVIDENCE_STRENGTHS:
            errors.append(f"Invalid evidence strength for {scenario_id}: {strength!r}")
            continue
        if obligation == "invariant" and strength != "universal":
            errors.append(f"Invariant scenario {scenario_id} must have universal evidence")
        lean_names = evidence.get("lean")
        kani_names = evidence.get("kani")
        if not isinstance(lean_names, list) or not lean_names:
            errors.append(f"Evidence for {scenario_id} must cite at least one Lean theorem")
            lean_names = []
        if not isinstance(kani_names, list) or not kani_names:
            errors.append(f"Evidence for {scenario_id} must cite at least one Kani harness")
            kani_names = []
        has_parameterised_theorem = False
        for name in lean_names:
            statement = theorem_statement(lean_source, name)
            if statement is None:
                errors.append(f"Unknown Lean theorem {name} cited by {scenario_id}")
            elif LEAN_BINDER_RE.search(statement):
                has_parameterised_theorem = True
        if strength == "universal" and lean_names and not has_parameterised_theorem:
            errors.append(
                f"Universal evidence for {scenario_id} cites no parameterised Lean theorem"
            )
        has_symbolic_harness = False
        for name in kani_names:
            body = kani_harness_body(kani_source, name)
            if body is None:
                errors.append(f"Unknown Kani harness {name} cited by {scenario_id}")
            elif "kani::any()" in body:
                has_symbolic_harness = True
        if strength == "universal" and kani_names and not has_symbolic_harness:
            errors.append(
                f"Universal evidence for {scenario_id} cites no symbolic Kani harness"
            )
        kernel = evidence.get("kernel")
        if kernel is not None and not any(
            kernel in (kani_harness_body(kani_source, name) or "") for name in kani_names
        ):
            errors.append(
                f"Kani evidence for {scenario_id} does not reference kernel {kernel}"
            )
        if strength == "concrete":
            expected = f"scenario_{sanitize(scenario_id)}"
            if expected not in lean_names or expected not in kani_names:
                errors.append(
                    f"Concrete evidence for {scenario_id} must cite its generated "
                    f"certificate {expected}"
                )
    return errors


def validate_manifest(manifest_path: Path, verify_generated: bool = True) -> tuple[list[str], dict]:
    errors: list[str] = []
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        return [f"Cannot read manifest {manifest_path}: {error}"], {}

    if manifest.get("version") != 1:
        errors.append(f"Unsupported manifest version: {manifest.get('version')!r}")
    inventory = manifest.get("inventory")
    scenarios = manifest.get("scenarios")
    if not isinstance(inventory, list):
        errors.append("Manifest inventory must be a list")
        inventory = []
    if not isinstance(scenarios, list):
        errors.append("Manifest scenarios must be a list")
        scenarios = []

    expected_by_id, expected_source_to_id, inventory_errors = parse_inventory(inventory)
    errors.extend(inventory_errors)
    errors.extend(validate_excluded_sources(manifest))
    errors.extend(validate_evidence(manifest))

    manifest_ids: set[str] = set()
    manifest_sources: set[tuple] = set()
    for scenario in scenarios:
        if not isinstance(scenario, dict):
            errors.append(f"Scenario entry must be an object: {scenario!r}")
            continue
        scenario_id = scenario.get("id")
        source = scenario.get("source")
        if not isinstance(scenario_id, str) or not scenario_id:
            errors.append(f"Scenario missing string id: {scenario!r}")
            continue
        if not isinstance(source, dict):
            errors.append(f"Scenario {scenario_id} missing source object")
            continue
        if scenario_id in manifest_ids:
            errors.append(f"Duplicate scenario id: {scenario_id}")
        manifest_ids.add(scenario_id)
        source_key = (
            source.get("kind"),
            source.get("path"),
            source.get("collection"),
            source.get("id"),
        )
        if source_key in manifest_sources:
            errors.append(f"Duplicate scenario source: {scenario_id} -> {source_key}")
        manifest_sources.add(source_key)
        if scenario_id not in expected_by_id:
            errors.append(f"Orphan scenario id: {scenario_id}")
        if source_key not in expected_source_to_id:
            errors.append(f"Orphan scenario source: {scenario_id} -> {source_key}")
        elif scenario_id in expected_by_id and expected_by_id[scenario_id] != source_key:
            errors.append(f"Scenario source mismatch for {scenario_id}: {source_key}")

    for expected_id in sorted(set(expected_by_id) - manifest_ids):
        errors.append(f"Missing scenario: {expected_id}")
    for source_key in sorted(set(expected_source_to_id) - manifest_sources, key=repr):
        errors.append(f"Unused inventory source: {source_key}")

    if verify_generated:
        lean_text = LEAN_GENERATED.read_text(encoding="utf-8") if LEAN_GENERATED.exists() else ""
        rust_text = RUST_GENERATED.read_text(encoding="utf-8") if RUST_GENERATED.exists() else ""
        for expected_id in sorted(expected_by_id):
            symbol = f"scenario_{sanitize(expected_id)}"
            if not re.search(rf"\btheorem\s+{re.escape(symbol)}\b", lean_text):
                errors.append(f"Missing Lean theorem {symbol} in {LEAN_GENERATED}")
            if not re.search(rf"\bfn\s+{re.escape(symbol)}\s*\(", rust_text):
                errors.append(f"Missing Kani harness {symbol} in {RUST_GENERATED}")
    return errors, manifest


def run_generator_check(manifest_path: Path) -> list[str]:
    result = subprocess.run(
        [sys.executable, str(GENERATOR), "--manifest", str(manifest_path), "--check"],
        text=True,
        capture_output=True,
        check=False,
    )
    if result.returncode == 0:
        return []
    output = (result.stderr or result.stdout).strip()
    return [f"Generator drift check failed:\n{output}"]


def run_self_test() -> int:
    base_manifest = json.loads(DEFAULT_MANIFEST.read_text(encoding="utf-8"))
    failures: list[str] = []
    with tempfile.TemporaryDirectory() as tmp:
        tmp_root = Path(tmp)
        missing = json.loads(json.dumps(base_manifest))
        missing["scenarios"] = missing["scenarios"][1:]
        missing_path = tmp_root / "missing.json"
        missing_path.write_text(json.dumps(missing), encoding="utf-8")
        missing_result = subprocess.run(
            [sys.executable, __file__, "--manifest", str(missing_path)],
            text=True,
            capture_output=True,
            check=False,
        )
        if missing_result.returncode == 0 or "Missing scenario:" not in missing_result.stderr:
            failures.append("self-test missing-scenario mutation did not fail as expected")

        duplicate = json.loads(json.dumps(base_manifest))
        duplicated_scenario = json.loads(json.dumps(duplicate["scenarios"][0]))
        duplicated_scenario["id"] = duplicated_scenario["id"] + "_duplicate"
        duplicate["scenarios"].append(duplicated_scenario)
        duplicate_path = tmp_root / "duplicate_source.json"
        duplicate_path.write_text(json.dumps(duplicate), encoding="utf-8")
        duplicate_result = subprocess.run(
            [sys.executable, __file__, "--manifest", str(duplicate_path)],
            text=True,
            capture_output=True,
            check=False,
        )
        if (
            duplicate_result.returncode == 0
            or "Duplicate scenario source:" not in duplicate_result.stderr
        ):
            failures.append("self-test duplicate-source mutation did not fail as expected")

        duplicate_id = json.loads(json.dumps(base_manifest))
        duplicate_id["scenarios"].append(json.loads(json.dumps(duplicate_id["scenarios"][0])))
        duplicate_id_path = tmp_root / "duplicate_id.json"
        duplicate_id_path.write_text(json.dumps(duplicate_id), encoding="utf-8")
        duplicate_id_result = subprocess.run(
            [sys.executable, __file__, "--manifest", str(duplicate_id_path)],
            text=True,
            capture_output=True,
            check=False,
        )
        if (
            duplicate_id_result.returncode == 0
            or "Duplicate scenario id:" not in duplicate_id_result.stderr
        ):
            failures.append("self-test duplicate-id mutation did not fail as expected")

        unknown_selector = json.loads(json.dumps(base_manifest))
        rust_entry = next(
            entry
            for entry in unknown_selector["inventory"]
            if entry.get("kind") == "rust_tests"
        )
        rust_entry["include"] = ["test_misspelled_selector_name"]
        unknown_selector_path = tmp_root / "unknown_selector.json"
        unknown_selector_path.write_text(
            json.dumps(unknown_selector), encoding="utf-8"
        )
        unknown_selector_result = subprocess.run(
            [sys.executable, __file__, "--manifest", str(unknown_selector_path)],
            text=True,
            capture_output=True,
            check=False,
        )
        if (
            unknown_selector_result.returncode == 0
            or "selector names not found in" not in unknown_selector_result.stderr
        ):
            failures.append(
                "self-test misspelled-selector mutation did not fail as expected"
            )

        unknown_exclude = json.loads(json.dumps(base_manifest))
        rust_entry = next(
            entry
            for entry in unknown_exclude["inventory"]
            if entry.get("kind") == "rust_tests"
        )
        rust_entry["exclude"] = ["test_misspelled_exclude_name"]
        unknown_exclude_path = tmp_root / "unknown_exclude.json"
        unknown_exclude_path.write_text(
            json.dumps(unknown_exclude), encoding="utf-8"
        )
        unknown_exclude_result = subprocess.run(
            [sys.executable, __file__, "--manifest", str(unknown_exclude_path)],
            text=True,
            capture_output=True,
            check=False,
        )
        if (
            unknown_exclude_result.returncode == 0
            or "selector names not found in" not in unknown_exclude_result.stderr
        ):
            failures.append(
                "self-test misspelled-exclude mutation did not fail as expected"
            )

        unclassified = json.loads(json.dumps(base_manifest))
        unclassified["excluded_sources"] = unclassified["excluded_sources"][1:]
        unclassified_path = tmp_root / "unclassified_source.json"
        unclassified_path.write_text(json.dumps(unclassified), encoding="utf-8")
        unclassified_result = subprocess.run(
            [sys.executable, __file__, "--manifest", str(unclassified_path)],
            text=True,
            capture_output=True,
            check=False,
        )
        if (
            unclassified_result.returncode == 0
            or "Unclassified test source:" not in unclassified_result.stderr
        ):
            failures.append(
                "self-test unclassified-source mutation did not fail as expected"
            )

        stale_count = json.loads(json.dumps(base_manifest))
        stale_count["excluded_sources"][0]["native_tests"] += 1
        stale_count_path = tmp_root / "stale_exclusion_count.json"
        stale_count_path.write_text(json.dumps(stale_count), encoding="utf-8")
        stale_count_result = subprocess.run(
            [sys.executable, __file__, "--manifest", str(stale_count_path)],
            text=True,
            capture_output=True,
            check=False,
        )
        if (
            stale_count_result.returncode == 0
            or "Excluded source count changed:" not in stale_count_result.stderr
        ):
            failures.append(
                "self-test stale-exclusion-count mutation did not fail as expected"
            )

        phantom_exclusion = json.loads(json.dumps(base_manifest))
        phantom_exclusion["excluded_sources"].append(
            {
                "path": "backend-rs/crates/portfolio-core/tests/phantom_test.rs",
                "reason": "io_integration",
                "native_tests": 0,
            }
        )
        phantom_path = tmp_root / "phantom_exclusion.json"
        phantom_path.write_text(json.dumps(phantom_exclusion), encoding="utf-8")
        phantom_result = subprocess.run(
            [sys.executable, __file__, "--manifest", str(phantom_path)],
            text=True,
            capture_output=True,
            check=False,
        )
        if (
            phantom_result.returncode == 0
            or "Excluded source does not exist:" not in phantom_result.stderr
        ):
            failures.append(
                "self-test phantom-exclusion mutation did not fail as expected"
            )

        def run_manifest(mutation: dict, filename: str) -> subprocess.CompletedProcess:
            path = tmp_root / filename
            path.write_text(json.dumps(mutation), encoding="utf-8")
            return subprocess.run(
                [sys.executable, __file__, "--manifest", str(path)],
                text=True,
                capture_output=True,
                check=False,
            )

        missing_evidence = json.loads(json.dumps(base_manifest))
        target = next(
            scenario
            for scenario in missing_evidence["scenarios"]
            if scenario.get("obligation") == "invariant"
        )
        target.pop("evidence", None)
        missing_evidence_result = run_manifest(missing_evidence, "missing_evidence.json")
        if (
            missing_evidence_result.returncode == 0
            or "Missing evidence for invariant scenario" not in missing_evidence_result.stderr
        ):
            failures.append("self-test missing-evidence mutation did not fail as expected")

        weak_theorem = json.loads(json.dumps(base_manifest))
        target = next(
            scenario
            for scenario in weak_theorem["scenarios"]
            if scenario.get("obligation") == "invariant"
        )
        target["evidence"] = {
            "strength": "universal",
            "lean": ["exemptionLimit_pre_budget"],
            "kani": ["property_xray_normalize_four"],
        }
        weak_theorem_result = run_manifest(weak_theorem, "weak_theorem.json")
        if (
            weak_theorem_result.returncode == 0
            or "no parameterised Lean theorem" not in weak_theorem_result.stderr
        ):
            failures.append("self-test weak-theorem mutation did not fail as expected")

        unknown_harness = json.loads(json.dumps(base_manifest))
        target = next(
            scenario
            for scenario in unknown_harness["scenarios"]
            if scenario.get("obligation") == "invariant"
        )
        target["evidence"] = {
            "strength": "universal",
            "lean": ["normalizeAllocation_ratio_sum"],
            "kani": ["property_does_not_exist"],
        }
        unknown_harness_result = run_manifest(unknown_harness, "unknown_harness.json")
        if (
            unknown_harness_result.returncode == 0
            or "Unknown Kani harness" not in unknown_harness_result.stderr
        ):
            failures.append(
                "self-test unknown-evidence-harness mutation did not fail as expected"
            )

        evidence_on_exact = json.loads(json.dumps(base_manifest))
        target = next(
            scenario
            for scenario in evidence_on_exact["scenarios"]
            if scenario.get("obligation") == "exact_value"
        )
        target["evidence"] = {
            "strength": "concrete",
            "lean": [f"scenario_{sanitize(target['id'])}"],
            "kani": [f"scenario_{sanitize(target['id'])}"],
        }
        evidence_on_exact_result = run_manifest(evidence_on_exact, "evidence_on_exact.json")
        if (
            evidence_on_exact_result.returncode == 0
            or "Evidence is not allowed on exact_value" not in evidence_on_exact_result.stderr
        ):
            failures.append(
                "self-test evidence-on-exact-value mutation did not fail as expected"
            )

    if failures:
        for failure in failures:
            print(f"self-test FAILED: {failure}", file=sys.stderr)
        return 1
    print(
        "formal scenario registry self-test passed "
        "(missing, duplicate source, duplicate id, unknown selector, "
        "unclassified source, stale exclusion count, phantom exclusion, "
        "missing evidence, weak theorem, unknown evidence harness, evidence on exact value)"
    )
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", default=str(DEFAULT_MANIFEST))
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument(
        "--check",
        action="store_true",
        help="also invoke generate_formal_cases.py --check for drift",
    )
    args = parser.parse_args(argv)

    if args.self_test:
        return run_self_test()

    manifest_path = Path(args.manifest)
    if not manifest_path.is_absolute():
        manifest_path = Path.cwd() / manifest_path
    errors, manifest = validate_manifest(manifest_path)
    if args.check:
        errors.extend(run_generator_check(manifest_path))
    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        return 1
    inventory = manifest.get("inventory", [])
    expected_by_id, _sources, _inventory_errors = parse_inventory(inventory)
    scenes = manifest.get("scenarios", [])
    lean_text = LEAN_GENERATED.read_text(encoding="utf-8") if LEAN_GENERATED.exists() else ""
    rust_text = RUST_GENERATED.read_text(encoding="utf-8") if RUST_GENERATED.exists() else ""
    lean_count = sum(
        1
        for expected_id in expected_by_id
        if re.search(
            rf"\btheorem\s+scenario_{re.escape(sanitize(expected_id))}\b", lean_text
        )
    )
    kani_count = sum(
        1
        for expected_id in expected_by_id
        if re.search(
            rf"\bfn\s+scenario_{re.escape(sanitize(expected_id))}\s*\(", rust_text
        )
    )
    total_expected = len(expected_by_id)
    print(
        f"{len(scenes)}/{total_expected} scenarios registered "
        f"(Lean: {lean_count}, Kani: {kani_count})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
