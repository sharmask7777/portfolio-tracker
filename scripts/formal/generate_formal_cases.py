#!/usr/bin/env python3
"""Generate Lean certificates and Kani harnesses from the formal scenario manifest."""

from __future__ import annotations

import argparse
import difflib
import json
import re
import sys
import tempfile
from datetime import date as CalendarDate
from fractions import Fraction
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_MANIFEST = REPO_ROOT / "backend-rs" / "formal" / "scenarios" / "manifest.json"
LEAN_OUTPUT = REPO_ROOT / "backend-rs" / "formal" / "lean" / "PortfolioSpec" / "Generated" / "Scenarios.lean"
RUST_OUTPUT = REPO_ROOT / "backend-rs" / "crates" / "portfolio-formal" / "src" / "generated_scenarios.rs"
CATALOG_SOURCE = REPO_ROOT / "backend-rs" / "formal" / "data" / "sebi_top_equities.json"
RUST_CATALOG_OUTPUT = (
    REPO_ROOT / "backend-rs" / "crates" / "portfolio-core" / "src" / "xray" / "generated_catalog.rs"
)
LEAN_CATALOG_OUTPUT = (
    REPO_ROOT
    / "backend-rs"
    / "formal"
    / "lean"
    / "PortfolioSpec"
    / "Generated"
    / "SecurityCatalog.lean"
)
CATALOG_TIERS = {"large", "mid", "small", "other"}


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
    return f"""#[rustfmt::skip]
#[kani::proof]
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
    return f"""#[rustfmt::skip]
#[kani::proof]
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


def load_scenario_item(scenario: dict) -> dict:
    source = scenario.get("source")
    if not isinstance(source, dict):
        raise ValueError(f"Scenario {scenario.get('id')!r} missing source object")
    kind = source.get("kind")
    if kind == "fixture":
        return load_fixture_item(source)
    if kind == "rust_tests":
        fixture = source.get("fixture")
        if not isinstance(fixture, dict):
            raise ValueError(
                f"rust_tests scenario {scenario.get('id')!r} missing fixture locator"
            )
        return load_fixture_item(fixture)
    raise ValueError(f"Unsupported source kind {kind!r}")


def quarter_code(value: str) -> str:
    token = value.strip().split()[0].upper() if value.strip() else ""
    aliases = {
        "Q1": "Q1",
        "Q2A": "Q2A",
        "Q2B": "Q2B",
        "Q3": "Q3",
        "Q4": "Q4",
        "Q5": "Q5",
    }
    if token not in aliases:
        raise ValueError(f"Unknown advance-tax quarter: {value!r}")
    return aliases[token]


def lean_quarter(value: str) -> str:
    return f"AdvanceTaxQuarter.{quarter_code(value)}"


def rust_quarter(value: str) -> str:
    return f"AdvanceTaxQuarter::{quarter_code(value)}"


def lean_error_kind(value: str) -> str:
    mapping = {
        "ok": "ItrErrorKind.ok",
        "quarterly_mismatch": "ItrErrorKind.quarterlyMismatch",
        "exemption_exceeds_limit": "ItrErrorKind.exemptionExceedsLimit",
        "negative_exemption": "ItrErrorKind.negativeExemption",
        "negative_taxable_gain": "ItrErrorKind.negativeTaxableGain",
        "table_f_bucket_mismatch": "ItrErrorKind.tableFBucketMismatch",
        "table_f_tax_mismatch": "ItrErrorKind.tableFTaxMismatch",
    }
    if value not in mapping:
        raise ValueError(f"Unknown ITR error kind: {value!r}")
    return mapping[value]


def rust_error_kind(value: str) -> str:
    mapping = {
        "ok": "None",
        "quarterly_mismatch": "Some(ItrInvariantErrorKind::QuarterlyMismatch)",
        "exemption_exceeds_limit": "Some(ItrInvariantErrorKind::ExemptionExceedsLimit)",
        "negative_exemption": "Some(ItrInvariantErrorKind::NegativeExemption)",
        "negative_taxable_gain": "Some(ItrInvariantErrorKind::NegativeTaxableGain)",
        "table_f_bucket_mismatch": "Some(ItrInvariantErrorKind::TableFBucketMismatch)",
        "table_f_tax_mismatch": "Some(ItrInvariantErrorKind::TableFTaxMismatch)",
    }
    if value not in mapping:
        raise ValueError(f"Unknown ITR error kind: {value!r}")
    return mapping[value]


EXIT_CATEGORIES = {
    "Exempt",
    "Overnight",
    "Liquid",
    "Arbitrage",
    "ParagParikhFlexi",
    "Equity",
    "Debt",
}


def lean_exit_category(value: str) -> str:
    if value not in EXIT_CATEGORIES:
        raise ValueError(f"Unknown exit-load category: {value!r}")
    return f"ExitLoadCategory.{value}"


def rust_exit_category(value: str) -> str:
    if value not in EXIT_CATEGORIES:
        raise ValueError(f"Unknown exit-load category: {value!r}")
    return f"ExitLoadCategory::{value}"


def parse_optional_rate(value: object) -> tuple[int, int] | None:
    if value is None:
        return None
    return reduced_rate(str(value))


def parse_optional_nav(value: object) -> int | None:
    if value is None:
        return None
    return scaled_int(str(value), 4)


def lean_optional_rate(rate: tuple[int, int] | None) -> str:
    if rate is None:
        return "none"
    return f"some {lean_rate(*rate)}"


def rust_optional_rate(rate: tuple[int, int] | None) -> str:
    if rate is None:
        return "None"
    return f"Some({rust_rate(*rate)})"


def lean_optional_nav(value: int | None) -> str:
    if value is None:
        return "none"
    return f"some {value}"


def rust_optional_nav(value: int | None) -> str:
    if value is None:
        return "None"
    return f"Some({value})"


def lean_record(indent: int, fields: list[tuple[str, str]]) -> str:
    if not fields:
        return "{}"
    pad = " " * indent
    lines = [f"{{ {fields[0][0]} := {fields[0][1]}"]
    for name, value in fields[1:]:
        lines.append(f"{pad}  {name} := {value}")
    lines[-1] += " }"
    return "\n".join(lines)


def loss_set_off_case(item: dict) -> dict:
    return {
        "symbol": sanitize(item["id"]) if "symbol" in item else "",
        "realized_stcg": scaled_int(item["realized_stcg"], 2),
        "realized_ltcg": scaled_int(item["realized_ltcg"], 2),
        "realized_slab": scaled_int(item["realized_slab"], 2),
        "expected_taxable_stcg": scaled_int(item["expected_taxable_stcg"], 2),
        "expected_taxable_ltcg": scaled_int(item["expected_taxable_ltcg"], 2),
        "expected_taxable_slab": scaled_int(item["expected_taxable_slab"], 2),
        "check_fy_helpers": bool(item.get("check_fy_helpers", False)),
    }


def advance_tax_case(item: dict) -> dict:
    if "dates" in item:
        dates = [parse_date(value) for value in item["dates"]]
        expected = [quarter_code(value) for value in item["expected_quarters"]]
    else:
        dates = [parse_date(item["sell_date"])]
        expected = [quarter_code(item["expected_quarter"])]
    if len(dates) != len(expected):
        raise ValueError(f"Advance-tax case {item['id']!r} has mismatched checks")
    return {"checks": list(zip(dates, expected))}


def itr_invariant_check(item: dict) -> dict:
    financial_year = item["financial_year"]
    start_year = int(financial_year.split("-")[0])
    quarterly = [scaled_int(value, 2) for value in item["quarterly_gains"]]
    quarterly_sum = sum(quarterly)
    return {
        "financial_year_start": start_year,
        "quarterly_gain_sum": quarterly_sum,
        "net_realized": scaled_int(item["net_realized"], 2),
        "exempt_ltcg_112a": scaled_int(item["exempt_ltcg_112a"], 2),
        "eligible_ltcg_112a": (
            None
            if item.get("eligible_ltcg_112a") is None
            else scaled_int(item["eligible_ltcg_112a"], 2)
        ),
        "taxable_stcg": scaled_int(item["taxable_stcg"], 2),
        "taxable_ltcg": scaled_int(item["taxable_ltcg"], 2),
        "taxable_slab": scaled_int(item["taxable_slab"], 2),
        "realized_stcg": scaled_int(item["taxable_stcg"], 2),
        "realized_ltcg": scaled_int(item["taxable_ltcg"], 2),
        "realized_slab": scaled_int(item["taxable_slab"], 2),
        "expected_result": item["expected_result"],
        "expected_value": scaled_int(item["expected_value"], 2),
        "expected_related": scaled_int(item["expected_related"], 2),
    }


def itr_case(item: dict) -> dict:
    if "checks" in item:
        return {
            "kind": "invariant",
            "checks": [itr_invariant_check(check) for check in item["checks"]],
        }
    if item.get("kind") == "gain_report":
        grandfather_nav = parse_optional_nav(item.get("grandfather_nav"))
        return {
            "kind": "report_totals",
            "is_equity": bool(item["is_equity"]),
            "buy_date": parse_date(item["buy_date"]),
            "sell_date": parse_date(item["sell_date"]),
            "units": scaled_int(item["units"], 4),
            "buy_nav": scaled_int(item["buy_nav"], 4),
            "sell_nav": scaled_int(item["sell_nav"], 4),
            "tax_slab": reduced_rate(item["tax_slab"]),
            "grandfather_nav": grandfather_nav,
            "expected_gain": scaled_int(item["expected_gain"], 2),
            "expected_tax_before_cess": scaled_int(item["expected_tax_before_cess"], 2),
            "expected_cess": scaled_int(item["expected_cess"], 2),
            "expected_estimated_tax": scaled_int(item["expected_estimated_tax"], 2),
            "expected_tax_kind": item["expected_tax_kind"],
            "expected_section": item["expected_section"],
            "expected_rate": reduced_rate(item["expected_rate"]),
            "expected_quarter": quarter_code(item["expected_quarter"]),
            "expected_table_f_gain": scaled_int(item["expected_table_f_gain"], 2),
            "expected_table_f_tax": scaled_int(item["expected_table_f_tax"], 2),
            "expected_section_total_gain": scaled_int(
                item["expected_section_total_gain"], 2
            ),
            "expected_section_total_tax": scaled_int(item["expected_section_total_tax"], 2),
        }
    raise ValueError(f"Unsupported ITR fixture kind: {item.get('kind')!r}")


