#!/usr/bin/env python3
"""Verify that formal verification counts in documentation match repository truth."""

from __future__ import annotations

import argparse
import json
import re
import shutil
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
MANIFEST_REL = Path("backend-rs/formal/scenarios/manifest.json")
REGISTRY_REL = Path("backend-rs/formal/domain_logic_registry.json")
KANI_SRC_REL = Path("backend-rs/crates/portfolio-formal/src")
KANI_PROOF_RE = re.compile(r"^[ \t]*#\[kani::proof\]", re.MULTILINE)


@dataclass(frozen=True)
class DocCheck:
    """Single regex assertion checking one metric inside a documentation file."""

    metric: str
    pattern: re.Pattern[str]
    label: str
    section: str | None = None


DOC_CHECKS: dict[Path, tuple[DocCheck, ...]] = {
    Path("AGENTS.md"): (
        DocCheck(
            metric="scenarios",
            pattern=re.compile(r"\((\d+)/(\d+)\s+at baseline\)"),
            label="baseline scenario count",
        ),
        DocCheck(
            metric="kani_harnesses",
            pattern=re.compile(r"full\s+(\d+)-harness suite"),
            label="Kani harness suite count",
        ),
        DocCheck(
            metric="registry_functions",
            pattern=re.compile(r"\*\*(\d+)/(\d+)\*\*\s+at baseline"),
            label="baseline domain-logic registry count",
        ),
    ),
    Path("CONTRIBUTING.md"): (
        DocCheck(
            metric="scenarios",
            pattern=re.compile(r"All\s+\*\*(\d+)\*\*\s+named domain scenarios"),
            label="named domain scenario count",
        ),
        DocCheck(
            metric="kani_harnesses",
            pattern=re.compile(r"full\s+(\d+)-harness suite"),
            label="Kani harness suite count",
        ),
        DocCheck(
            metric="registry_functions",
            pattern=re.compile(r"enforces\s+\*\*(\d+)/(\d+)\*\*\s+fingerprinted items"),
            label="domain-logic registry count",
        ),
    ),
    Path("backend-rs/formal/README.md"): (
        DocCheck(
            metric="scenarios",
            pattern=re.compile(r"Every one of the\s+\*\*(\d+)\*\*\s+named domain scenarios"),
            label="intro scenario count",
        ),
        DocCheck(
            metric="scenarios",
            pattern=re.compile(r"\(`(\d+)`\s+`theorem scenario_<symbol>` proofs"),
            label="Lean generated scenario count",
        ),
        DocCheck(
            metric="scenarios",
            pattern=re.compile(r"\(`(\d+)`\s+`scenario_<symbol>` harnesses\)"),
            label="Kani generated scenario count",
        ),
        DocCheck(
            metric="scenarios",
            pattern=re.compile(r"canonical registry of all\s+(\d+)\s+scenarios"),
            label="manifest scenario count",
        ),
        DocCheck(
            metric="scenarios",
            pattern=re.compile(r"## Scenario Coverage Matrix \((\d+)/(\d+)\)"),
            label="scenario coverage matrix heading",
        ),
        DocCheck(
            metric="scenarios",
            pattern=re.compile(r"\|\s*\*\*Total\*\*\s*\|\s*\*\*(\d+)\*\*\s*\|"),
            label="scenario coverage matrix total row",
            section="## Scenario Coverage Matrix",
        ),
        DocCheck(
            metric="scenarios",
            pattern=re.compile(r"Expect\s+`(\d+)/(\d+)`"),
            label="expected scenario total",
        ),
        DocCheck(
            metric="kani_harnesses",
            pattern=re.compile(r"\*\*(\d+)\s+total\*\*"),
            label="Kani total harness count",
        ),
        DocCheck(
            metric="kani_harnesses",
            pattern=re.compile(r"The full\s+(\d+)-harness Kani suite"),
            label="Kani budget harness count",
        ),
        DocCheck(
            metric="registry_functions",
            pattern=re.compile(r"of all\s+\*\*(\d+)\*\*\s+domain logic items"),
            label="domain-logic registry intro count",
        ),
        DocCheck(
            metric="registry_functions",
            pattern=re.compile(r"## Static Domain Logic Registry \((\d+)/(\d+)\)"),
            label="domain-logic registry heading",
        ),
        DocCheck(
            metric="registry_functions",
            pattern=re.compile(r"\|\s*\*\*Total\*\*\s*\|\s*\*\*(\d+)\*\*\s*\|"),
            label="domain-logic registry total row",
            section="## Static Domain Logic Registry",
        ),
    ),
}


def compute_counts(root: Path) -> dict[str, int]:
    """Compute authoritative scenario, Kani harness, and registry counts under `root`."""
    manifest = json.loads((root / MANIFEST_REL).read_text(encoding="utf-8"))
    scenarios = manifest.get("scenarios")
    if not isinstance(scenarios, list):
        raise ValueError(f"{MANIFEST_REL}: 'scenarios' must be a list")

    registry = json.loads((root / REGISTRY_REL).read_text(encoding="utf-8"))
    functions = registry.get("functions")
    if not isinstance(functions, dict):
        raise ValueError(f"{REGISTRY_REL}: 'functions' must be an object")

    kani_dir = root / KANI_SRC_REL
    if not kani_dir.is_dir():
        raise ValueError(f"Missing Kani source directory: {KANI_SRC_REL}")
    kani_count = sum(
        len(KANI_PROOF_RE.findall(path.read_text(encoding="utf-8")))
        for path in sorted(kani_dir.rglob("*.rs"))
    )
    return {
        "scenarios": len(scenarios),
        "kani_harnesses": kani_count,
        "registry_functions": len(functions),
    }


