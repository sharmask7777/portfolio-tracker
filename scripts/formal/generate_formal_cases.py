#!/usr/bin/env python3
"""Generate Lean certificates and Kani harnesses from the formal scenario manifest."""

from __future__ import annotations

import argparse
import difflib
import json
import re
import sys
import tempfile
from fractions import Fraction
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_MANIFEST = REPO_ROOT / "backend-rs" / "formal" / "scenarios" / "manifest.json"
LEAN_OUTPUT = REPO_ROOT / "backend-rs" / "formal" / "lean" / "PortfolioSpec" / "Generated" / "Scenarios.lean"
RUST_OUTPUT = REPO_ROOT / "backend-rs" / "crates" / "portfolio-formal" / "src" / "generated_scenarios.rs"


def sanitize(identifier: str) -> str:
    """Return the deterministic formal symbol suffix for a scenario id."""
    return re.sub(r"[^A-Za-z0-9]", "_", identifier)


def parse_date(value: str) -> tuple[int, int, int]:
    parts = value.split("-")
    if len(parts) != 3:
        raise ValueError(f"Invalid ISO date: {value!r}")
    return int(parts[0]), int(parts[1]), int(parts[2])


def scaled_int(value: str, scale: int) -> int:
    fraction = Fraction(str(value)) * (10**scale)
    if fraction.denominator != 1:
        raise ValueError(f"Value {value!r} is not representable at scale 10^{scale}")
    return fraction.numerator


def reduced_rate(value: str) -> tuple[int, int]:
    fraction = Fraction(str(value))
    return fraction.numerator, fraction.denominator


def lean_rate(numerator: int, denominator: int) -> str:
    return f"{{ num := {numerator}, den := {denominator} }}"


def lean_date(parts: tuple[int, int, int]) -> str:
    year, month, day = parts
    return f"{{ year := {year}, month := {month}, day := {day} }}"


def lean_bool(value: object) -> str:
    return "true" if bool(value) else "false"


def lean_tax_kind(value: str) -> str:
    mapping = {"Ltcg": "TaxKind.Ltcg", "Stcg": "TaxKind.Stcg", "Slab": "TaxKind.Slab"}
    return mapping[value]


def lean_section_kind(value: str) -> str:
    valid = {
        "Sec111A15",
        "Sec111A20",
        "Sec112A10",
        "Sec112A12_5",
        "Sec50AA",
        "Sec112Debt12_5",
        "Sec112Debt20",
        "Slab",
    }
    if value not in valid:
        raise ValueError(f"Unknown tax section: {value!r}")
    return f"TaxSectionKind.{value}"


def rust_rate(numerator: int, denominator: int) -> str:
    return (
        "Rate {\n"
        f"            numerator: {numerator},\n"
        f"            denominator: {denominator},\n"
        "        }"
    )


def rust_date(parts: tuple[int, int, int]) -> str:
    year, month, day = parts
    return (
        "CivilDate {\n"
        f"            year: {year},\n"
        f"            month: {month},\n"
        f"            day: {day},\n"
        "        }"
    )


def rust_bool(value: object) -> str:
    return "true" if bool(value) else "false"


def rust_tax_kind(value: str) -> str:
    mapping = {"Ltcg": "TaxKind::Ltcg", "Stcg": "TaxKind::Stcg", "Slab": "TaxKind::Slab"}
    return mapping[value]


def rust_section_kind(value: str) -> str:
    lean_section_kind(value)
    return f"TaxSectionKind::{value}"


def rust_holding_kind(value: str) -> str:
    if value not in {"ShortTerm", "LongTerm"}:
        raise ValueError(f"Unknown holding kind: {value!r}")
    return f"HoldingKind::{value}"


def load_manifest(path: Path) -> dict:
    with path.open(encoding="utf-8") as handle:
        manifest = json.load(handle)
    if manifest.get("version") != 1:
        raise ValueError(f"Unsupported manifest version: {manifest.get('version')!r}")
    if not isinstance(manifest.get("scenarios"), list):
        raise ValueError("Manifest scenarios must be a list")
    return manifest


def load_fixture_item(source: dict) -> dict:
    source_path = Path(source["path"])
    if not source_path.is_absolute():
        source_path = REPO_ROOT / source_path
    with source_path.open(encoding="utf-8") as handle:
        fixture = json.load(handle)
    collection = fixture.get(source["collection"])
    if not isinstance(collection, list):
        raise ValueError(
            f"Fixture {source['path']} has no array collection {source['collection']!r}"
        )
    for item in collection:
        if item.get("id") == source["id"]:
            return item
    raise ValueError(
        f"Fixture {source['path']}::{source['collection']} has no item {source['id']!r}"
    )