def sell_simulation_case(item: dict) -> dict:
    return {
        "is_equity": bool(item["is_equity"]),
        "buy_date": parse_date(item["buy_date"]),
        "sell_date": parse_date(item["sell_date"]),
        "units": scaled_int(item["units"], 4),
        "buy_nav": scaled_int(item["buy_nav"], 4),
        "sell_nav": scaled_int(item["sell_nav"], 4),
        "tax_slab": reduced_rate(item["tax_slab"]),
        "grandfather_nav": parse_optional_nav(item.get("grandfather_nav")),
        "exit_load_rate": reduced_rate(item["exit_load_rate"]),
        "expected_value": scaled_int(item["expected_value"], 2),
        "expected_exit_load": scaled_int(item["expected_exit_load"], 2),
        "expected_deemed_cost": scaled_int(item["expected_deemed_cost"], 2),
        "expected_gain": scaled_int(item["expected_gain"], 2),
        "expected_tax_before_cess": scaled_int(item["expected_tax_before_cess"], 2),
        "expected_cess": scaled_int(item["expected_cess"], 2),
        "expected_estimated_tax": scaled_int(item["expected_estimated_tax"], 2),
        "expected_tax_kind": item["expected_tax_kind"],
        "expected_section": item["expected_section"],
        "expected_rate": reduced_rate(item["expected_rate"]),
    }


def exit_load_checks(item: dict) -> list[dict]:
    checks = []
    for check in item["checks"]:
        checks.append(
            {
                "category": check["category"],
                "buy_date": parse_date(check["buy_date"]),
                "sell_date": parse_date(check["sell_date"]),
                "value": scaled_int(check["value"], 2),
                "override_rate": parse_optional_rate(check.get("override_rate")),
                "expected_load": scaled_int(check["expected_load"], 2),
            }
        )
    return checks


def harvest_case(item: dict) -> dict:
    return {
        "exemption_limit": scaled_int(item["exemption_limit"], 2),
        "realized_ltcg_fy": scaled_int(item["realized_ltcg_fy"], 2),
        "lot_gain": scaled_int(item["lot_gain"], 2),
        "expected_remaining_exemption": scaled_int(item["expected_remaining_exemption"], 2),
        "expected_harvestable_gain": scaled_int(item["expected_harvestable_gain"], 2),
        "elss_buy_date": parse_date(item["elss_buy_date"]),
        "elss_as_of": parse_date(item["elss_as_of"]),
        "expected_elss_expiry": parse_date(item["expected_elss_expiry"]),
        "expected_elss_locked": bool(item["expected_elss_locked"]),
        "pp_buy_date": parse_date(item["pp_buy_date"]),
        "pp_as_of": parse_date(item["pp_as_of"]),
        "expected_pp_exit_load_rate": reduced_rate(item["expected_pp_exit_load_rate"]),
        "tax_rate": reduced_rate(item["tax_rate"]),
        "expected_tax_savings": scaled_int(item["expected_tax_savings"], 2),
    }


def rules_case(item: dict) -> dict:
    kind = item.get("kind")
    if kind == "sell_simulation":
        return {"kind": "sell_simulation", "case": sell_simulation_case(item)}
    if kind == "exit_load":
        return {"kind": "exit_load", "checks": exit_load_checks(item)}
    if kind == "harvest":
        return {"kind": "harvest", "case": harvest_case(item)}
    if kind == "cii_table":
        return {
            "kind": "cii_table",
            "range_start": int(item["range_start"]),
            "range_count": int(item["range_count"]),
            "out_of_range_year": int(item["out_of_range_year"]),
            "expected_all_present": bool(item["expected_all_present"]),
            "expected_out_none": bool(item["expected_out_none"]),
        }
    raise ValueError(f"Unsupported rules fixture kind: {kind!r}")


def render_loss_set_off_lean(case: dict) -> str:
    record = lean_record(
        6,
        [
            ("realizedStcg", str(case["realized_stcg"])),
            ("realizedLtcg", str(case["realized_ltcg"])),
            ("realizedSlab", str(case["realized_slab"])),
            ("expectedTaxableStcg", str(case["expected_taxable_stcg"])),
            ("expectedTaxableLtcg", str(case["expected_taxable_ltcg"])),
            ("expectedTaxableSlab", str(case["expected_taxable_slab"])),
            ("checkFyHelpers", "true" if case["check_fy_helpers"] else "false"),
        ],
    )
    return f"""theorem scenario_{case['symbol']} :
    certifyLossSetOffCase
      {record} = true := by decide
"""


def render_loss_set_off_rust(case: dict) -> str:
    return f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{case['symbol']}() {{
    portfolio_formal::scenarios::tax_rules::check_loss_set_off_case(
        {case['realized_stcg']},
        {case['realized_ltcg']},
        {case['realized_slab']},
        {case['expected_taxable_stcg']},
        {case['expected_taxable_ltcg']},
        {case['expected_taxable_slab']},
        {"true" if case['check_fy_helpers'] else "false"},
    );
}}
"""


def render_advance_tax_lean(case: dict) -> str:
    rows = []
    for date, quarter in case["checks"]:
        rows.append(
            f"          {{ date := {lean_date(date)}, expectedQuarter := {lean_quarter(quarter)} }}"
        )
    body = ",\n".join(rows)
    record = f"{{ checks := [\n{body}\n        ] }}"
    return f"""theorem scenario_{case['symbol']} :
    certifyAdvanceTaxCase
      {record} = true := by decide
"""


def render_advance_tax_rust(case: dict) -> str:
    calls = []
    for date, quarter in case["checks"]:
        calls.append(
            "    portfolio_formal::scenarios::tax_rules::check_advance_tax_case(\n"
            f"        {rust_date(date)},\n"
            f"        {rust_quarter(quarter)},\n"
            "    );"
        )
    return f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{case['symbol']}() {{
{chr(10).join(calls)}
}}
"""


def render_itr_lean(case: dict) -> str:
    if case["kind"] == "invariant":
        rows = []
        for check in case["checks"]:
            fields = [
                ("financialYearStart", str(check["financial_year_start"])),
                ("quarterlyGainSum", str(check["quarterly_gain_sum"])),
                ("netRealized", str(check["net_realized"])),
                ("exemptLtcg112a", str(check["exempt_ltcg_112a"])),
                (
                    "eligibleLtcg112a",
                    "none"
                    if check["eligible_ltcg_112a"] is None
                    else f"some {check['eligible_ltcg_112a']}",
                ),
                ("taxableStcg", str(check["taxable_stcg"])),
                ("taxableLtcg", str(check["taxable_ltcg"])),
                ("taxableSlab", str(check["taxable_slab"])),
                ("realizedStcg", str(check["realized_stcg"])),
                ("realizedLtcg", str(check["realized_ltcg"])),
                ("realizedSlab", str(check["realized_slab"])),
                ("expectedError", lean_error_kind(check["expected_result"])),
                ("expectedValue", str(check["expected_value"])),
                ("expectedRelated", str(check["expected_related"])),
            ]
            rendered = ", ".join(f"{name} := {value}" for name, value in fields)
            rows.append(f"          {{ {rendered} }}")
        body = ",\n".join(rows)
        return f"""theorem scenario_{case['symbol']} :
    certifyItrCase
      (ItrCase.invariant [
{body}
      ]) = true := by decide
"""
    record = lean_record(
        8,
        [
            ("isEquity", lean_bool(case["is_equity"])),
            ("buyDate", lean_date(case["buy_date"])),
            ("sellDate", lean_date(case["sell_date"])),
            ("units", str(case["units"])),
            ("buyNav", str(case["buy_nav"])),
            ("sellNav", str(case["sell_nav"])),
            ("taxSlab", lean_rate(*case["tax_slab"])),
            ("grandfatherNav", lean_optional_nav(case["grandfather_nav"])),
            ("expectedGain", str(case["expected_gain"])),
            ("expectedTaxBeforeCess", str(case["expected_tax_before_cess"])),
            ("expectedCess", str(case["expected_cess"])),
            ("expectedEstimatedTax", str(case["expected_estimated_tax"])),
            ("expectedTaxKind", lean_tax_kind(case["expected_tax_kind"])),
            ("expectedSection", lean_section_kind(case["expected_section"])),
            ("expectedRate", lean_rate(*case["expected_rate"])),
            (
                "expectedQuarter",
                f"AdvanceTaxQuarter.{case['expected_quarter']}",
            ),
            ("expectedTableFGain", str(case["expected_table_f_gain"])),
            ("expectedTableFTax", str(case["expected_table_f_tax"])),
            (
                "expectedSectionTotalGain",
                str(case["expected_section_total_gain"]),
            ),
            (
                "expectedSectionTotalTax",
                str(case["expected_section_total_tax"]),
            ),
        ],
    )
    return f"""theorem scenario_{case['symbol']} :
    certifyItrCase
      (ItrCase.reportTotals
        {record}) = true := by decide
"""