def _slice_section(text: str, heading_prefix: str) -> tuple[str, int]:
    """Return the markdown section starting at `heading_prefix` and its 1-based line offset."""
    lines = text.splitlines(keepends=True)
    start_idx: int | None = None
    for idx, line in enumerate(lines):
        if line.startswith(heading_prefix):
            start_idx = idx
            break
    if start_idx is None:
        return "", 1
    end_idx = len(lines)
    for idx in range(start_idx + 1, len(lines)):
        if lines[idx].startswith("## "):
            end_idx = idx
            break
    return "".join(lines[start_idx:end_idx]), start_idx + 1


def check_doc_counts(root: Path) -> tuple[dict[str, int], list[str]]:
    """Return `(counts, errors)` after validating every documented count under `root`."""
    counts = compute_counts(root)
    errors: list[str] = []

    for doc_rel, checks in DOC_CHECKS.items():
        doc_path = root / doc_rel
        if not doc_path.exists():
            errors.append(f"{doc_rel}: missing documentation file")
            continue
        text = doc_path.read_text(encoding="utf-8")
        for check in checks:
            target_text = text
            line_offset = 1
            if check.section is not None:
                target_text, line_offset = _slice_section(text, check.section)
            matches = list(check.pattern.finditer(target_text))
            if not matches:
                errors.append(
                    f"{doc_rel}: missing {check.label} pattern for {check.metric}"
                )
                continue
            expected = counts[check.metric]
            for match in matches:
                line_no = line_offset + target_text[: match.start()].count("\n")
                for group in match.groups():
                    found = int(group)
                    if found != expected:
                        errors.append(
                            f"{doc_rel}:{line_no}: {check.label} ({check.metric}) "
                            f"reports {found}, expected {expected}"
                        )
    return counts, errors


def _copy_self_test_files(dst_root: Path) -> None:
    for rel in (MANIFEST_REL, REGISTRY_REL, *DOC_CHECKS):
        target = dst_root / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(REPO_ROOT / rel, target)
    shutil.copytree(REPO_ROOT / KANI_SRC_REL, dst_root / KANI_SRC_REL)


def _assert_stale_mutation(
    root: Path,
    doc_rel: Path,
    old: str,
    new: str,
    expected_marker: str,
) -> str | None:
    doc_path = root / doc_rel
    original = doc_path.read_text(encoding="utf-8")
    if old not in original:
        return f"self-test fixture mismatch: {old!r} not found in {doc_rel}"
    doc_path.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        _, errors = check_doc_counts(root)
    finally:
        doc_path.write_text(original, encoding="utf-8")
    if not errors:
        return f"stale mutation ({doc_rel}: {old!r} -> {new!r}) was not caught"
    joined = "\n".join(errors)
    if str(doc_rel) not in joined or expected_marker not in joined:
        return f"stale mutation error lacked {doc_rel} or {expected_marker}: {joined}"
    return None


def run_self_test() -> int:
    """Mutate stale counts in a temp workspace and assert every drift is rejected."""
    failures: list[str] = []
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        _copy_self_test_files(root)
        counts, clean_errors = check_doc_counts(root)
        if clean_errors:
            failures.append(f"clean self-test workspace failed: {clean_errors}")

        sc = counts["scenarios"]
        kani = counts["kani_harnesses"]
        reg = counts["registry_functions"]
        mutations = (
            (
                Path("AGENTS.md"),
                f"({sc}/{sc} at baseline)",
                f"({sc - 1}/{sc} at baseline)",
                str(sc - 1),
            ),
            (
                Path("CONTRIBUTING.md"),
                f"full {kani}-harness suite",
                f"full {kani - 1}-harness suite",
                str(kani - 1),
            ),
            (
                Path("backend-rs/formal/README.md"),
                f"## Static Domain Logic Registry ({reg}/{reg})",
                f"## Static Domain Logic Registry ({reg - 1}/{reg - 1})",
                str(reg - 1),
            ),
        )
        for doc_rel, old, new, marker in mutations:
            problem = _assert_stale_mutation(root, doc_rel, old, new, marker)
            if problem is not None:
                failures.append(problem)

        agents_path = root / "AGENTS.md"
        original = agents_path.read_text(encoding="utf-8")
        agents_path.write_text(
            original.replace(f"({sc}/{sc} at baseline)", "(removed)", 1),
            encoding="utf-8",
        )
        _, missing_errors = check_doc_counts(root)
        agents_path.write_text(original, encoding="utf-8")
        if not any("missing baseline scenario count pattern" in err for err in missing_errors):
            failures.append(f"removed pattern was not caught: {missing_errors}")

    if failures:
        for failure in failures:
            print(f"doc-count self-test FAILED: {failure}", file=sys.stderr)
        return 1
    print(
        "doc-count drift gate self-test passed "
        "(clean baseline, stale scenario/Kani/registry mutations, removed pattern)"
    )
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", default=None)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)

    if args.self_test:
        return run_self_test()
    if not args.check:
        parser.error("specify --check or --self-test")

    root = Path(args.root).resolve() if args.root else REPO_ROOT
    try:
        counts, errors = check_doc_counts(root)
    except (OSError, ValueError, KeyError, json.JSONDecodeError) as error:
        print(f"doc-count check error: {error}", file=sys.stderr)
        return 1

    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        return 1

    print(
        "doc-count check passed "
        f"(scenarios={counts['scenarios']}, "
        f"kani_harnesses={counts['kani_harnesses']}, "
        f"registry_functions={counts['registry_functions']})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