def grandfathering_case(item: dict) -> dict:
    rate_num, rate_den = reduced_rate(item["expected_tax_rate"])
    return {
        "buy_date": parse_date(item["buy_date"]),
        "sell_date": parse_date(item["sell_date"]),
        "units": scaled_int(item["units"], 4),
        "buy_nav": scaled_int(item["buy_nav"], 4),
        "sell_nav": scaled_int(item["sell_nav"], 4),
        "fmv_nav": scaled_int(item["fmv_nav"], 4),
        "transfer_expenses": scaled_int(item["transfer_expenses"], 2),
        "is_bonus": bool(item["is_bonus"]),
        "expected_is_grandfathered": bool(item["expected_is_grandfathered"]),
        "expected_deemed_cost": scaled_int(item["expected_deemed_cost"], 2),
        "expected_gain": scaled_int(item["expected_gain"], 2),
        "expected_tax_kind": item["expected_tax_type"],
        "expected_section_kind": item["expected_section"],
        "expected_tax_rate": (rate_num, rate_den),
    }


def classification_case(item: dict) -> dict:
    slab_num, slab_den = reduced_rate(item["tax_slab"])
    rate_num, rate_den = reduced_rate(item["expected_tax_rate"])
    return {
        "is_equity": bool(item["is_equity"]),
        "buy_date": parse_date(item["buy_date"]),
        "sell_date": parse_date(item["sell_date"]),
        "tax_slab": (slab_num, slab_den),
        "expected_holding_kind": item["expected_holding_type"],
        "expected_tax_kind": item["expected_tax_type"],
        "expected_section_kind": item["expected_section"],
        "expected_tax_rate": (rate_num, rate_den),
        "expected_holding_days": int(item["expected_holding_days"]),
    }


def render_grandfathering_lean(case: dict) -> str:
    rates = case["expected_tax_rate"]
    return f"""theorem scenario_{case['symbol']} :
    certifyGrandfatheringCase
      {{ buyDate := {lean_date(case['buy_date'])}
        sellDate := {lean_date(case['sell_date'])}
        units := {case['units']}
        buyNav := {case['buy_nav']}
        sellNav := {case['sell_nav']}
        fmvNav := {case['fmv_nav']}
        transferExpenses := {case['transfer_expenses']}
        isBonus := {lean_bool(case['is_bonus'])}
        expectedIsGrandfathered := {lean_bool(case['expected_is_grandfathered'])}
        expectedDeemedCost := {case['expected_deemed_cost']}
        expectedGain := {case['expected_gain']}
        expectedTaxKind := {lean_tax_kind(case['expected_tax_kind'])}
        expectedSectionKind := {lean_section_kind(case['expected_section_kind'])}
        expectedTaxRate := {lean_rate(*rates)} }} = true := by decide
"""


def render_classification_lean(case: dict) -> str:
    return f"""theorem scenario_{case['symbol']} :
    certifyClassificationCase
      {{ isEquity := {lean_bool(case['is_equity'])}
        buyDate := {lean_date(case['buy_date'])}
        sellDate := {lean_date(case['sell_date'])}
        taxSlab := {lean_rate(*case['tax_slab'])}
        expectedHoldingKind := HoldingKind.{case['expected_holding_kind']}
        expectedTaxKind := {lean_tax_kind(case['expected_tax_kind'])}
        expectedSectionKind := {lean_section_kind(case['expected_section_kind'])}
        expectedTaxRate := {lean_rate(*case['expected_tax_rate'])}
        expectedHoldingDays := {case['expected_holding_days']} }} = true := by decide
"""


def render_grandfathering_rust(case: dict) -> str:
    return f"""#[kani::proof]
fn scenario_{case['symbol']}() {{
    portfolio_formal::scenarios::tax::check_grandfathering_case(
        {rust_date(case['buy_date'])},
        {rust_date(case['sell_date'])},
        {case['units']},
        {case['buy_nav']},
        {case['sell_nav']},
        {case['fmv_nav']},
        {case['transfer_expenses']},
        {rust_bool(case['is_bonus'])},
        {rust_bool(case['expected_is_grandfathered'])},
        {case['expected_deemed_cost']},
        {case['expected_gain']},
        {rust_tax_kind(case['expected_tax_kind'])},
        {rust_section_kind(case['expected_section_kind'])},
        {rust_rate(*case['expected_tax_rate'])},
    );
}}
"""