def render_itr_rust(case: dict) -> str:
    if case["kind"] == "invariant":
        calls = []
        for check in case["checks"]:
            input_fields = [
                ("financial_year_start", str(check["financial_year_start"])),
                ("quarterly_gain_sum", str(check["quarterly_gain_sum"])),
                ("net_realized", str(check["net_realized"])),
                ("exempt_ltcg_112a", str(check["exempt_ltcg_112a"])),
                (
                    "eligible_ltcg_112a",
                    "None"
                    if check["eligible_ltcg_112a"] is None
                    else f"Some({check['eligible_ltcg_112a']})",
                ),
                ("taxable_stcg", str(check["taxable_stcg"])),
                ("taxable_ltcg", str(check["taxable_ltcg"])),
                ("taxable_slab", str(check["taxable_slab"])),
                ("realized_stcg", str(check["realized_stcg"])),
                ("realized_ltcg", str(check["realized_ltcg"])),
                ("realized_slab", str(check["realized_slab"])),
            ]
            input_body = "\n".join(
                f"                {name}: {value}," for name, value in input_fields
            )
            calls.append(
                "    portfolio_formal::scenarios::tax_rules::check_itr_case(\n"
                "        ItrFormalCase::Invariant {\n"
                "            input: ItrInvariantInput {\n"
                f"{input_body}\n"
                "            },\n"
                f"            expected_error: {rust_error_kind(check['expected_result'])},\n"
                f"            expected_value: {check['expected_value']},\n"
                f"            expected_related: {check['expected_related']},\n"
                "        },\n"
                "    );"
            )
        return f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{case['symbol']}() {{
{chr(10).join(calls)}
}}
"""
    fields = [
        ("is_equity", rust_bool(case["is_equity"])),
        ("buy_date", rust_date(case["buy_date"])),
        ("sell_date", rust_date(case["sell_date"])),
        ("units", str(case["units"])),
        ("buy_nav", str(case["buy_nav"])),
        ("sell_nav", str(case["sell_nav"])),
        ("tax_slab", rust_rate(*case["tax_slab"])),
        ("grandfather_nav", rust_optional_nav(case["grandfather_nav"])),
        ("expected_gain", str(case["expected_gain"])),
        ("expected_tax_before_cess", str(case["expected_tax_before_cess"])),
        ("expected_cess", str(case["expected_cess"])),
        ("expected_estimated_tax", str(case["expected_estimated_tax"])),
        ("expected_tax_kind", rust_tax_kind(case["expected_tax_kind"])),
        ("expected_section", rust_section_kind(case["expected_section"])),
        ("expected_rate", rust_rate(*case["expected_rate"])),
        ("expected_quarter", rust_quarter(case["expected_quarter"])),
        ("expected_table_f_gain", str(case["expected_table_f_gain"])),
        ("expected_table_f_tax", str(case["expected_table_f_tax"])),
        ("expected_section_total_gain", str(case["expected_section_total_gain"])),
        ("expected_section_total_tax", str(case["expected_section_total_tax"])),
    ]
    body = "\n".join(f"            {name}: {value}," for name, value in fields)
    return f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{case['symbol']}() {{
    portfolio_formal::scenarios::tax_rules::check_itr_case(
        ItrFormalCase::ReportTotals(ReportTotalsInput {{
{body}
        }}),
    );
}}
"""


def render_rules_lean(case: dict) -> str:
    kind = case["kind"]
    if kind == "sell_simulation":
        sim = case["case"]
        record = lean_record(
            8,
            [
                ("isEquity", lean_bool(sim["is_equity"])),
                ("buyDate", lean_date(sim["buy_date"])),
                ("sellDate", lean_date(sim["sell_date"])),
                ("units", str(sim["units"])),
                ("buyNav", str(sim["buy_nav"])),
                ("sellNav", str(sim["sell_nav"])),
                ("taxSlab", lean_rate(*sim["tax_slab"])),
                ("grandfatherNav", lean_optional_nav(sim["grandfather_nav"])),
                ("exitLoadRate", lean_rate(*sim["exit_load_rate"])),
                ("expectedValue", str(sim["expected_value"])),
                ("expectedExitLoad", str(sim["expected_exit_load"])),
                ("expectedDeemedCost", str(sim["expected_deemed_cost"])),
                ("expectedGain", str(sim["expected_gain"])),
                ("expectedTaxBeforeCess", str(sim["expected_tax_before_cess"])),
                ("expectedCess", str(sim["expected_cess"])),
                ("expectedEstimatedTax", str(sim["expected_estimated_tax"])),
                ("expectedTaxKind", lean_tax_kind(sim["expected_tax_kind"])),
                ("expectedSection", lean_section_kind(sim["expected_section"])),
                ("expectedRate", lean_rate(*sim["expected_rate"])),
            ],
        )
        return f"""theorem scenario_{case['symbol']} :
    certifyRulesCase
      (RulesCase.sellSimulation
        {record}) = true := by decide
"""
    if kind == "exit_load":
        rows = []
        for check in case["checks"]:
            fields = [
                ("category", lean_exit_category(check["category"])),
                ("buyDate", lean_date(check["buy_date"])),
                ("sellDate", lean_date(check["sell_date"])),
                ("value", str(check["value"])),
                ("overrideRate", lean_optional_rate(check["override_rate"])),
                ("expectedLoad", str(check["expected_load"])),
            ]
            rendered = ", ".join(f"{name} := {value}" for name, value in fields)
            rows.append(f"          {{ {rendered} }}")
        body = ",\n".join(rows)
        return f"""theorem scenario_{case['symbol']} :
    certifyRulesCase
      (RulesCase.exitLoad [
{body}
      ]) = true := by decide
"""
    if kind == "harvest":
        h = case["case"]
        record = lean_record(
            8,
            [
                ("exemptionLimit", str(h["exemption_limit"])),
                ("realizedLtcgFy", str(h["realized_ltcg_fy"])),
                ("lotGain", str(h["lot_gain"])),
                (
                    "expectedRemainingExemption",
                    str(h["expected_remaining_exemption"]),
                ),
                ("expectedHarvestableGain", str(h["expected_harvestable_gain"])),
                ("elssBuyDate", lean_date(h["elss_buy_date"])),
                ("elssAsOf", lean_date(h["elss_as_of"])),
                ("expectedElssExpiry", lean_date(h["expected_elss_expiry"])),
                ("expectedElssLocked", lean_bool(h["expected_elss_locked"])),
                ("ppBuyDate", lean_date(h["pp_buy_date"])),
                ("ppAsOf", lean_date(h["pp_as_of"])),
                (
                    "expectedPpExitLoadRate",
                    lean_rate(*h["expected_pp_exit_load_rate"]),
                ),
                ("taxRate", lean_rate(*h["tax_rate"])),
                ("expectedTaxSavings", str(h["expected_tax_savings"])),
            ],
        )
        return f"""theorem scenario_{case['symbol']} :
    certifyRulesCase
      (RulesCase.harvest
        {record}) = true := by decide
"""
    if kind == "cii_table":
        return f"""theorem scenario_{case['symbol']} :
    certifyRulesCase
      (RulesCase.ciiTable {{
        rangeStart := {case['range_start']}, rangeCount := {case['range_count']},
        outOfRangeYear := {case['out_of_range_year']},
        expectedAllPresent := {lean_bool(case['expected_all_present'])},
        expectedOutNone := {lean_bool(case['expected_out_none'])} }}) = true := by decide
"""
    raise ValueError(f"Unsupported rules case kind {kind!r}")


def render_rules_rust(case: dict) -> str:
    kind = case["kind"]
    if kind == "sell_simulation":
        sim = case["case"]
        fields = [
            ("is_equity", rust_bool(sim["is_equity"])),
            ("buy_date", rust_date(sim["buy_date"])),
            ("sell_date", rust_date(sim["sell_date"])),
            ("units", str(sim["units"])),
            ("buy_nav", str(sim["buy_nav"])),
            ("sell_nav", str(sim["sell_nav"])),
            ("tax_slab", rust_rate(*sim["tax_slab"])),
            ("grandfather_nav", rust_optional_nav(sim["grandfather_nav"])),
            ("exit_load_rate", rust_rate(*sim["exit_load_rate"])),
            ("expected_value", str(sim["expected_value"])),
            ("expected_exit_load", str(sim["expected_exit_load"])),
            ("expected_deemed_cost", str(sim["expected_deemed_cost"])),
            ("expected_gain", str(sim["expected_gain"])),
            ("expected_tax_before_cess", str(sim["expected_tax_before_cess"])),
            ("expected_cess", str(sim["expected_cess"])),
            ("expected_estimated_tax", str(sim["expected_estimated_tax"])),
            ("expected_tax_kind", rust_tax_kind(sim["expected_tax_kind"])),
            ("expected_section", rust_section_kind(sim["expected_section"])),
            ("expected_rate", rust_rate(*sim["expected_rate"])),
        ]
        body = "\n".join(f"            {name}: {value}," for name, value in fields)
        harness = f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{case['symbol']}() {{
    portfolio_formal::scenarios::tax_rules::check_rules_case(
        RulesFormalCase::SellSimulation(SellSimulationCase {{
{body}
        }}),
    );
}}
"""
    elif kind == "exit_load":
        calls = []
        for check in case["checks"]:
            fields = [
                ("category", rust_exit_category(check["category"])),
                ("buy_date", rust_date(check["buy_date"])),
                ("sell_date", rust_date(check["sell_date"])),
                ("value", str(check["value"])),
                ("override_rate", rust_optional_rate(check["override_rate"])),
                ("expected_load", str(check["expected_load"])),
            ]
            body = "\n".join(f"                {name}: {value}," for name, value in fields)
            calls.append(
                "    portfolio_formal::scenarios::tax_rules::check_rules_case(\n"
                "        RulesFormalCase::ExitLoad(ExitLoadCheck {\n"
                f"{body}\n"
                "        }),\n"
                "    );"
            )
        harness = f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{case['symbol']}() {{
{chr(10).join(calls)}
}}
"""
    elif kind == "harvest":
        h = case["case"]
        fields = [
            ("exemption_limit", str(h["exemption_limit"])),
            ("realized_ltcg_fy", str(h["realized_ltcg_fy"])),
            ("lot_gain", str(h["lot_gain"])),
            (
                "expected_remaining_exemption",
                str(h["expected_remaining_exemption"]),
            ),
            ("expected_harvestable_gain", str(h["expected_harvestable_gain"])),
            ("elss_buy_date", rust_date(h["elss_buy_date"])),
            ("elss_as_of", rust_date(h["elss_as_of"])),
            ("expected_elss_expiry", rust_date(h["expected_elss_expiry"])),
            ("expected_elss_locked", rust_bool(h["expected_elss_locked"])),
            ("pp_buy_date", rust_date(h["pp_buy_date"])),
            ("pp_as_of", rust_date(h["pp_as_of"])),
            ("expected_pp_exit_load_rate", rust_rate(*h["expected_pp_exit_load_rate"])),
            ("tax_rate", rust_rate(*h["tax_rate"])),
            ("expected_tax_savings", str(h["expected_tax_savings"])),
        ]
        body = "\n".join(f"            {name}: {value}," for name, value in fields)
        harness = f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{case['symbol']}() {{
    portfolio_formal::scenarios::tax_rules::check_rules_case(
        RulesFormalCase::Harvest(HarvestCase {{
{body}
        }}),
    );
}}
"""
    elif kind == "cii_table":
        harness = f"""#[rustfmt::skip]