def render_classification_rust(case: dict) -> str:
    return f"""#[kani::proof]
fn scenario_{case['symbol']}() {{
    portfolio_formal::scenarios::tax::check_classification_case(
        {rust_bool(case['is_equity'])},
        {rust_date(case['buy_date'])},
        {rust_date(case['sell_date'])},
        {rust_rate(*case['tax_slab'])},
        {rust_holding_kind(case['expected_holding_kind'])},
        {rust_tax_kind(case['expected_tax_kind'])},
        {rust_section_kind(case['expected_section_kind'])},
        {rust_rate(*case['expected_tax_rate'])},
        {case['expected_holding_days']},
    );
}}
"""


def render_outputs(manifest: dict) -> dict[Path, str]:
    lean_sections: list[str] = []
    rust_sections: list[str] = []
    for scenario in manifest["scenarios"]:
        domain = scenario.get("domain")
        item = load_fixture_item(scenario["source"])
        symbol = sanitize(scenario["id"])
        if domain == "tax.grandfathering":
            case = grandfathering_case(item)
            case["symbol"] = symbol
            lean_sections.append(render_grandfathering_lean(case))
            rust_sections.append(render_grandfathering_rust(case))
        elif domain == "tax.classification":
            case = classification_case(item)
            case["symbol"] = symbol
            lean_sections.append(render_classification_lean(case))
            rust_sections.append(render_classification_rust(case))
        else:
            raise ValueError(f"Unsupported domain {domain!r} for scenario {scenario.get('id')!r}")

    lean_header = """-- GENERATED FILE - DO NOT EDIT
-- Generated by scripts/formal/generate_formal_cases.py from
-- backend-rs/formal/scenarios/manifest.json.

import PortfolioSpec.Tax.Classification
import PortfolioSpec.Tax.Grandfathering

namespace PortfolioSpec.Generated.Scenarios

open PortfolioSpec
open PortfolioSpec.Tax.Classification
open PortfolioSpec.Tax.Grandfathering

"""
    lean_footer = "\nend PortfolioSpec.Generated.Scenarios\n"
    lean_text = lean_header + "\n".join(lean_sections) + lean_footer

    rust_header = """// @generated
// GENERATED FILE - DO NOT EDIT
// Generated by scripts/formal/generate_formal_cases.py from
// backend-rs/formal/scenarios/manifest.json.

#![cfg(kani)]

use portfolio_exact::arithmetic::Rate;
use portfolio_exact::date::CivilDate;
use portfolio_exact::tax::{HoldingKind, TaxKind, TaxSectionKind};

"""
    rust_text = rust_header + "\n".join(rust_sections)
    return {LEAN_OUTPUT: lean_text, RUST_OUTPUT: rust_text}


def compare_with_committed(outputs: dict[Path, str]) -> list[str]:
    problems: list[str] = []
    with tempfile.TemporaryDirectory() as tmp:
        tmp_root = Path(tmp)
        for target, content in outputs.items():
            temp_file = tmp_root / target.name
            temp_file.write_text(content, encoding="utf-8")
            generated = temp_file.read_text(encoding="utf-8")
            if not target.exists():
                problems.append(f"Missing generated file: {target}")
                continue
            committed = target.read_text(encoding="utf-8")
            if generated != committed:
                diff = "".join(
                    difflib.unified_diff(
                        committed.splitlines(keepends=True),
                        generated.splitlines(keepends=True),
                        fromfile=str(target),
                        tofile=f"generated:{target.name}",
                    )
                )
                problems.append(f"Generated file drift: {target}\n{diff}")
    return problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", default=str(DEFAULT_MANIFEST))
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)

    manifest_path = Path(args.manifest)
    if not manifest_path.is_absolute():
        manifest_path = Path.cwd() / manifest_path
    try:
        manifest = load_manifest(manifest_path)
        outputs = render_outputs(manifest)
    except (OSError, ValueError, KeyError, json.JSONDecodeError) as error:
        print(f"formal generator error: {error}", file=sys.stderr)
        return 1

    if args.check:
        problems = compare_with_committed(outputs)
        if problems:
            for problem in problems:
                print(problem, file=sys.stderr)
            return 1
        print(f"formal generator check passed ({len(manifest['scenarios'])} scenarios)")
        return 0

    for target, content in outputs.items():
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(content, encoding="utf-8")
        print(f"wrote {target.relative_to(REPO_ROOT)}")
    print(f"generated {len(manifest['scenarios'])} scenarios")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