#[kani::proof]
#[kani::unwind(40)]
fn scenario_{case['symbol']}() {{
    portfolio_formal::scenarios::tax_rules::check_rules_case(
        RulesFormalCase::CiiTable(CiiTableCase {{
            range_start: {case['range_start']},
            range_count: {case['range_count']},
            out_of_range_year: {case['out_of_range_year']},
            expected_all_present: {"true" if case['expected_all_present'] else "false"},
            expected_out_none: {"true" if case['expected_out_none'] else "false"},
        }}),
    );
}}
"""
    else:
        raise ValueError(f"Unsupported rules case kind {kind!r}")
    return harness



HOLDINGS_ADDITION_TYPES = {
    "Purchase",
    "PurchaseSip",
    "Buy",
    "SwitchIn",
    "DividendReinvestment",
}
HOLDINGS_REDEMPTION_TYPES = {"Redemption", "Sell", "SwitchOut"}


def holdings_tx_kind(tx: dict) -> str:
    tx_type = tx["tx_type"]
    units = Fraction(str(tx["units"]))
    amount = Fraction(str(tx["amount"]))
    if tx_type == "Reversal":
        if units < 0 or amount < 0:
            return "PurchaseReversal"
        return "RedemptionReversal"
    if tx_type in HOLDINGS_ADDITION_TYPES:
        return "NegativeAddition" if units < 0 else "Addition"
    if tx_type in HOLDINGS_REDEMPTION_TYPES:
        return "Redemption"
    if tx_type in {"Other", "StampDuty"}:
        return "Auxiliary"
    if tx_type == "DividendPayout":
        return "DividendPayout"
    raise ValueError(f"Unsupported holdings transaction type: {tx_type!r}")


def holdings_transaction(tx: dict) -> dict:
    return {
        "date": parse_date(tx["date"]),
        "kind": holdings_tx_kind(tx),
        "units": scaled_int(tx["units"], 4),
        "amount": scaled_int(tx["amount"], 2),
        "nav": scaled_int(tx["nav"], 4),
        "balance": scaled_int(tx["balance"], 4),
    }


def holdings_case_fields(item: dict) -> dict:
    return {
        "transactions": [holdings_transaction(tx) for tx in item["transactions"]],
        "expected_lot_count": int(item["expected_lot_count"]),
        "expected_depletion_count": int(item["expected_depletion_count"]),
        "expected_remaining_units": scaled_int(item["expected_remaining_units"], 4),
        "expected_depleted_units": scaled_int(item["expected_depleted_units"], 4),
        "expected_cost_basis": scaled_int(item["expected_cost_basis"], 2),
        "expected_proceeds": scaled_int(item["expected_proceeds"], 2),
        "expected_realized_gain": scaled_int(item["expected_realized_gain"], 2),
        "expected_latest_units": scaled_int(item["expected_latest_units"], 4),
    }


def holdings_case(item: dict) -> dict:
    case = holdings_case_fields(item)
    case["additional_cases"] = [
        holdings_case_fields(extra) for extra in item.get("additional_cases", [])
    ]
    return case


def lean_fifo_kind(kind: str) -> str:
    return kind[0].lower() + kind[1:]


def render_holdings_lean_record(case: dict, indent: int) -> str:
    pad = " " * indent
    tx_parts = []
    for tx in case["transactions"]:
        tx_parts.append(
            f"{pad}    {{ date := {lean_date(tx['date'])}\n"
            f"{pad}      kind := KernelTxKind.{lean_fifo_kind(tx['kind'])}\n"
            f"{pad}      units := {tx['units']}\n"
            f"{pad}      amount := {tx['amount']}\n"
            f"{pad}      nav := {tx['nav']}\n"
            f"{pad}      balance := {tx['balance']} }}"
        )
    tx_block = "[\n" + ",\n".join(tx_parts) + f"\n{pad}  ]"
    return (
        f"{{ transactions := {tx_block}\n"
        f"{pad}  expectedLotCount := {case['expected_lot_count']}\n"
        f"{pad}  expectedDepletionCount := {case['expected_depletion_count']}\n"
        f"{pad}  expectedRemainingUnits := {case['expected_remaining_units']}\n"
        f"{pad}  expectedDepletedUnits := {case['expected_depleted_units']}\n"
        f"{pad}  expectedCostBasis := {case['expected_cost_basis']}\n"
        f"{pad}  expectedProceeds := {case['expected_proceeds']}\n"
        f"{pad}  expectedRealizedGain := {case['expected_realized_gain']}\n"
        f"{pad}  expectedLatestUnits := {case['expected_latest_units']} }}"
    )


def render_holdings_lean(case: dict) -> str:
    cases = [case, *case.get("additional_cases", [])]
    certificates = []
    for item in cases:
        record = render_holdings_lean_record(item, 6)
        certificates.append(f"certifyFifoCase\n      {record}")
    joined = " &&\n    ".join(certificates)
    return f"""theorem scenario_{case['symbol']} :
    {joined} = true := by decide
"""


def render_holdings_rust_transaction(tx: dict) -> str:
    year, month, day = tx["date"]
    return (
        "KernelTransaction {\n"
        f"            date: CivilDate {{ year: {year}, month: {month}, day: {day} }},\n"
        f"            kind: KernelTxKind::{tx['kind']},\n"
        f"            units: {tx['units']},\n"
        f"            amount: {tx['amount']},\n"
        f"            nav: {tx['nav']},\n"
        f"            balance: {tx['balance']},\n"
        "        }"
    )


def render_holdings_rust_call(case: dict) -> str:
    transactions = ",\n".join(
        f"        {render_holdings_rust_transaction(tx)}"
        for tx in case["transactions"]
    )
    return f"""    {{
        let transactions = [
{transactions}
        ];
        portfolio_formal::scenarios::holdings::check_holdings_case(
            &transactions,
            {case['expected_lot_count']},
            {case['expected_depletion_count']},
            {case['expected_remaining_units']},
            {case['expected_depleted_units']},
            {case['expected_cost_basis']},
            {case['expected_proceeds']},
            {case['expected_realized_gain']},
            {case['expected_latest_units']},
        );
    }}"""


def render_holdings_rust(case: dict) -> str:
    cases = [case, *case.get("additional_cases", [])]
    calls = "\n".join(render_holdings_rust_call(item) for item in cases)
    return f"""#[rustfmt::skip]
#[kani::proof]
#[kani::unwind(24)]
fn scenario_{case['symbol']}() {{
{calls}
}}
"""


CASH_FLOW_DIRECTION_BY_TX_TYPE = {
    "Purchase": "outflow",
    "PurchaseSip": "outflow",
    "Buy": "outflow",
    "SwitchIn": "outflow",
    "StampDuty": "outflow",
    "Other": "outflow",
    "Redemption": "inflow",
    "Sell": "inflow",
    "SwitchOut": "inflow",
    "DividendPayout": "inflow",
    "Reversal": "inflow",
    "DividendReinvestment": "dividend_reinvestment",
}

LEAN_XIRR_DECISION = {
    "absolute_return": "XirrGuardDecision.absoluteReturn",
    "annualized": "XirrGuardDecision.annualized",
    "invalid": "XirrGuardDecision.invalid",
}

RUST_XIRR_DECISION = {
    "absolute_return": "portfolio_exact::performance::XirrGuardDecision::AbsoluteReturn",
    "annualized": "portfolio_exact::performance::XirrGuardDecision::Annualized",
    "invalid": "portfolio_exact::performance::XirrGuardDecision::InvalidFlowDirections",
}

LEAN_CASH_FLOW_DIRECTION = {
    "outflow": "CashFlowDirection.outflow",
    "inflow": "CashFlowDirection.inflow",
    "dividend_reinvestment": "CashFlowDirection.dividendReinvestment",
}

RUST_CASH_FLOW_DIRECTION = {
    "outflow": "portfolio_exact::performance::CashFlowDirection::Outflow",
    "inflow": "portfolio_exact::performance::CashFlowDirection::Inflow",
    "dividend_reinvestment": "portfolio_exact::performance::CashFlowDirection::DividendReinvestment",
}


def cash_flow_direction(tx_type: str) -> str:
    if tx_type not in CASH_FLOW_DIRECTION_BY_TX_TYPE:
        raise ValueError(f"Unsupported performance transaction type: {tx_type!r}")
    return CASH_FLOW_DIRECTION_BY_TX_TYPE[tx_type]


def lean_optional_int(value: int | None) -> str:
    if value is None:
        return "none"
    return f"some ({value})"


def rust_optional_int(value: int | None) -> str:
    if value is None:
        return "None"
    return f"Some({value})"


def rust_rate_inline(rate: tuple[int, int]) -> str:
    numerator, denominator = rate
    return f"Rate {{ numerator: {numerator}, denominator: {denominator} }}"


def rust_optional_rate_inline(rate: tuple[int, int] | None) -> str:
    if rate is None:
        return "None"
    return f"Some({rust_rate_inline(rate)})"


def rust_optional_f64(value: Fraction | None) -> str:
    if value is None:
        return "None"
    return f"Some({float(value)!r})"


def rust_date_inline(parts: tuple[int, int, int]) -> str:
    year, month, day = parts
    return f"CivilDate {{ year: {year}, month: {month}, day: {day} }}"


def performance_transaction(tx: dict) -> dict:
    tx_type = tx["tx_type"]
    return {
        "date": parse_date(tx["date"]),
        "kind": holdings_tx_kind(tx),
        "direction": cash_flow_direction(tx_type),
        "units": scaled_int(tx["units"], 4),
        "amount": scaled_int(tx["amount"], 2),
        "nav": scaled_int(tx["nav"], 4),
        "balance": scaled_int(tx["balance"], 4),
    }


def performance_flows(flows: list[dict]) -> list[dict]:
    parsed = []
    for flow in flows:
        amount = scaled_int(flow["amount"], 2)
        parsed.append({"date": parse_date(flow["date"]), "amount": amount})
    return [flow for flow in parsed if flow["amount"] != 0]


def date_diff_days(start: tuple[int, int, int], finish: tuple[int, int, int]) -> int:
    return (CalendarDate(*finish) - CalendarDate(*start)).days


def optional_fraction(value: object) -> Fraction | None:
    if value is None:
        return None
    return Fraction(str(value))


def xirr_guard_check(item: dict) -> dict:
    flows = performance_flows(item.get("flows", []))
    if not flows:
        raise ValueError(f"XIRR guard fixture {item.get('id')!r} has no non-zero flows")
    dates = sorted(flow["date"] for flow in flows)
    total_invested = sum(-flow["amount"] for flow in flows if flow["amount"] < 0)
    total_redeemed = sum(flow["amount"] for flow in flows if flow["amount"] > 0)
    expected_ratio = optional_fraction(item.get("expected_absolute_return"))
    expected_min = optional_fraction(item.get("expected_min_rate"))
    expected_max = optional_fraction(item.get("expected_max_rate"))
    return {
        "holding_days": date_diff_days(dates[0], dates[-1]),
        "total_invested": total_invested,
        "total_redeemed": total_redeemed,
        "expected_decision": item["expected_decision"],
        "expected_ratio": expected_ratio,
        "expected_min_rate": expected_min,
        "expected_max_rate": expected_max,
    }


def performance_metrics_case(item: dict) -> dict:
    transactions = [performance_transaction(tx) for tx in item["transactions"]]
    as_of_date = parse_date(item["as_of_date"])
    expected_current = scaled_int(item["expected_current_value"], 2)
    transaction_dates = [tx["date"] for tx in transactions]
    first_date = min(transaction_dates)
    last_date = max(transaction_dates)
    if expected_current > 0 and as_of_date > last_date:
        last_date = as_of_date
    expected_holding_days = int(item["expected_holding_days"])
    computed_days = date_diff_days(first_date, last_date)
    if computed_days != expected_holding_days:
        raise ValueError(
            f"Performance fixture {item.get('id')!r} holding days mismatch: "
            f"computed {computed_days}, expected {expected_holding_days}"
        )

    total_invested = 0
    total_redeemed = 0
    for tx in transactions:
        if tx["direction"] == "dividend_reinvestment":
            continue
        if tx["direction"] == "outflow":
            total_invested += abs(tx["amount"])
        else:
            total_redeemed += abs(tx["amount"])
    if expected_current > 0:
        total_redeemed += expected_current

    expected_absolute_return = optional_fraction(item["expected_absolute_return"])
    if expected_absolute_return is None:
        raise ValueError(f"Missing expected absolute return for {item.get('id')!r}")
    expected_post_tax_return = optional_fraction(
        item.get("expected_post_tax_absolute_return")
    )
    tax_slab = (
        reduced_rate(item["tax_slab"]) if item.get("tax_slab") is not None else None
    )
    expected_estimated_tax = (
        scaled_int(item["expected_estimated_tax"], 2)
        if item.get("expected_estimated_tax") is not None
        else None
    )
    expected_post_tax_value = (
        scaled_int(item["expected_post_tax_value"], 2)
        if item.get("expected_post_tax_value") is not None
        else None
    )
    return {
        "transactions": transactions,
        "as_of_date": as_of_date,
        "current_nav": scaled_int(item["current_nav"], 4),
        "units_override": (
            scaled_int(item["units_override"], 4)
            if item.get("units_override") is not None
            else None
        ),
        "tax_slab": tax_slab,
        "is_equity": bool(item.get("is_equity", False)),
        "active_units": scaled_int(item["active_units"], 4),
        "purchase_nav": scaled_int(item["purchase_nav"], 4),
        "expected_invested": scaled_int(item["expected_invested_amount"], 2),
        "expected_current": expected_current,
        "expected_total_gain": scaled_int(item["expected_total_gain"], 2),
        "expected_absolute_return": (
            expected_absolute_return.numerator,
            expected_absolute_return.denominator,
        ),
        "expected_decision": item["expected_decision"],
        "expected_holding_days": expected_holding_days,
        "first_date": first_date,
        "last_date": last_date,
        "total_invested": total_invested,
        "total_redeemed": total_redeemed,
        "expected_estimated_tax": expected_estimated_tax,
        "expected_post_tax_value": expected_post_tax_value,
        "expected_post_tax_return": (
            (
                expected_post_tax_return.numerator,
                expected_post_tax_return.denominator,
            )
            if expected_post_tax_return is not None
            else (None, None)
        ),
    }


def performance_cash_flow_case(item: dict) -> dict:
    transaction = item["transaction"]
    return {
        "amount": scaled_int(transaction["amount"], 2),
        "direction": cash_flow_direction(transaction["tx_type"]),
        "expected_cash_flow": scaled_int(item["expected_cash_flow"], 2),
    }


def performance_drag_case(item: dict) -> dict:
    def optional_rate(key: str) -> tuple[int, int] | None:
        value = item.get(key)
        if value is None:
            return None
        return reduced_rate(value)

    def optional_scaled6(key: str) -> int | None:
        value = item.get(key)
        if value is None:
            return None
        return scaled_int(value, 6)

    return {
        "nominal_xirr": optional_rate("nominal_xirr"),
        "post_tax_xirr": optional_rate("post_tax_xirr"),
        "debt_tax": scaled_int(item["debt_tax"], 2),
        "equity_tax": scaled_int(item["equity_tax"], 2),
        "cess_and_other_tax": scaled_int(item["cess_and_other_tax"], 2),
        "cpi_inflation_rate": reduced_rate(item["cpi_inflation_rate"]),
        "risk_free_nominal_rate": optional_rate("risk_free_nominal_rate"),
        "tax_slab": reduced_rate(item["tax_slab"]),
        "expected_real_post_tax_xirr": optional_scaled6(
            "expected_real_post_tax_xirr"
        ),
        "expected_debt_drag": scaled_int(item["expected_debt_drag"], 6),
        "expected_equity_drag": scaled_int(item["expected_equity_drag"], 6),
        "expected_cess_and_other_drag": scaled_int(
            item["expected_cess_and_other_drag"], 6
        ),
        "expected_inflation_drag": scaled_int(item["expected_inflation_drag"], 6),
        "expected_total_tax_drag": scaled_int(item["expected_total_tax_drag"], 6),
        "expected_total_overall_drag": scaled_int(
            item["expected_total_overall_drag"], 6
        ),
        "expected_benchmark_spread": optional_scaled6("expected_benchmark_spread"),
    }


def performance_case(item: dict) -> tuple[str, object]:
    kind = item.get("kind")
    if kind == "metrics":
        return ("metrics", performance_metrics_case(item))
    if kind == "xirr_guard":
        return ("xirr_guard", [xirr_guard_check(item)])
    if kind == "xirr_degenerate":
        return ("xirr_guard", [xirr_guard_check(check) for check in item["checks"]])
    if kind == "cash_flow":
        return ("cash_flow", performance_cash_flow_case(item))
    if kind == "drag":
        return ("drag", performance_drag_case(item))
    raise ValueError(f"Unsupported performance fixture kind: {kind!r}")


def render_performance_metrics_lean(symbol: str, case: dict) -> str:
    post_num, post_den = case["expected_post_tax_return"]
    return f"""theorem scenario_{symbol} :
    certifyPerformanceCase
      (PerformanceCase.metrics
        {{ activeUnits := {case['active_units']}
          purchaseNav := {case['purchase_nav']}
          currentNav := {case['current_nav']}
          firstDate := {lean_date(case['first_date'])}
          lastDate := {lean_date(case['last_date'])}
          totalInvested := {case['total_invested']}
          totalRedeemed := {case['total_redeemed']}
          expectedInvested := {case['expected_invested']}
          expectedCurrent := {case['expected_current']}
          expectedTotalGain := {case['expected_total_gain']}
          expectedAbsoluteReturnNum := {case['expected_absolute_return'][0]}
          expectedAbsoluteReturnDen := {case['expected_absolute_return'][1]}
          expectedDecision := {LEAN_XIRR_DECISION[case['expected_decision']]}
          expectedHoldingDays := {case['expected_holding_days']}
          taxSlab := {lean_optional_rate(case['tax_slab'])}
          isEquity := {lean_bool(case['is_equity'])}
          expectedEstimatedTax := {lean_optional_int(case['expected_estimated_tax'])}
          expectedPostTaxValue := {lean_optional_int(case['expected_post_tax_value'])}
          expectedPostTaxReturnNum := {lean_optional_int(post_num)}
          expectedPostTaxReturnDen := {lean_optional_int(post_den)} }}) = true := by decide
"""


def render_performance_drag_lean(symbol: str, case: dict) -> str:
    return f"""theorem scenario_{symbol} :
    certifyPerformanceCase
      (PerformanceCase.drag
        {{ input :=
            {{ nominalXirr := {lean_optional_rate(case['nominal_xirr'])}
              postTaxXirr := {lean_optional_rate(case['post_tax_xirr'])}
              debtTax := {case['debt_tax']}
              equityTax := {case['equity_tax']}
              cessAndOtherTax := {case['cess_and_other_tax']}
              cpiInflation := {lean_rate(*case['cpi_inflation_rate'])}
              taxSlab := {lean_rate(*case['tax_slab'])}
              riskFreeNominalRate := {lean_optional_rate(case['risk_free_nominal_rate'])} }}
          expectedRealPostTaxXirr := {lean_optional_int(case['expected_real_post_tax_xirr'])}
          expectedDebtDrag := {case['expected_debt_drag']}
          expectedEquityDrag := {case['expected_equity_drag']}
          expectedCessAndOtherDrag := {case['expected_cess_and_other_drag']}
          expectedInflationDrag := {case['expected_inflation_drag']}
          expectedTotalTaxDrag := {case['expected_total_tax_drag']}
          expectedTotalOverallDrag := {case['expected_total_overall_drag']}
          expectedBenchmarkSpread := {lean_optional_int(case['expected_benchmark_spread'])} }}) = true := by decide
"""


def render_performance_cash_flow_lean(symbol: str, case: dict) -> str:
    return f"""theorem scenario_{symbol} :
    certifyPerformanceCase
      (PerformanceCase.cashFlow
        {{ amount := {case['amount']}
          direction := {LEAN_CASH_FLOW_DIRECTION[case['direction']]}
          expectedCashFlow := {case['expected_cash_flow']} }}) = true := by decide
"""


def render_performance_xirr_guard_lean(symbol: str, checks: list[dict]) -> str:
    certificates = []
    for check in checks:
        ratio = check["expected_ratio"]
        ratio_num = None if ratio is None else ratio.numerator
        ratio_den = None if ratio is None else ratio.denominator
        min_rate = check["expected_min_rate"]
        max_rate = check["expected_max_rate"]
        min_rate_tuple = (
            None if min_rate is None else (min_rate.numerator, min_rate.denominator)
        )
        max_rate_tuple = (
            None if max_rate is None else (max_rate.numerator, max_rate.denominator)
        )
        certificates.append(
            f"""certifyXirrGuardCase
      {{ holdingDays := {check['holding_days']}
        totalInvested := {check['total_invested']}
        totalRedeemed := {check['total_redeemed']}
        expectedDecision := {LEAN_XIRR_DECISION[check['expected_decision']]}
        expectedRatioNum := {lean_optional_int(ratio_num)}
        expectedRatioDen := {lean_optional_int(ratio_den)}
        expectedMinRate := {lean_optional_rate(min_rate_tuple)}
        expectedMaxRate := {lean_optional_rate(max_rate_tuple)} }}"""
        )
    joined = " &&\n    ".join(certificates)
    return f"""theorem scenario_{symbol} :
    {joined} = true := by decide
"""


def render_performance_metrics_rust(symbol: str, case: dict) -> str:
    transaction_literals = []
    for tx in case["transactions"]:
        transaction_literals.append(
            "        KernelTransaction {\n"
            f"            date: {rust_date_inline(tx['date'])},\n"
            f"            kind: KernelTxKind::{tx['kind']},\n"
            f"            units: {tx['units']},\n"
            f"            amount: {tx['amount']},\n"
            f"            nav: {tx['nav']},\n"
            f"            balance: {tx['balance']},\n"
            "        }"
        )
    direction_literals = [
        f"        {RUST_CASH_FLOW_DIRECTION[tx['direction']]}"
        for tx in case["transactions"]
    ]
    transactions = ",\n".join(transaction_literals)
    directions = ",\n".join(direction_literals)
    post_num, post_den = case["expected_post_tax_return"]
    return f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{symbol}() {{
    let transactions = [
{transactions}
    ];
    let directions = [
{directions}
    ];
    portfolio_formal::scenarios::performance::check_performance_case(
        &portfolio_formal::scenarios::performance::MetricsFormalCase {{
            transactions: &transactions,
            directions: &directions,
            as_of_date: {rust_date_inline(case['as_of_date'])},
            current_nav: {case['current_nav']},
            units_override: {rust_optional_int(case['units_override'])},
            tax_slab: {rust_optional_rate_inline(case['tax_slab'])},
            is_equity: {rust_bool(case['is_equity'])},
            expected: portfolio_formal::scenarios::performance::MetricsExpectation {{
                invested_amount: {case['expected_invested']},
                current_value: {case['expected_current']},
                total_gain: {case['expected_total_gain']},
                absolute_return_num: {case['expected_absolute_return'][0]},
                absolute_return_den: {case['expected_absolute_return'][1]},
                estimated_tax: {rust_optional_int(case['expected_estimated_tax'])},
                post_tax_value: {rust_optional_int(case['expected_post_tax_value'])},
                post_tax_return_num: {rust_optional_int(post_num)},
                post_tax_return_den: {rust_optional_int(post_den)},
                holding_days: {case['expected_holding_days']},
                expected_decision: {RUST_XIRR_DECISION[case['expected_decision']]},
            }},
        }},
    );
}}
"""


def render_performance_drag_rust(symbol: str, case: dict) -> str:
    return f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{symbol}() {{
    portfolio_formal::scenarios::performance::check_performance_case(
        &portfolio_formal::scenarios::performance::DragFormalCase {{
            nominal_xirr: {rust_optional_rate_inline(case['nominal_xirr'])},
            post_tax_xirr: {rust_optional_rate_inline(case['post_tax_xirr'])},
            debt_tax: {case['debt_tax']},
            equity_tax: {case['equity_tax']},
            cess_and_other_tax: {case['cess_and_other_tax']},
            cpi_inflation_rate: {rust_rate_inline(case['cpi_inflation_rate'])},
            risk_free_nominal_rate: {rust_optional_rate_inline(case['risk_free_nominal_rate'])},
            tax_slab: {rust_rate_inline(case['tax_slab'])},
            expected_real_post_tax_xirr: {rust_optional_int(case['expected_real_post_tax_xirr'])},
            expected_debt_drag: {case['expected_debt_drag']},
            expected_equity_drag: {case['expected_equity_drag']},
            expected_cess_and_other_drag: {case['expected_cess_and_other_drag']},
            expected_inflation_drag: {case['expected_inflation_drag']},
            expected_total_tax_drag: {case['expected_total_tax_drag']},
            expected_total_overall_drag: {case['expected_total_overall_drag']},
            expected_benchmark_spread: {rust_optional_int(case['expected_benchmark_spread'])},
        }},
    );
}}
"""


def render_performance_cash_flow_rust(symbol: str, case: dict) -> str:
    return f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{symbol}() {{
    portfolio_formal::scenarios::performance::check_performance_case(
        &portfolio_formal::scenarios::performance::CashFlowFormalCase {{
            amount: {case['amount']},
            direction: {RUST_CASH_FLOW_DIRECTION[case['direction']]},
            expected_amount: {case['expected_cash_flow']},
        }},
    );
}}
"""


def render_performance_xirr_guard_rust(symbol: str, checks: list[dict]) -> str:
    calls = []
    for check in checks:
        ratio = check["expected_ratio"]
        ratio_literal = (
            "None"
            if ratio is None
            else f"Some({rust_rate_inline((ratio.numerator, ratio.denominator))})"
        )
        calls.append(
            "    portfolio_formal::scenarios::performance::check_xirr_guard_case(\n"
            "        portfolio_formal::scenarios::performance::XirrGuardCase {\n"
            f"            holding_days: {check['holding_days']},\n"
            f"            total_invested: {check['total_invested']},\n"
            f"            total_redeemed: {check['total_redeemed']},\n"
            f"            expected_decision: {RUST_XIRR_DECISION[check['expected_decision']]},\n"
            f"            expected_absolute_return: {ratio_literal},\n"
            f"            expected_min_rate: {rust_optional_f64(check['expected_min_rate'])},\n"
            f"            expected_max_rate: {rust_optional_f64(check['expected_max_rate'])},\n"
            "        },\n"
            "    );"
        )
    return f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{symbol}() {{
{chr(10).join(calls)}
}}
"""


def render_performance_lean(symbol: str, kind: str, case: object) -> str:
    if kind == "metrics":
        return render_performance_metrics_lean(symbol, case)
    if kind == "drag":
        return render_performance_drag_lean(symbol, case)
    if kind == "cash_flow":
        return render_performance_cash_flow_lean(symbol, case)
    if kind == "xirr_guard":
        return render_performance_xirr_guard_lean(symbol, case)
    raise ValueError(f"Unsupported performance template kind: {kind!r}")


def render_performance_rust(symbol: str, kind: str, case: object) -> str:
    if kind == "metrics":
        return render_performance_metrics_rust(symbol, case)
    if kind == "drag":
        return render_performance_drag_rust(symbol, case)
    if kind == "cash_flow":
        return render_performance_cash_flow_rust(symbol, case)
    if kind == "xirr_guard":
        return render_performance_xirr_guard_rust(symbol, case)
    raise ValueError(f"Unsupported performance template kind: {kind!r}")


def escape_rust_string(value: str) -> str:
    return value.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")


def escape_lean_string(value: str) -> str:
    return value.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")


def load_catalog_equities() -> list[dict]:
    with CATALOG_SOURCE.open(encoding="utf-8") as handle:
        data = json.load(handle)
    if data.get("version") != "1":
        raise ValueError(f"Unsupported catalog version: {data.get('version')!r}")
    equities = data.get("equities")
    if not isinstance(equities, list) or not equities:
        raise ValueError("Catalog source must contain a non-empty equities list")
    required = ("name", "isin", "symbol", "sector", "tier")
    seen: dict[str, set[str]] = {"isin": set(), "symbol": set(), "name": set()}
    validated: list[dict] = []
    for entry in equities:
        if not isinstance(entry, dict):
            raise ValueError("Catalog entry must be an object")
        for key in required:
            value = entry.get(key)
            if not isinstance(value, str) or not value:
                raise ValueError(f"Catalog entry field {key!r} must be non-empty string")
        if entry["tier"] not in CATALOG_TIERS:
            raise ValueError(f"Unsupported catalog tier: {entry['tier']!r}")
        for key in ("isin", "symbol", "name"):
            if entry[key] in seen[key]:
                raise ValueError(f"Duplicate catalog {key}: {entry[key]!r}")
            seen[key].add(entry[key])
        rank = entry.get("rank")
        if rank is not None and (not isinstance(rank, int) or isinstance(rank, bool)):
            raise ValueError(f"Catalog rank must be integer or null: {rank!r}")
        validated.append(entry)
    return validated


def render_catalog_rust(equities: list[dict]) -> str:
    rows = []
    for entry in equities:
        tier = f"MarketCapTier::{entry['tier'].capitalize()}"
        rank = "None" if entry.get("rank") is None else f"Some({entry['rank']})"
        rows.append(
            "    SecurityMetadata {\n"
            f"        isin: \"{escape_rust_string(entry['isin'])}\",\n"
            f"        symbol: \"{escape_rust_string(entry['symbol'])}\",\n"
            f"        name: \"{escape_rust_string(entry['name'])}\",\n"
            f"        sector: \"{escape_rust_string(entry['sector'])}\",\n"
            f"        tier: {tier},\n"
            f"        rank: {rank},\n"
            "    },"
        )
    body = "\n".join(rows)
    return f"""// @generated
// GENERATED FILE - DO NOT EDIT
// Generated by scripts/formal/generate_formal_cases.py from
// backend-rs/formal/data/sebi_top_equities.json.

use super::security_master::{{MarketCapTier, SecurityMetadata}};

/// Generated SEBI / AMFI top equities security master catalog.
#[rustfmt::skip]
pub static SEBI_TOP_EQUITIES: &[SecurityMetadata] = &[
{body}
];
"""


def render_catalog_lean(equities: list[dict]) -> str:
    rows = []
    for entry in equities:
        tier = f"CatalogTier.{entry['tier']}"
        rank = "none" if entry.get("rank") is None else f"some {entry['rank']}"
        rows.append(
            "  { name := \""
            f"{escape_lean_string(entry['name'])}\", "
            f"isin := \"{escape_lean_string(entry['isin'])}\", "
            f"symbol := \"{escape_lean_string(entry['symbol'])}\", "
            f"sector := \"{escape_lean_string(entry['sector'])}\", "
            f"tier := {tier}, rank := {rank} }}"
        )
    body = ",\n".join(rows)
    return f"""-- GENERATED FILE - DO NOT EDIT
-- Generated by scripts/formal/generate_formal_cases.py from
-- backend-rs/formal/data/sebi_top_equities.json.

import PortfolioSpec.Xray

namespace PortfolioSpec.Generated.SecurityCatalog

open PortfolioSpec.Xray

/-- Generated SEBI / AMFI top equities security master catalog. -/
def sebiTopEquities : List CatalogEntry := [
{body}
]

end PortfolioSpec.Generated.SecurityCatalog
"""


def render_catalog_outputs() -> dict[Path, str]:
    equities = load_catalog_equities()
    return {
        RUST_CATALOG_OUTPUT: render_catalog_rust(equities),
        LEAN_CATALOG_OUTPUT: render_catalog_lean(equities),
    }

SECURITY_NORMALIZE_NOISE = {
    "ltd",
    "limited",
    "inc",
    "corp",
    "corporation",
    "co",
    "the",
    "india",
}


def normalize_identifier(value: str) -> str:
    lowered = value.lower()
    cleaned = "".join(ch if ch.isalnum() else " " for ch in lowered)
    return " ".join(
        word for word in cleaned.split() if word not in SECURITY_NORMALIZE_NOISE
    )


def catalog_lookup_candidates(
    equities: list[dict], isin: object, symbol: object, name: str
) -> dict:
    isin_index = None
    if isinstance(isin, str) and isin.strip():
        trimmed = isin.strip()
        for index, entry in enumerate(equities):
            if entry["isin"].lower() == trimmed.lower():
                isin_index = index
                break

    symbol_index = None
    if isin_index is None and isinstance(symbol, str) and symbol.strip():
        trimmed = symbol.strip()
        for index, entry in enumerate(equities):
            if entry["symbol"].lower() == trimmed.lower():
                symbol_index = index
                break

    exact_name_index = None
    normalized_name_index = None
    symbol_word_index = None
    name_token_index = None
    if isin_index is None and symbol_index is None and isinstance(name, str) and name.strip():
        trimmed_name = name.strip()
        for index, entry in enumerate(equities):
            if entry["name"].lower() == trimmed_name.lower():
                exact_name_index = index
                break
        if exact_name_index is None:
            norm_input = normalize_identifier(trimmed_name)
            if norm_input:
                input_words = norm_input.split()
                for index, entry in enumerate(equities):
                    norm_meta = normalize_identifier(entry["name"])
                    if norm_meta and norm_input == norm_meta:
                        normalized_name_index = index
                        break
                if normalized_name_index is None:
                    for index, entry in enumerate(equities):
                        sym = entry["symbol"]
                        if (len(sym) >= 3 and any(word.lower() == sym.lower() for word in input_words)) or (
                            len(sym) < 3 and norm_input.lower() == sym.lower()
                        ):
                            symbol_word_index = index
                            break
                if normalized_name_index is None and symbol_word_index is None:
                    for index, entry in enumerate(equities):
                        meta_words = normalize_identifier(entry["name"]).split()
                        if (
                            len(meta_words) >= 2
                            and all(word in input_words for word in meta_words)
                        ) or (
                            len(meta_words) == 1
                            and len(meta_words[0]) >= 4
                            and meta_words[0] in input_words
                        ):
                            name_token_index = index
                            break

    return {
        "isin": isin_index,
        "symbol": symbol_index,
        "exact_name": exact_name_index,
        "normalized_name": normalized_name_index,
        "symbol_word": symbol_word_index,
        "name_token": name_token_index,
    }


def resolve_candidates(candidates: dict) -> int | None:
    for key in (
        "isin",
        "symbol",
        "exact_name",
        "normalized_name",
        "symbol_word",
        "name_token",
    ):
        if candidates[key] is not None:
            return candidates[key]
    return None


def lean_option_string(value: object) -> str:
    if value is None:
        return "none"
    return f"(some \"{escape_lean_string(str(value))}\")"


def lean_candidates(candidates: dict) -> str:
    def opt(value: int | None) -> str:
        return "none" if value is None else f"some {value}"

    return (
        "{ isin := "
        + opt(candidates["isin"])
        + ", symbol := "
        + opt(candidates["symbol"])
        + ", exactName := "
        + opt(candidates["exact_name"])
        + ", normalizedName := "
        + opt(candidates["normalized_name"])
        + ", symbolWord := "
        + opt(candidates["symbol_word"])
        + ", nameToken := "
        + opt(candidates["name_token"])
        + " }"
    )


def rust_candidates(candidates: dict) -> str:
    def opt(value: int | None) -> str:
        return "None" if value is None else f"Some({value})"

    return (
        "portfolio_exact::xray::CatalogCandidates { "
        f"isin: {opt(candidates['isin'])}, "
        f"symbol: {opt(candidates['symbol'])}, "
        f"exact_name: {opt(candidates['exact_name'])}, "
        f"normalized_name: {opt(candidates['normalized_name'])}, "
        f"symbol_word: {opt(candidates['symbol_word'])}, "
        f"name_token: {opt(candidates['name_token'])} }}"
    )


def security_case(item: dict, equities: list[dict]) -> dict:
    kind = item.get("kind")
    if kind == "integrity":
        return {"kind": "integrity", "min_count": int(item["min_count"])}
    if kind == "v_guard":
        candidates = catalog_lookup_candidates(
            equities, None, None, item["name"]
        )
        selected = resolve_candidates(candidates)
        sector = None if selected is None else equities[selected]["sector"]
        if sector == item["forbidden_sector"]:
            raise ValueError(f"V-Guard fixture unexpectedly matches {sector!r}")
        return {
            "kind": "v_guard",
            "candidates": candidates,
            "selected": selected,
            "forbidden_sector": item["forbidden_sector"],
        }
    if kind in {"resolution", "fallback"}:
        checks = []
        for raw in item.get("checks", []):
            isin = raw.get("isin")
            symbol = raw.get("symbol")
            name = raw["name"]
            candidates = catalog_lookup_candidates(equities, isin, symbol, name)
            selected = resolve_candidates(candidates)
            tier_text = raw.get("expected_tier_as_str") or raw.get("expected_tier", "other")
            entry = None if selected is None else equities[selected]
            actual_sector = None if entry is None else entry["sector"]
            actual_tier = "other" if entry is None else entry["tier"]
            operation = raw["operation"]
            if operation == "resolve":
                if actual_sector != raw.get("expected_sector") or actual_tier != raw["expected_tier"]:
                    raise ValueError(
                        f"Security fixture {item['id']!r} resolved {actual_sector!r}/{actual_tier!r}"
                    )
            elif operation == "market_cap":
                if actual_tier != raw["expected_tier"]:
                    raise ValueError(f"Security fixture {item['id']!r} tier mismatch")
            elif operation == "sector":
                fallback_sector = "Other" if actual_sector is None else actual_sector
                if fallback_sector != raw["expected_sector"]:
                    raise ValueError(f"Security fixture {item['id']!r} sector mismatch")
            else:
                raise ValueError(f"Unsupported security check operation: {operation!r}")
            checks.append(
                {
                    "operation": operation,
                    "candidates": candidates,
                    "selected": selected,
                    "expected_sector": raw.get("expected_sector"),
                    "expected_tier": raw.get("expected_tier", "other"),
                    "expected_tier_text": tier_text,
                }
            )
        return {"kind": "resolution", "checks": checks}
    raise ValueError(f"Unsupported security fixture kind: {kind!r}")


def render_security_lean(symbol: str, case: dict) -> str:
    if case["kind"] == "integrity":
        checks = f"[CatalogCheck.integrity {case['min_count']}]"
    elif case["kind"] == "v_guard":
        checks = (
            "[CatalogCheck.notSector "
            + lean_candidates(case["candidates"])
            + " \""
            + escape_lean_string(case["forbidden_sector"])
            + "\"]"
        )
    else:
        rendered_checks = []
        for check in case["checks"]:
            cand = lean_candidates(check["candidates"])
            if check["operation"] == "resolve":
                rendered_checks.append(
                    "CatalogCheck.resolve "
                    + cand
                    + " "
                    + lean_option_string(check["expected_sector"])
                    + f" CatalogTier.{check['expected_tier']} \""
                    + escape_lean_string(check["expected_tier_text"])
                    + "\""
                )
            elif check["operation"] == "market_cap":
                rendered_checks.append(
                    "CatalogCheck.marketCap "
                    + cand
                    + f" CatalogTier.{check['expected_tier']}"
                )
            else:
                rendered_checks.append(
                    "CatalogCheck.sector "
                    + cand
                    + " \""
                    + escape_lean_string(check["expected_sector"])
                    + "\""
                )
        checks = "[" + ",\n      ".join(rendered_checks) + "]"
    return f"""theorem scenario_{symbol} :
    certifyCatalogCase sebiTopEquities
      {checks} = true := by decide
"""


def render_security_rust(symbol: str, case: dict) -> str:
    if case["kind"] == "integrity":
        body = (
            "    portfolio_formal::scenarios::xray::check_catalog_integrity_case();\n"
        )
    elif case["kind"] == "v_guard":
        body = (
            "    portfolio_formal::scenarios::xray::check_catalog_resolution_case(&[\n"
            "        portfolio_formal::scenarios::xray::CatalogResolutionCheck {\n"
            f"            candidates: {rust_candidates(case['candidates'])},\n"
            f"            expected_index: {rust_optional_int(case['selected'])},\n"
            "        },\n"
            "    ]);\n"
        )
    else:
        rows = []
        for check in case["checks"]:
            rows.append(
                "        portfolio_formal::scenarios::xray::CatalogResolutionCheck {\n"
                f"            candidates: {rust_candidates(check['candidates'])},\n"
                f"            expected_index: {rust_optional_int(check['selected'])},\n"
                "        },"
            )
        body = (
            "    portfolio_formal::scenarios::xray::check_catalog_resolution_case(&[\n"
            + "\n".join(rows)
            + "\n    ]);\n"
        )
    return f"""#[rustfmt::skip]
#[kani::proof]
#[kani::unwind(8)]
fn scenario_{symbol}() {{
{body}}}
"""


def xray_case(item: dict) -> dict:
    kind = item.get("kind")
    if kind == "fund_overlap_serialization":
        stocks = item.get("common_stocks", [])
        if not stocks:
            raise ValueError(f"X-Ray overlap fixture {item.get('id')!r} has no common stocks")
        # Preserve deterministic id assignment by fixture order, matching the
        # wrapper's display-name id order for single-name cases.
        entries_a = []
        entries_b = []
        expected_common = []
        for index, stock in enumerate(stocks):
            weight_a = scaled_int(stock["weight_a"], 4)
            weight_b = scaled_int(stock["weight_b"], 4)
            entries_a.append({"stock_id": index, "weight": weight_a})
            entries_b.append({"stock_id": index, "weight": weight_b})
            expected_common.append(
                {
                    "stock_id": index,
                    "weight_a": weight_a,
                    "weight_b": weight_b,
                }
            )
        expected_common.sort(
            key=lambda row: (-max(row["weight_a"], row["weight_b"]), row["stock_id"])
        )
        expected_overlap = sum(
            min(row["weight_a"], row["weight_b"]) for row in expected_common
        )
        return {
            "kind": "overlap",
            "entries_a": entries_a,
            "entries_b": entries_b,
            "universe": list(range(len(stocks))),
            "expected_overlap": expected_overlap,
            "expected_common": expected_common,
        }
    if kind == "hierarchy_and_expense":
        projection = item["hierarchy_projection"]
        return {
            "kind": "hierarchy",
            "active_scheme_weights": [
                scaled_int(value, 2) for value in projection["active_scheme_weights"]
            ],
            "expected_root_bps": [
                int(value) for value in projection["expected_root_bps"]
            ],
            "sector_weights": [
                scaled_int(value, 2) for value in projection["sector_weights"]
            ],
            "expected_sector_bps": [
                int(value) for value in projection["expected_sector_bps"]
            ],
        }
    raise ValueError(f"Unsupported X-Ray fixture kind: {kind!r}")


def render_xray_overlap_lean(symbol: str, case: dict) -> str:
    def entries_lean(rows: list[dict]) -> str:
        return "[" + ", ".join(
            f"{{ stockId := {row['stock_id']}, weight := {row['weight']} }}"
            for row in rows
        ) + "]"

    common = "[" + ", ".join(
        f"{{ stockId := {row['stock_id']}, weightA := {row['weight_a']}, weightB := {row['weight_b']} }}"
        for row in case["expected_common"]
    ) + "]"
    universe = "[" + ", ".join(str(value) for value in case["universe"]) + "]"
    return f"""theorem scenario_{symbol} :
    certifyXrayCase
      (XrayCase.overlap
        {{ stockIds := {universe}
          entriesA := {entries_lean(case['entries_a'])}
          entriesB := {entries_lean(case['entries_b'])}
          expectedOverlap := {case['expected_overlap']}
          expectedCommon := {common} }}) = true := by decide
"""


def render_xray_hierarchy_lean(symbol: str, case: dict) -> str:
    def ints(values: list[int]) -> str:
        return "[" + ", ".join(str(value) for value in values) + "]"

    return f"""theorem scenario_{symbol} :
    certifyXrayCase
      (XrayCase.hierarchy
        {{ activeSchemeWeights := {ints(case['active_scheme_weights'])}
          expectedRootBps := {ints(case['expected_root_bps'])}
          sectorWeights := {ints(case['sector_weights'])}
          expectedSectorBps := {ints(case['expected_sector_bps'])} }}) = true := by decide
"""


def render_xray_overlap_rust(symbol: str, case: dict) -> str:
    def rows(entries: list[dict], weight_key: str) -> str:
        return ",\n".join(
            f"        portfolio_formal::scenarios::xray::WeightInput {{ stock_id: {entry['stock_id']}, weight: {entry[weight_key]} }}"
            for entry in entries
        )

    common = ",\n".join(
        f"        portfolio_formal::scenarios::xray::CommonInput {{ stock_id: {row['stock_id']}, weight_a: {row['weight_a']}, weight_b: {row['weight_b']} }}"
        for row in case["expected_common"]
    )
    return f"""#[rustfmt::skip]
#[kani::proof]
#[kani::unwind(8)]
fn scenario_{symbol}() {{
    let entries_a = [
{rows(case['entries_a'], 'weight')}
    ];
    let entries_b = [
{rows(case['entries_b'], 'weight')}
    ];
    let expected_common = [
{common}
    ];
    portfolio_formal::scenarios::xray::check_overlap_case(
        &entries_a,
        &entries_b,
        {case['expected_overlap']},
        &expected_common,
    );
}}
"""


def render_xray_hierarchy_rust(symbol: str, case: dict) -> str:
    def ints(values: list[int]) -> str:
        return "[" + ", ".join(str(value) for value in values) + "]"

    return f"""#[rustfmt::skip]
#[kani::proof]
#[kani::unwind(8)]
fn scenario_{symbol}() {{
    portfolio_formal::scenarios::xray::check_hierarchy_case(
        &{ints(case['active_scheme_weights'])},
        &{ints(case['expected_root_bps'])},
        &{ints(case['sector_weights'])},
        &{ints(case['expected_sector_bps'])},
    );
}}
"""



def render_outputs(manifest: dict) -> dict[Path, str]:
    lean_sections: list[str] = []
    rust_sections: list[str] = []
    for scenario in manifest["scenarios"]:
        domain = scenario.get("domain")
        item = load_scenario_item(scenario)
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
        elif domain == "tax.loss_set_off":
            case = loss_set_off_case(item)
            case["symbol"] = symbol
            lean_sections.append(render_loss_set_off_lean(case))
            rust_sections.append(render_loss_set_off_rust(case))
        elif domain == "tax.advance_tax":
            case = advance_tax_case(item)
            case["symbol"] = symbol
            lean_sections.append(render_advance_tax_lean(case))
            rust_sections.append(render_advance_tax_rust(case))
        elif domain == "tax.itr":
            case = itr_case(item)
            case["symbol"] = symbol
            lean_sections.append(render_itr_lean(case))
            rust_sections.append(render_itr_rust(case))
        elif domain == "tax.rules":
            case = rules_case(item)
            case["symbol"] = symbol
            lean_sections.append(render_rules_lean(case))
            rust_sections.append(render_rules_rust(case))
        elif domain == "holdings.fifo":
            case = holdings_case(item)
            case["symbol"] = symbol
            lean_sections.append(render_holdings_lean(case))
            rust_sections.append(render_holdings_rust(case))
        elif domain == "performance":
            kind, case = performance_case(item)
            lean_sections.append(render_performance_lean(symbol, kind, case))
            rust_sections.append(render_performance_rust(symbol, kind, case))
        elif domain == "xray.overlap":
            case = xray_case(item)
            if case["kind"] != "overlap":
                raise ValueError(f"xray.overlap requires overlap fixture for {scenario.get('id')!r}")
            lean_sections.append(render_xray_overlap_lean(symbol, case))
            rust_sections.append(render_xray_overlap_rust(symbol, case))
        elif domain == "xray.allocation":
            case = xray_case(item)
            if case["kind"] != "hierarchy":
                raise ValueError(f"xray.allocation requires hierarchy fixture for {scenario.get('id')!r}")
            lean_sections.append(render_xray_hierarchy_lean(symbol, case))
            rust_sections.append(render_xray_hierarchy_rust(symbol, case))
        elif domain == "security.master":
            equities = load_catalog_equities()
            case = security_case(item, equities)
            lean_sections.append(render_security_lean(symbol, case))
            rust_sections.append(render_security_rust(symbol, case))
        else:
            raise ValueError(f"Unsupported domain {domain!r} for scenario {scenario.get('id')!r}")

    lean_header = """-- GENERATED FILE - DO NOT EDIT
-- Generated by scripts/formal/generate_formal_cases.py from
-- backend-rs/formal/scenarios/manifest.json.

import PortfolioSpec.Tax.Classification
import PortfolioSpec.Tax.Grandfathering
import PortfolioSpec.Tax.LossSetOff
import PortfolioSpec.Tax.AdvanceTax
import PortfolioSpec.Tax.Rules
import PortfolioSpec.Fifo
import PortfolioSpec.Performance
import PortfolioSpec.Xray
import PortfolioSpec.Generated.SecurityCatalog

namespace PortfolioSpec.Generated.Scenarios

set_option maxRecDepth 100000

open PortfolioSpec
open PortfolioSpec.Dates
open PortfolioSpec.Fifo
open PortfolioSpec.Performance
open PortfolioSpec.Xray
open PortfolioSpec.Generated.SecurityCatalog
open PortfolioSpec.Tax.Classification
open PortfolioSpec.Tax.Grandfathering
open PortfolioSpec.Tax.LossSetOff
open PortfolioSpec.Tax.AdvanceTax
open PortfolioSpec.Tax.Rules

"""
    lean_footer = "\nend PortfolioSpec.Generated.Scenarios\n"
    lean_text = lean_header + "\n".join(lean_sections) + lean_footer

    rust_header = """// @generated
// GENERATED FILE - DO NOT EDIT
// Generated by scripts/formal/generate_formal_cases.py from
// backend-rs/formal/scenarios/manifest.json.

#![cfg(kani)]

use portfolio_exact::arithmetic::Rate;
use portfolio_exact::date::{AdvanceTaxQuarter, CivilDate};
use portfolio_exact::fifo::{KernelTransaction, KernelTxKind};
use portfolio_exact::tax::itr::{ItrInvariantErrorKind, ItrInvariantInput};
use portfolio_exact::tax::rules::ExitLoadCategory;
use portfolio_exact::tax::{HoldingKind, TaxKind, TaxSectionKind};
use portfolio_formal::scenarios::tax_rules::{
    CiiTableCase, ExitLoadCheck, HarvestCase, ItrFormalCase, ReportTotalsInput, RulesFormalCase,
    SellSimulationCase,
};

"""
    rust_text = rust_header + "\n".join(rust_sections)
    outputs = {LEAN_OUTPUT: lean_text, RUST_OUTPUT: rust_text}
    outputs.update(render_catalog_outputs())
    return outputs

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
