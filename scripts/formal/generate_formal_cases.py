#!/usr/bin/env python3
# ruff: noqa: E501
"""Generate Lean certificates and Kani harnesses from the formal scenario manifest."""

from __future__ import annotations

import argparse
import difflib
import json
import re
import shutil
import sys
import tempfile
from datetime import date, timedelta
from fractions import Fraction
from pathlib import Path

SOURCE_ROOT = Path(__file__).resolve().parents[2]


def _paths_for(root: Path) -> dict[str, Path]:
    """Return every repo-relative path the generator reads or writes under `root`."""
    return {
        "REPO_ROOT": root,
        "DEFAULT_MANIFEST": root / "backend-rs" / "formal" / "scenarios" / "manifest.json",
        "LEAN_OUTPUT": root
        / "backend-rs"
        / "formal"
        / "lean"
        / "PortfolioSpec"
        / "Generated"
        / "Scenarios.lean",
        "RUST_OUTPUT": root
        / "backend-rs"
        / "crates"
        / "portfolio-formal"
        / "src"
        / "generated_scenarios.rs",
        "CATALOG_SOURCE": root / "backend-rs" / "formal" / "data" / "sebi_top_equities.json",
        "RUST_CATALOG_OUTPUT": root
        / "backend-rs"
        / "crates"
        / "portfolio-core"
        / "src"
        / "xray"
        / "generated_catalog.rs",
        "LEAN_CATALOG_OUTPUT": root
        / "backend-rs"
        / "formal"
        / "lean"
        / "PortfolioSpec"
        / "Generated"
        / "SecurityCatalog.lean",
        "EXACT_ROOT": root / "backend-rs" / "crates" / "portfolio-exact",
        "STATUTORY_SOURCE": root / "backend-rs" / "formal" / "data" / "statutory_constants.json",
        "STATUTORY_RUST_OUTPUT": root
        / "backend-rs"
        / "crates"
        / "portfolio-exact"
        / "src"
        / "statutory_generated.rs",
        "STATUTORY_LEAN_OUTPUT": root
        / "backend-rs"
        / "formal"
        / "lean"
        / "PortfolioSpec"
        / "Generated"
        / "Statutory.lean",
    }


_PATHS = _paths_for(SOURCE_ROOT)
REPO_ROOT: Path = _PATHS["REPO_ROOT"]
DEFAULT_MANIFEST: Path = _PATHS["DEFAULT_MANIFEST"]
LEAN_OUTPUT: Path = _PATHS["LEAN_OUTPUT"]
RUST_OUTPUT: Path = _PATHS["RUST_OUTPUT"]
CATALOG_SOURCE: Path = _PATHS["CATALOG_SOURCE"]
RUST_CATALOG_OUTPUT: Path = _PATHS["RUST_CATALOG_OUTPUT"]
LEAN_CATALOG_OUTPUT: Path = _PATHS["LEAN_CATALOG_OUTPUT"]
EXACT_ROOT: Path = _PATHS["EXACT_ROOT"]
STATUTORY_SOURCE: Path = _PATHS["STATUTORY_SOURCE"]
STATUTORY_RUST_OUTPUT: Path = _PATHS["STATUTORY_RUST_OUTPUT"]
STATUTORY_LEAN_OUTPUT: Path = _PATHS["STATUTORY_LEAN_OUTPUT"]


def configure_paths(root: Path) -> None:
    """Rebase every repo-relative path onto `root` (`--root` and the self-test)."""
    global REPO_ROOT, DEFAULT_MANIFEST, LEAN_OUTPUT, RUST_OUTPUT, CATALOG_SOURCE
    global RUST_CATALOG_OUTPUT, LEAN_CATALOG_OUTPUT, EXACT_ROOT
    global STATUTORY_SOURCE, STATUTORY_RUST_OUTPUT, STATUTORY_LEAN_OUTPUT
    resolved = _paths_for(root.resolve())
    REPO_ROOT = resolved["REPO_ROOT"]
    DEFAULT_MANIFEST = resolved["DEFAULT_MANIFEST"]
    LEAN_OUTPUT = resolved["LEAN_OUTPUT"]
    RUST_OUTPUT = resolved["RUST_OUTPUT"]
    CATALOG_SOURCE = resolved["CATALOG_SOURCE"]
    RUST_CATALOG_OUTPUT = resolved["RUST_CATALOG_OUTPUT"]
    LEAN_CATALOG_OUTPUT = resolved["LEAN_CATALOG_OUTPUT"]
    EXACT_ROOT = resolved["EXACT_ROOT"]
    STATUTORY_SOURCE = resolved["STATUTORY_SOURCE"]
    STATUTORY_RUST_OUTPUT = resolved["STATUTORY_RUST_OUTPUT"]
    STATUTORY_LEAN_OUTPUT = resolved["STATUTORY_LEAN_OUTPUT"]


CATALOG_TIERS = {"large", "mid", "small", "other"}

# Kani loop-unwinding depths. Each is a named constant so a capacity change
# forces a conscious update instead of silently stale magic numbers.
# Mirrors the buffers in `portfolio-formal/src/scenarios/cross_domain.rs`.
MAX_TRANSACTIONS = 16
MAX_DEPLETIONS = 32
# Replay loops over transactions plus the lot/depletion scans.
HOLDINGS_UNWIND = 2 * MAX_TRANSACTIONS + 8
# Table F quarter/bucket matrix loops.
ADVANCE_TAX_UNWIND = 40
# Single-kernel X-Ray, timeline and catalog harnesses.
SINGLE_KERNEL_UNWIND = 8
# Deemed-cost branch harness (no loops beyond date helpers).
GRANDFATHERING_UNWIND = 4
# Decision-kernel adapters (catalog/cas/profile loops) and plain cross-domain cases.
DECISION_UNWIND = 64
CROSS_DOMAIN_UNWIND = 12
RATE_PART_COUNT = 2
STATUTORY_RATE_KEYS = {
    "equity_stcg_pre_budget": "RATE_EQUITY_STCG_PRE_BUDGET",
    "equity_stcg_post_budget": "RATE_EQUITY_STCG_POST_BUDGET",
    "equity_ltcg_pre_budget": "RATE_EQUITY_LTCG_PRE_BUDGET",
    "equity_ltcg_post_budget": "RATE_EQUITY_LTCG_POST_BUDGET",
    "debt_ltcg_pre_budget": "RATE_DEBT_LTCG_PRE_BUDGET",
    "debt_ltcg_post_budget": "RATE_DEBT_LTCG_POST_BUDGET",
    "default_slab": "RATE_DEFAULT_SLAB",
}


def sanitize(identifier: str) -> str:
    """Return the deterministic formal symbol suffix for a scenario id."""
    return re.sub(r"[^A-Za-z0-9]", "_", identifier)


ISO_DATE_PART_COUNT = 3


def parse_date(value: str) -> tuple[int, int, int]:
    parts = value.split("-")
    if len(parts) != ISO_DATE_PART_COUNT:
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
    if item.get("certificate") == "deemed_cost":
        return {
            "kind": "deemed_cost",
            "buy_date": parse_date(item["buy_date"]),
            "sell_date": parse_date(item["sell_date"]),
            "units": scaled_int(item["units"], 4),
            "actual_nav": scaled_int(item["buy_nav"], 4),
            "sell_nav": scaled_int(item["sell_nav"], 4),
            "grandfather_nav": parse_optional_nav(item.get("fmv_nav")),
            "is_equity_asset": bool(item["is_equity"]),
            "is_anchor": bool(item["is_anchor"]),
            "expected_is_grandfathered": bool(item["expected_is_grandfathered"]),
            "expected_deemed_cost": scaled_int(item["expected_deemed_cost"], 2),
            "expected_fmv_nav": scaled_int(item["expected_fmv_nav"], 4),
            "expected_total_fmv": scaled_int(item["expected_total_fmv"], 2),
        }
    rate_num, rate_den = reduced_rate(item["expected_tax_rate"])
    return {
        "kind": "gain",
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
    if case.get("kind") == "deemed_cost":
        return f"""theorem scenario_{case["symbol"]} :
    certifyDeemedCostCase
      {{ buyDate := {lean_date(case["buy_date"])},
        sellDate := {lean_date(case["sell_date"])},
        units := {case["units"]},
        actualNav := {case["actual_nav"]},
        sellNav := {case["sell_nav"]},
        grandfatherNav := {lean_optional_int(case["grandfather_nav"])},
        isEquityAsset := {lean_bool(case["is_equity_asset"])},
        isAnchor := {lean_bool(case["is_anchor"])},
        expectedIsGrandfathered := {lean_bool(case["expected_is_grandfathered"])},
        expectedDeemedCost := {case["expected_deemed_cost"]},
        expectedFmvNav := {case["expected_fmv_nav"]},
        expectedTotalFmv := {case["expected_total_fmv"]} }} = true := by decide
"""
    rates = case["expected_tax_rate"]
    return f"""theorem scenario_{case["symbol"]} :
    certifyGrandfatheringCase
      {{ buyDate := {lean_date(case["buy_date"])}
        sellDate := {lean_date(case["sell_date"])}
        units := {case["units"]}
        buyNav := {case["buy_nav"]}
        sellNav := {case["sell_nav"]}
        fmvNav := {case["fmv_nav"]}
        transferExpenses := {case["transfer_expenses"]}
        isBonus := {lean_bool(case["is_bonus"])}
        expectedIsGrandfathered := {lean_bool(case["expected_is_grandfathered"])}
        expectedDeemedCost := {case["expected_deemed_cost"]}
        expectedGain := {case["expected_gain"]}
        expectedTaxKind := {lean_tax_kind(case["expected_tax_kind"])}
        expectedSectionKind := {lean_section_kind(case["expected_section_kind"])}
        expectedTaxRate := {lean_rate(*rates)} }} = true := by decide
"""


def render_classification_lean(case: dict) -> str:
    return f"""theorem scenario_{case["symbol"]} :
    certifyClassificationCase
      {{ isEquity := {lean_bool(case["is_equity"])}
        buyDate := {lean_date(case["buy_date"])}
        sellDate := {lean_date(case["sell_date"])}
        taxSlab := {lean_rate(*case["tax_slab"])}
        expectedHoldingKind := HoldingKind.{case["expected_holding_kind"]}
        expectedTaxKind := {lean_tax_kind(case["expected_tax_kind"])}
        expectedSectionKind := {lean_section_kind(case["expected_section_kind"])}
        expectedTaxRate := {lean_rate(*case["expected_tax_rate"])}
        expectedHoldingDays := {case["expected_holding_days"]} }} = true := by decide
"""


def render_grandfathering_rust(case: dict) -> str:
    if case.get("kind") == "deemed_cost":
        return f"""#[rustfmt::skip]
#[kani::proof]
#[kani::unwind({GRANDFATHERING_UNWIND})]
fn scenario_{case["symbol"]}() {{
    portfolio_formal::scenarios::tax::check_deemed_cost_case(
        {rust_date(case["buy_date"])},
        {rust_date(case["sell_date"])},
        {case["units"]},
        {case["actual_nav"]},
        {case["sell_nav"]},
        {rust_optional_int(case["grandfather_nav"])},
        {rust_bool(case["is_equity_asset"])},
        {rust_bool(case["is_anchor"])},
        {rust_bool(case["expected_is_grandfathered"])},
        {case["expected_deemed_cost"]},
        {case["expected_fmv_nav"]},
        {case["expected_total_fmv"]},
    );
}}
"""
    return f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{case["symbol"]}() {{
    portfolio_formal::scenarios::tax::check_grandfathering_case(
        {rust_date(case["buy_date"])},
        {rust_date(case["sell_date"])},
        {case["units"]},
        {case["buy_nav"]},
        {case["sell_nav"]},
        {case["fmv_nav"]},
        {case["transfer_expenses"]},
        {rust_bool(case["is_bonus"])},
        {rust_bool(case["expected_is_grandfathered"])},
        {case["expected_deemed_cost"]},
        {case["expected_gain"]},
        {rust_tax_kind(case["expected_tax_kind"])},
        {rust_section_kind(case["expected_section_kind"])},
        {rust_rate(*case["expected_tax_rate"])},
    );
}}
"""


def render_classification_rust(case: dict) -> str:
    return f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{case["symbol"]}() {{
    portfolio_formal::scenarios::tax::check_classification_case(
        {rust_bool(case["is_equity"])},
        {rust_date(case["buy_date"])},
        {rust_date(case["sell_date"])},
        {rust_rate(*case["tax_slab"])},
        {rust_holding_kind(case["expected_holding_kind"])},
        {rust_tax_kind(case["expected_tax_kind"])},
        {rust_section_kind(case["expected_section_kind"])},
        {rust_rate(*case["expected_tax_rate"])},
        {case["expected_holding_days"]},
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
            raise ValueError(f"rust_tests scenario {scenario.get('id')!r} missing fixture locator")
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
            "expected_section_total_gain": scaled_int(item["expected_section_total_gain"], 2),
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
    return f"""theorem scenario_{case["symbol"]} :
    certifyLossSetOffCase
      {record} = true := by decide
"""


def render_loss_set_off_rust(case: dict) -> str:
    return f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{case["symbol"]}() {{
    portfolio_formal::scenarios::tax_rules::check_loss_set_off_case(
        {case["realized_stcg"]},
        {case["realized_ltcg"]},
        {case["realized_slab"]},
        {case["expected_taxable_stcg"]},
        {case["expected_taxable_ltcg"]},
        {case["expected_taxable_slab"]},
        {"true" if case["check_fy_helpers"] else "false"},
    );
}}
"""


def render_advance_tax_lean(case: dict) -> str:
    rows = []
    for check_date, quarter in case["checks"]:
        rows.append(
            f"          {{ date := {lean_date(check_date)}, "
            f"expectedQuarter := {lean_quarter(quarter)} }}"
        )
    body = ",\n".join(rows)
    record = f"{{ checks := [\n{body}\n        ] }}"
    return f"""theorem scenario_{case["symbol"]} :
    certifyAdvanceTaxCase
      {record} = true := by decide
"""


def render_advance_tax_rust(case: dict) -> str:
    calls = []
    for check_date, quarter in case["checks"]:
        calls.append(
            "    portfolio_formal::scenarios::tax_rules::check_advance_tax_case(\n"
            f"        {rust_date(check_date)},\n"
            f"        {rust_quarter(quarter)},\n"
            "    );"
        )
    return f"""#[rustfmt::skip]
#[kani::proof]
fn scenario_{case["symbol"]}() {{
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
        return f"""theorem scenario_{case["symbol"]} :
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
    return f"""theorem scenario_{case["symbol"]} :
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
fn scenario_{case["symbol"]}() {{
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
fn scenario_{case["symbol"]}() {{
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
        return f"""theorem scenario_{case["symbol"]} :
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
        return f"""theorem scenario_{case["symbol"]} :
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
        return f"""theorem scenario_{case["symbol"]} :
    certifyRulesCase
      (RulesCase.harvest
        {record}) = true := by decide
"""
    if kind == "cii_table":
        return f"""theorem scenario_{case["symbol"]} :
    certifyRulesCase
      (RulesCase.ciiTable {{
        rangeStart := {case["range_start"]}, rangeCount := {case["range_count"]},
        outOfRangeYear := {case["out_of_range_year"]},
        expectedAllPresent := {lean_bool(case["expected_all_present"])},
        expectedOutNone := {lean_bool(case["expected_out_none"])} }}) = true := by decide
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
fn scenario_{case["symbol"]}() {{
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
fn scenario_{case["symbol"]}() {{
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
fn scenario_{case["symbol"]}() {{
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
#[kani::unwind({ADVANCE_TAX_UNWIND})]
fn scenario_{case["symbol"]}() {{
    portfolio_formal::scenarios::tax_rules::check_rules_case(
        RulesFormalCase::CiiTable(CiiTableCase {{
            range_start: {case["range_start"]},
            range_count: {case["range_count"]},
            out_of_range_year: {case["out_of_range_year"]},
            expected_all_present: {"true" if case["expected_all_present"] else "false"},
            expected_out_none: {"true" if case["expected_out_none"] else "false"},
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
    return f"""theorem scenario_{case["symbol"]} :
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
        f"        {render_holdings_rust_transaction(tx)}" for tx in case["transactions"]
    )
    return f"""    {{
        let transactions = [
{transactions}
        ];
        portfolio_formal::scenarios::holdings::check_holdings_case(
            &transactions,
            {case["expected_lot_count"]},
            {case["expected_depletion_count"]},
            {case["expected_remaining_units"]},
            {case["expected_depleted_units"]},
            {case["expected_cost_basis"]},
            {case["expected_proceeds"]},
            {case["expected_realized_gain"]},
            {case["expected_latest_units"]},
        );
    }}"""


def render_holdings_rust(case: dict) -> str:
    cases = [case, *case.get("additional_cases", [])]
    calls = "\n".join(render_holdings_rust_call(item) for item in cases)
    return f"""#[rustfmt::skip]
#[kani::proof]
#[kani::unwind({HOLDINGS_UNWIND})]
fn scenario_{case["symbol"]}() {{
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
    "dividend_reinvestment": (
        "portfolio_exact::performance::CashFlowDirection::DividendReinvestment"
    ),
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
    return (date(*finish) - date(*start)).days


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
    expected_post_tax_return = optional_fraction(item.get("expected_post_tax_absolute_return"))
    tax_slab = reduced_rate(item["tax_slab"]) if item.get("tax_slab") is not None else None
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
        "expected_real_post_tax_xirr": optional_scaled6("expected_real_post_tax_xirr"),
        "expected_debt_drag": scaled_int(item["expected_debt_drag"], 6),
        "expected_equity_drag": scaled_int(item["expected_equity_drag"], 6),
        "expected_cess_and_other_drag": scaled_int(item["expected_cess_and_other_drag"], 6),
        "expected_inflation_drag": scaled_int(item["expected_inflation_drag"], 6),
        "expected_total_tax_drag": scaled_int(item["expected_total_tax_drag"], 6),
        "expected_total_overall_drag": scaled_int(item["expected_total_overall_drag"], 6),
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
        {{ activeUnits := {case["active_units"]}
          purchaseNav := {case["purchase_nav"]}
          currentNav := {case["current_nav"]}
          firstDate := {lean_date(case["first_date"])}
          lastDate := {lean_date(case["last_date"])}
          totalInvested := {case["total_invested"]}
          totalRedeemed := {case["total_redeemed"]}
          expectedInvested := {case["expected_invested"]}
          expectedCurrent := {case["expected_current"]}
          expectedTotalGain := {case["expected_total_gain"]}
          expectedAbsoluteReturnNum := {case["expected_absolute_return"][0]}
          expectedAbsoluteReturnDen := {case["expected_absolute_return"][1]}
          expectedDecision := {LEAN_XIRR_DECISION[case["expected_decision"]]}
          expectedHoldingDays := {case["expected_holding_days"]}
          taxSlab := {lean_optional_rate(case["tax_slab"])}
          isEquity := {lean_bool(case["is_equity"])}
          expectedEstimatedTax := {lean_optional_int(case["expected_estimated_tax"])}
          expectedPostTaxValue := {lean_optional_int(case["expected_post_tax_value"])}
          expectedPostTaxReturnNum := {lean_optional_int(post_num)}
          expectedPostTaxReturnDen := {lean_optional_int(post_den)} }}) = true := by decide
"""


def render_performance_drag_lean(symbol: str, case: dict) -> str:
    benchmark_spread = lean_optional_int(case["expected_benchmark_spread"])
    return f"""theorem scenario_{symbol} :
    certifyPerformanceCase
      (PerformanceCase.drag
        {{ input :=
            {{ nominalXirr := {lean_optional_rate(case["nominal_xirr"])}
              postTaxXirr := {lean_optional_rate(case["post_tax_xirr"])}
              debtTax := {case["debt_tax"]}
              equityTax := {case["equity_tax"]}
              cessAndOtherTax := {case["cess_and_other_tax"]}
              cpiInflation := {lean_rate(*case["cpi_inflation_rate"])}
              taxSlab := {lean_rate(*case["tax_slab"])}
              riskFreeNominalRate := {lean_optional_rate(case["risk_free_nominal_rate"])} }}
          expectedRealPostTaxXirr := {lean_optional_int(case["expected_real_post_tax_xirr"])}
          expectedDebtDrag := {case["expected_debt_drag"]}
          expectedEquityDrag := {case["expected_equity_drag"]}
          expectedCessAndOtherDrag := {case["expected_cess_and_other_drag"]}
          expectedInflationDrag := {case["expected_inflation_drag"]}
          expectedTotalTaxDrag := {case["expected_total_tax_drag"]}
          expectedTotalOverallDrag := {case["expected_total_overall_drag"]}
          expectedBenchmarkSpread := {benchmark_spread} }}) = true := by decide
"""


def render_performance_cash_flow_lean(symbol: str, case: dict) -> str:
    return f"""theorem scenario_{symbol} :
    certifyPerformanceCase
      (PerformanceCase.cashFlow
        {{ amount := {case["amount"]}
          direction := {LEAN_CASH_FLOW_DIRECTION[case["direction"]]}
          expectedCashFlow := {case["expected_cash_flow"]} }}) = true := by decide
"""


def render_performance_xirr_guard_lean(symbol: str, checks: list[dict]) -> str:
    certificates = []
    for check in checks:
        ratio = check["expected_ratio"]
        ratio_num = None if ratio is None else ratio.numerator
        ratio_den = None if ratio is None else ratio.denominator
        min_rate = check["expected_min_rate"]
        max_rate = check["expected_max_rate"]
        min_rate_tuple = None if min_rate is None else (min_rate.numerator, min_rate.denominator)
        max_rate_tuple = None if max_rate is None else (max_rate.numerator, max_rate.denominator)
        certificates.append(
            f"""certifyXirrGuardCase
      {{ holdingDays := {check["holding_days"]}
        totalInvested := {check["total_invested"]}
        totalRedeemed := {check["total_redeemed"]}
        expectedDecision := {LEAN_XIRR_DECISION[check["expected_decision"]]}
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
        f"        {RUST_CASH_FLOW_DIRECTION[tx['direction']]}" for tx in case["transactions"]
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
            as_of_date: {rust_date_inline(case["as_of_date"])},
            current_nav: {case["current_nav"]},
            units_override: {rust_optional_int(case["units_override"])},
            tax_slab: {rust_optional_rate_inline(case["tax_slab"])},
            is_equity: {rust_bool(case["is_equity"])},
            expected: portfolio_formal::scenarios::performance::MetricsExpectation {{
                invested_amount: {case["expected_invested"]},
                current_value: {case["expected_current"]},
                total_gain: {case["expected_total_gain"]},
                absolute_return_num: {case["expected_absolute_return"][0]},
                absolute_return_den: {case["expected_absolute_return"][1]},
                estimated_tax: {rust_optional_int(case["expected_estimated_tax"])},
                post_tax_value: {rust_optional_int(case["expected_post_tax_value"])},
                post_tax_return_num: {rust_optional_int(post_num)},
                post_tax_return_den: {rust_optional_int(post_den)},
                holding_days: {case["expected_holding_days"]},
                expected_decision: {RUST_XIRR_DECISION[case["expected_decision"]]},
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
            nominal_xirr: {rust_optional_rate_inline(case["nominal_xirr"])},
            post_tax_xirr: {rust_optional_rate_inline(case["post_tax_xirr"])},
            debt_tax: {case["debt_tax"]},
            equity_tax: {case["equity_tax"]},
            cess_and_other_tax: {case["cess_and_other_tax"]},
            cpi_inflation_rate: {rust_rate_inline(case["cpi_inflation_rate"])},
            risk_free_nominal_rate: {rust_optional_rate_inline(case["risk_free_nominal_rate"])},
            tax_slab: {rust_rate_inline(case["tax_slab"])},
            expected_real_post_tax_xirr: {rust_optional_int(case["expected_real_post_tax_xirr"])},
            expected_debt_drag: {case["expected_debt_drag"]},
            expected_equity_drag: {case["expected_equity_drag"]},
            expected_cess_and_other_drag: {case["expected_cess_and_other_drag"]},
            expected_inflation_drag: {case["expected_inflation_drag"]},
            expected_total_tax_drag: {case["expected_total_tax_drag"]},
            expected_total_overall_drag: {case["expected_total_overall_drag"]},
            expected_benchmark_spread: {rust_optional_int(case["expected_benchmark_spread"])},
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
            amount: {case["amount"]},
            direction: {RUST_CASH_FLOW_DIRECTION[case["direction"]]},
            expected_amount: {case["expected_cash_flow"]},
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
            f'        isin: "{escape_rust_string(entry["isin"])}",\n'
            f'        symbol: "{escape_rust_string(entry["symbol"])}",\n'
            f'        name: "{escape_rust_string(entry["name"])}",\n'
            f'        sector: "{escape_rust_string(entry["sector"])}",\n'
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
            '  { name := "'
            f'{escape_lean_string(entry["name"])}", '
            f'isin := "{escape_lean_string(entry["isin"])}", '
            f'symbol := "{escape_lean_string(entry["symbol"])}", '
            f'sector := "{escape_lean_string(entry["sector"])}", '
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
    return " ".join(word for word in cleaned.split() if word not in SECURITY_NORMALIZE_NOISE)


MIN_SYMBOL_LENGTH = 3
MIN_NAME_TOKEN_COUNT = 2
MIN_SINGLE_NAME_TOKEN_LENGTH = 4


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
                        long_symbol_matches = len(sym) >= MIN_SYMBOL_LENGTH and any(
                            word.lower() == sym.lower() for word in input_words
                        )
                        if long_symbol_matches or (
                            len(sym) < MIN_SYMBOL_LENGTH and norm_input.lower() == sym.lower()
                        ):
                            symbol_word_index = index
                            break
                if normalized_name_index is None and symbol_word_index is None:
                    for index, entry in enumerate(equities):
                        meta_words = normalize_identifier(entry["name"]).split()
                        if (
                            len(meta_words) >= MIN_NAME_TOKEN_COUNT
                            and all(word in input_words for word in meta_words)
                        ) or (
                            len(meta_words) == 1
                            and len(meta_words[0]) >= MIN_SINGLE_NAME_TOKEN_LENGTH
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
    return f'(some "{escape_lean_string(str(value))}")'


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
        candidates = catalog_lookup_candidates(equities, None, None, item["name"])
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
                sector_mismatch = actual_sector != raw.get("expected_sector")
                if sector_mismatch or actual_tier != raw["expected_tier"]:
                    raise ValueError(
                        f"Security fixture {item['id']!r} resolved "
                        f"{actual_sector!r}/{actual_tier!r}"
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
            + ' "'
            + escape_lean_string(case["forbidden_sector"])
            + '"]'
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
                    + f' CatalogTier.{check["expected_tier"]} "'
                    + escape_lean_string(check["expected_tier_text"])
                    + '"'
                )
            elif check["operation"] == "market_cap":
                rendered_checks.append(
                    "CatalogCheck.marketCap " + cand + f" CatalogTier.{check['expected_tier']}"
                )
            else:
                rendered_checks.append(
                    "CatalogCheck.sector "
                    + cand
                    + ' "'
                    + escape_lean_string(check["expected_sector"])
                    + '"'
                )
        checks = "[" + ",\n      ".join(rendered_checks) + "]"
    return f"""theorem scenario_{symbol} :
    certifyCatalogCase sebiTopEquities
      {checks} = true := by decide
"""


def render_security_rust(symbol: str, case: dict) -> str:
    if case["kind"] == "integrity":
        body = "    portfolio_formal::scenarios::xray::check_catalog_integrity_case();\n"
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
#[kani::unwind({SINGLE_KERNEL_UNWIND})]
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
        expected_overlap = sum(min(row["weight_a"], row["weight_b"]) for row in expected_common)
        return {
            "kind": "overlap",
            "entries_a": entries_a,
            "entries_b": entries_b,
            "universe": list(range(len(stocks))),
            "expected_overlap": expected_overlap,
            "expected_common": expected_common,
            "expected_self": None,
        }
    if kind == "overlap_wrapper":

        def entries(raw: list[dict]) -> list[dict]:
            return [
                {"stock_id": int(entry["stock_id"]), "weight": scaled_int(entry["weight"], 4)}
                for entry in raw
            ]

        entries_a = entries(item["entries_a"])
        entries_b = entries(item["entries_b"])
        expected_common = [
            {
                "stock_id": int(row["stock_id"]),
                "weight_a": scaled_int(row["weight_a"], 4),
                "weight_b": scaled_int(row["weight_b"], 4),
            }
            for row in item["expected_common"]
        ]
        expected_self = (
            scaled_int(item["expected_self"], 4) if item.get("expected_self") is not None else None
        )
        return {
            "kind": "overlap",
            "entries_a": entries_a,
            "entries_b": entries_b,
            "universe": sorted({entry["stock_id"] for entry in entries_a + entries_b}),
            "expected_overlap": scaled_int(item["expected_overlap"], 4),
            "expected_common": expected_common,
            "expected_self": expected_self,
        }
    if kind == "allocation_suite":
        allocations = []
        for raw in item["allocations"]:
            components = [scaled_int(value, 2) for value in raw["components"]]
            total = sum(components)
            expected_percentages = [scaled_int(value, 2) for value in raw["expected"]]
            numerators = [value * total for value in expected_percentages]
            if any(value % 100 != 0 for value in numerators):
                raise ValueError(
                    f"Allocation fixture {item.get('id')!r} has a percentage that does "
                    "not produce an exact numerator for the component total"
                )
            allocations.append(
                {
                    "components": components,
                    "expected_percentages": expected_percentages,
                    "expected_numerators": [value // 100 for value in numerators],
                    "expected_denominator": total,
                }
            )
        aggregate = item["aggregate"]

        def weighted(raw: list[dict]) -> list[dict]:
            return [
                {
                    "value": scaled_int(entry["value"], 4),
                    "components": [scaled_int(value, 4) for value in entry["components"]],
                }
                for entry in raw
            ]

        return {
            "kind": "allocation_suite",
            "allocations": allocations,
            "asset_funds": weighted(aggregate["asset_funds"]),
            "expected_asset_allocation": [
                scaled_int(value, 4) for value in aggregate["expected_asset_allocation"]
            ],
            "market_cap_funds": weighted(aggregate["market_cap_funds"]),
            "expected_market_cap": [
                scaled_int(value, 4) for value in aggregate["expected_market_cap"]
            ],
        }
    if kind == "basis_points":
        return {
            "kind": "basis_points",
            "cases": [
                {
                    "weights": [scaled_int(value, 4) for value in raw["weights"]],
                    "total": int(raw["total"]),
                    "expected": [int(value) for value in raw["expected"]],
                }
                for raw in item["cases"]
            ],
        }
    if kind == "hierarchy_and_expense":
        projection = item["hierarchy_projection"]
        return {
            "kind": "hierarchy",
            "active_scheme_weights": [
                scaled_int(value, 2) for value in projection["active_scheme_weights"]
            ],
            "expected_root_bps": [int(value) for value in projection["expected_root_bps"]],
            "sector_weights": [scaled_int(value, 2) for value in projection["sector_weights"]],
            "expected_sector_bps": [int(value) for value in projection["expected_sector_bps"]],
        }
    raise ValueError(f"Unsupported X-Ray fixture kind: {kind!r}")


def render_xray_overlap_lean(symbol: str, case: dict) -> str:
    def entries_lean(rows: list[dict]) -> str:
        return (
            "["
            + ", ".join(
                f"{{ stockId := {row['stock_id']}, weight := {row['weight']} }}" for row in rows
            )
            + "]"
        )

    common = (
        "["
        + ", ".join(
            f"{{ stockId := {row['stock_id']}, weightA := {row['weight_a']}, "
            f"weightB := {row['weight_b']} }}"
            for row in case["expected_common"]
        )
        + "]"
    )
    universe = "[" + ", ".join(str(value) for value in case["universe"]) + "]"
    expected_self = "none" if case.get("expected_self") is None else f"some {case['expected_self']}"
    return f"""theorem scenario_{symbol} :
    certifyXrayCase
      (XrayCase.overlap
        {{ stockIds := {universe}
          entriesA := {entries_lean(case["entries_a"])}
          entriesB := {entries_lean(case["entries_b"])}
          expectedOverlap := {case["expected_overlap"]}
          expectedCommon := {common}
          expectedSelf := {expected_self} }}) = true := by decide
"""


def render_xray_hierarchy_lean(symbol: str, case: dict) -> str:
    def ints(values: list[int]) -> str:
        return "[" + ", ".join(str(value) for value in values) + "]"

    return f"""theorem scenario_{symbol} :
    certifyXrayCase
      (XrayCase.hierarchy
        {{ activeSchemeWeights := {ints(case["active_scheme_weights"])}
          expectedRootBps := {ints(case["expected_root_bps"])}
          sectorWeights := {ints(case["sector_weights"])}
          expectedSectorBps := {ints(case["expected_sector_bps"])} }}) = true := by decide
"""


def render_xray_overlap_rust(symbol: str, case: dict) -> str:
    def rows(entries: list[dict], weight_key: str) -> str:
        return ",\n".join(
            f"        portfolio_formal::scenarios::xray::WeightInput "
            f"{{ stock_id: {entry['stock_id']}, weight: {entry[weight_key]} }}"
            for entry in entries
        )

    common = ",\n".join(
        f"        portfolio_formal::scenarios::xray::CommonInput "
        f"{{ stock_id: {row['stock_id']}, weight_a: {row['weight_a']}, "
        f"weight_b: {row['weight_b']} }}"
        for row in case["expected_common"]
    )
    self_check_line = ""
    if case.get("expected_self") is not None:
        self_check_line = (
            "\n    portfolio_formal::scenarios::xray::check_overlap_self_case(\n"
            "        &entries_a,\n"
            f"        {case['expected_self']},\n"
            "    );"
        )
    return f"""#[rustfmt::skip]
#[kani::proof]
#[kani::unwind({SINGLE_KERNEL_UNWIND})]
fn scenario_{symbol}() {{
    let entries_a = [
{rows(case["entries_a"], "weight")}
    ];
    let entries_b = [
{rows(case["entries_b"], "weight")}
    ];
    let expected_common = [
{common}
    ];
    portfolio_formal::scenarios::xray::check_overlap_case(
        &entries_a,
        &entries_b,
        {case["expected_overlap"]},
        &expected_common,
    );{self_check_line}
}}
"""


def render_xray_allocation_suite_lean(symbol: str, case: dict) -> str:
    allocations = ",\n          ".join(
        f"{{ components := [{', '.join(str(v) for v in allocation['components'])}],\n"
        f"            expectedNumerators := [{', '.join(str(v) for v in allocation['expected_numerators'])}],\n"
        f"            expectedDenominator := {allocation['expected_denominator']} }}"
        for allocation in case["allocations"]
    )

    def weighted(entries: list[dict]) -> str:
        return (
            "["
            + ", ".join(
                f"{{ value := {entry['value']}, components := "
                f"[{', '.join(str(v) for v in entry['components'])}] }}"
                for entry in entries
            )
            + "]"
        )

    return f"""theorem scenario_{symbol} :
    certifyXrayCase
      (XrayCase.allocations
        [{allocations}]) = true ∧
    certifyXrayCase
      (XrayCase.aggregate
        {{ assetFunds := {weighted(case["asset_funds"])},
          expectedAssetAllocation := [{", ".join(str(v) for v in case["expected_asset_allocation"])}],
          marketCapFunds := {weighted(case["market_cap_funds"])},
          expectedMarketCap := [{", ".join(str(v) for v in case["expected_market_cap"])}] }}) = true := by decide
"""


def render_xray_allocation_suite_rust(symbol: str, case: dict) -> str:
    calls = []
    for allocation in case["allocations"]:
        components = ", ".join(str(v) for v in allocation["components"])
        expected = ", ".join(str(v) for v in allocation["expected_percentages"])
        calls.append(
            "    portfolio_formal::scenarios::xray::check_allocation_case(\n"
            f"        [{components}],\n"
            f"        &[{expected}],\n"
            "    );"
        )
    asset = ", ".join(
        f"({entry['value']}, [{', '.join(str(v) for v in entry['components'])}])"
        for entry in case["asset_funds"]
    )
    market = ", ".join(
        f"({entry['value']}, [{', '.join(str(v) for v in entry['components'])}])"
        for entry in case["market_cap_funds"]
    )
    calls.append(
        "    portfolio_formal::scenarios::xray::check_aggregate_case(\n"
        f"        &[{asset}],\n"
        f"        &[{', '.join(str(v) for v in case['expected_asset_allocation'])}],\n"
        f"        &[{market}],\n"
        f"        &[{', '.join(str(v) for v in case['expected_market_cap'])}],\n"
        "    );"
    )
    return f"""#[rustfmt::skip]
#[kani::proof]
#[kani::unwind({SINGLE_KERNEL_UNWIND})]
fn scenario_{symbol}() {{
{chr(10).join(calls)}
}}
"""


def render_xray_basis_points_lean(symbol: str, case: dict) -> str:
    rows = ",\n          ".join(
        f"{{ weights := [{', '.join(str(v) for v in row['weights'])}],\n"
        f"            total := {row['total']},\n"
        f"            expected := [{', '.join(str(v) for v in row['expected'])}] }}"
        for row in case["cases"]
    )
    return f"""theorem scenario_{symbol} :
    certifyXrayCase
      (XrayCase.basisPoints
        [{rows}]) = true := by decide
"""


def render_xray_basis_points_rust(symbol: str, case: dict) -> str:
    calls = []
    for row in case["cases"]:
        weights = ", ".join(str(v) for v in row["weights"])
        expected = ", ".join(str(v) for v in row["expected"])
        calls.append(
            "    portfolio_formal::scenarios::xray::check_basis_points_case(\n"
            f"        &[{weights}],\n"
            f"        {row['total']},\n"
            f"        &[{expected}],\n"
            "    );"
        )
    return f"""#[rustfmt::skip]
#[kani::proof]
#[kani::unwind({SINGLE_KERNEL_UNWIND})]
fn scenario_{symbol}() {{
{chr(10).join(calls)}
}}
"""


def render_xray_hierarchy_rust(symbol: str, case: dict) -> str:
    def ints(values: list[int]) -> str:
        return "[" + ", ".join(str(value) for value in values) + "]"

    return f"""#[rustfmt::skip]
#[kani::proof]
#[kani::unwind({SINGLE_KERNEL_UNWIND})]
fn scenario_{symbol}() {{
    portfolio_formal::scenarios::xray::check_hierarchy_case(
        &{ints(case["active_scheme_weights"])},
        &{ints(case["expected_root_bps"])},
        &{ints(case["sector_weights"])},
        &{ints(case["expected_sector_bps"])},
    );
}}
"""


ASSET_KIND_LEAN = {
    "MutualFund": "CrossDomain.AssetKind.mutualFund",
    "Stock": "CrossDomain.AssetKind.stock",
    "FixedDeposit": "CrossDomain.AssetKind.fixedDeposit",
    "Epf": "CrossDomain.AssetKind.epf",
    "Ppf": "CrossDomain.AssetKind.ppf",
    "Sgb": "CrossDomain.AssetKind.sgb",
    "PhysicalGold": "CrossDomain.AssetKind.physicalGold",
}

ASSET_KIND_RUST = {
    "MutualFund": "AssetKind::MutualFund",
    "Stock": "AssetKind::Stock",
    "FixedDeposit": "AssetKind::FixedDeposit",
    "Epf": "AssetKind::Epf",
    "Ppf": "AssetKind::Ppf",
    "Sgb": "AssetKind::Sgb",
    "PhysicalGold": "AssetKind::PhysicalGold",
}

CAS_TX_KIND_LEAN = {
    "REVERSAL": "CrossDomain.CasTxType.reversal",
    "STAMP_DUTY": "CrossDomain.CasTxType.stampDuty",
    "SWP": "CrossDomain.CasTxType.swp",
    "STP_IN": "CrossDomain.CasTxType.stpIn",
    "STP_OUT": "CrossDomain.CasTxType.stpOut",
    "SWITCH_IN": "CrossDomain.CasTxType.switchIn",
    "SWITCH_OUT": "CrossDomain.CasTxType.switchOut",
    "DIVIDEND_REINVEST": "CrossDomain.CasTxType.dividendReinvest",
    "DIVIDEND_PAYOUT": "CrossDomain.CasTxType.dividendPayout",
    "BONUS": "CrossDomain.CasTxType.bonus",
    "SIP": "CrossDomain.CasTxType.sip",
    "REDEMPTION": "CrossDomain.CasTxType.redemption",
    "PURCHASE": "CrossDomain.CasTxType.purchase",
    "OTHER": "CrossDomain.CasTxType.other",
}

CAS_TX_KIND_RUST = {
    "REVERSAL": "CasTxType::Reversal",
    "STAMP_DUTY": "CasTxType::StampDuty",
    "SWP": "CasTxType::Swp",
    "STP_IN": "CasTxType::StpIn",
    "STP_OUT": "CasTxType::StpOut",
    "SWITCH_IN": "CasTxType::SwitchIn",
    "SWITCH_OUT": "CasTxType::SwitchOut",
    "DIVIDEND_REINVEST": "CasTxType::DividendReinvest",
    "DIVIDEND_PAYOUT": "CasTxType::DividendPayout",
    "BONUS": "CasTxType::Bonus",
    "SIP": "CasTxType::Sip",
    "REDEMPTION": "CasTxType::Redemption",
    "PURCHASE": "CasTxType::Purchase",
    "OTHER": "CasTxType::Other",
}

PARITY_TX_TYPE = {
    "PURCHASE": "Purchase",
    "PURCHASE_SIP": "PurchaseSip",
    "REDEMPTION": "Redemption",
    "BUY": "Buy",
    "SELL": "Sell",
    "SWITCH_IN": "SwitchIn",
    "SWITCH_OUT": "SwitchOut",
    "DIVIDEND_PAYOUT": "DividendPayout",
    "DIVIDEND_REINVESTMENT": "DividendReinvestment",
    "REVERSAL": "Reversal",
    "STAMP_DUTY": "StampDuty",
    "OTHER": "Other",
}

LEAN_GUARD_DIRECTION = {
    "outflow": "CrossDomain.GuardDirection.outflow",
    "inflow": "CrossDomain.GuardDirection.inflow",
    "dividend_reinvestment": "CrossDomain.GuardDirection.dividendReinvestment",
}

RUST_GUARD_DIRECTION = {
    "outflow": "CashFlowDirection::Outflow",
    "inflow": "CashFlowDirection::Inflow",
    "dividend_reinvestment": "CashFlowDirection::DividendReinvestment",
}

LEAN_TIMELINE_WEEKDAY = {
    "Mon": "Timeline.Weekday.Mon",
    "Tue": "Timeline.Weekday.Tue",
    "Wed": "Timeline.Weekday.Wed",
    "Thu": "Timeline.Weekday.Thu",
    "Fri": "Timeline.Weekday.Fri",
    "Sat": "Timeline.Weekday.Sat",
    "Sun": "Timeline.Weekday.Sun",
}


def canonical_tax_kind(value: str) -> str:
    mapping = {
        "STCG": "Stcg",
        "LTCG": "Ltcg",
        "SLAB": "Slab",
        "Stcg": "Stcg",
        "Ltcg": "Ltcg",
        "Slab": "Slab",
    }
    if value not in mapping:
        raise ValueError(f"Unknown tax kind: {value!r}")
    return mapping[value]


def canonical_holding_kind(value: str) -> str:
    mapping = {
        "ShortTerm": "ShortTerm",
        "LongTerm": "LongTerm",
        "Short-Term": "ShortTerm",
        "Long-Term": "LongTerm",
    }
    if value not in mapping:
        raise ValueError(f"Unknown holding kind: {value!r}")
    return mapping[value]


def lean_asset_kind(value: str) -> str:
    if value not in ASSET_KIND_LEAN:
        raise ValueError(f"Unknown asset kind: {value!r}")
    return ASSET_KIND_LEAN[value]


def rust_asset_kind(value: str) -> str:
    if value not in ASSET_KIND_RUST:
        raise ValueError(f"Unknown asset kind: {value!r}")
    return ASSET_KIND_RUST[value]


def lean_bytes(name: str) -> str:
    return f'(CrossDomain.bytesOf "{escape_lean_string(name)}")'


def rust_bytes(name: str) -> str:
    if name.isascii():
        return f'b"{escape_rust_string(name)}"'
    encoded = ", ".join(str(byte) for byte in name.encode("utf-8"))
    return f"&[{encoded}]"


def lean_tx_record(tx: dict, indent: int) -> str:
    pad = " " * indent
    return (
        f"{{ date := {lean_date(tx['date'])}\n"
        f"{pad}  kind := KernelTxKind.{lean_fifo_kind(tx['kind'])}\n"
        f"{pad}  units := {tx['units']}\n"
        f"{pad}  amount := {tx['amount']}\n"
        f"{pad}  nav := {tx['nav']}\n"
        f"{pad}  balance := {tx['balance']} }}"
    )


def lean_tx_list(txs: list[dict], indent: int) -> str:
    if not txs:
        return "[]"
    pad = " " * indent
    body = (",\n" + pad + "  ").join(lean_tx_record(tx, indent + 2) for tx in txs)
    return f"[\n{pad}  {body}\n{pad}]"


def rust_tx_array(name: str, txs: list[dict]) -> list[str]:
    lines = [f"    let {name} = ["]
    for tx in txs:
        lines.append(
            "        KernelTransaction {\n"
            f"            date: {rust_date_inline(tx['date'])},\n"
            f"            kind: KernelTxKind::{tx['kind']},\n"
            f"            units: {tx['units']},\n"
            f"            amount: {tx['amount']},\n"
            f"            nav: {tx['nav']},\n"
            f"            balance: {tx['balance']},\n"
            "        },"
        )
    lines.append("    ];")
    return lines


def normalize_cross_tx(tx: dict, parity: bool = False) -> dict:
    if parity:
        tx_type = PARITY_TX_TYPE[tx["type"]]
        working = {
            "date": tx["date"],
            "tx_type": tx_type,
            "amount": tx["amount"],
            "units": tx["units"],
            "nav": tx["nav"],
            "balance": tx["balance"],
        }
    else:
        tx_type = tx["tx_type"]
        working = tx
    return {
        "date": parse_date(working["date"]),
        "kind": holdings_tx_kind(working),
        "units": scaled_int(working["units"], 4),
        "amount": scaled_int(working["amount"], 2),
        "nav": scaled_int(working["nav"], 4),
        "balance": scaled_int(working["balance"], 4),
        "direction": cash_flow_direction(tx_type),
    }


def exact_ratio(current_paise: int, invested_paise: int) -> tuple[int, int]:
    if invested_paise <= 0:
        return (0, 1)
    fraction = Fraction(current_paise - invested_paise, invested_paise)
    return (fraction.numerator, fraction.denominator)


def make_fifo_metrics_check(
    txs: list[dict],
    current_nav: str,
    expected_latest_units: str,
    expected_invested: str,
    expected_current: str,
    expected_total_gain: str,
    expected_lot_count: int,
) -> dict:
    invested_paise = scaled_int(expected_invested, 2)
    current_paise = scaled_int(expected_current, 2)
    ratio_num, ratio_den = exact_ratio(current_paise, invested_paise)
    return {
        "kind": "fifo_metrics",
        "transactions": txs,
        "current_nav": scaled_int(current_nav, 4),
        "expected_latest_units": scaled_int(expected_latest_units, 4),
        "expected_invested": invested_paise,
        "expected_current": current_paise,
        "expected_total_gain": scaled_int(expected_total_gain, 2),
        "expected_ratio_num": ratio_num,
        "expected_ratio_den": ratio_den,
        "expected_lot_count": expected_lot_count,
    }


def make_latest_units_check(txs: list[dict], expected_units: str) -> dict:
    return {
        "kind": "latest_units",
        "transactions": txs,
        "expected_latest_units": scaled_int(expected_units, 4),
    }


def make_metrics_tax_check(
    txs: list[dict],
    as_of_date: str,
    current_nav: str,
    tax_slab: str,
    asset_kind: str,
    asset_name: str,
    expected_estimated_tax: str,
    expected_post_tax_value: str,
    expected_post_tax_ratio_num: int,
    expected_post_tax_ratio_den: int,
) -> dict:
    return {
        "kind": "metrics_tax",
        "transactions": txs,
        "as_of_date": parse_date(as_of_date),
        "current_nav": scaled_int(current_nav, 4),
        "tax_slab": reduced_rate(tax_slab),
        "is_equity": is_equity_decision(asset_kind, asset_name),
        "expected_estimated_tax": scaled_int(expected_estimated_tax, 2),
        "expected_post_tax_value": scaled_int(expected_post_tax_value, 2),
        "expected_post_tax_ratio_num": expected_post_tax_ratio_num,
        "expected_post_tax_ratio_den": expected_post_tax_ratio_den,
    }


def make_guard_check(
    txs: list[dict],
    as_of_date: str,
    current_value: str,
    expected_holding_days: int,
    expected_total_invested: str,
    expected_total_redeemed: str,
    expected_decision: str,
) -> dict:
    return {
        "kind": "guard",
        "transactions": txs,
        "directions": [tx["direction"] for tx in txs],
        "as_of_date": parse_date(as_of_date),
        "current_value": scaled_int(current_value, 2),
        "expected_holding_days": expected_holding_days,
        "expected_total_invested": scaled_int(expected_total_invested, 2),
        "expected_total_redeemed": scaled_int(expected_total_redeemed, 2),
        "expected_decision": expected_decision,
    }


def make_realized_tax_check(
    txs: list[dict],
    asset_kind: str,
    asset_name: str,
    tax_slab: str,
    expected_total: str,
    expected_stcg: str | None = None,
    expected_ltcg: str | None = None,
    expected_slab: str | None = None,
) -> dict:
    return {
        "kind": "realized_tax",
        "transactions": txs,
        "is_equity": is_equity_decision(asset_kind, asset_name),
        "tax_slab": reduced_rate(tax_slab),
        "expected_total": scaled_int(expected_total, 2),
        "expected_stcg": None if expected_stcg is None else scaled_int(expected_stcg, 2),
        "expected_ltcg": None if expected_ltcg is None else scaled_int(expected_ltcg, 2),
        "expected_slab": None if expected_slab is None else scaled_int(expected_slab, 2),
    }


def make_gain_check(
    asset_kind: str,
    asset_name: str,
    buy_date: str,
    sell_date: str,
    units: str,
    buy_nav: str,
    sell_nav: str,
    tax_slab: str,
    grandfather_nav: str | None,
    transfer_expenses: str,
    is_bonus: bool,
    is_anchor: bool,
    expected_is_grandfathered: bool,
    expected_gross: str,
    expected_deemed_cost: str,
    expected_gain: str,
    expected_tax_before_cess: str,
    expected_cess: str,
    expected_estimated_tax: str,
    expected_holding_kind: str,
    expected_tax_kind: str,
    expected_section: str,
    expected_tax_rate: str,
) -> dict:
    return {
        "kind": "gain",
        "is_equity": is_equity_decision(asset_kind, asset_name),
        "buy_date": parse_date(buy_date),
        "sell_date": parse_date(sell_date),
        "units": scaled_int(units, 4),
        "buy_nav": scaled_int(buy_nav, 4),
        "sell_nav": scaled_int(sell_nav, 4),
        "tax_slab": reduced_rate(tax_slab),
        "grandfather_nav": None if grandfather_nav is None else scaled_int(grandfather_nav, 4),
        "transfer_expenses": scaled_int(transfer_expenses, 2),
        "is_bonus": bool(is_bonus),
        "is_anchor": bool(is_anchor),
        "expected_is_grandfathered": bool(expected_is_grandfathered),
        "expected_gross": scaled_int(expected_gross, 2),
        "expected_deemed_cost": scaled_int(expected_deemed_cost, 2),
        "expected_gain": scaled_int(expected_gain, 2),
        "expected_tax_before_cess": scaled_int(expected_tax_before_cess, 2),
        "expected_cess": scaled_int(expected_cess, 2),
        "expected_estimated_tax": scaled_int(expected_estimated_tax, 2),
        "expected_holding_kind": canonical_holding_kind(expected_holding_kind),
        "expected_tax_kind": canonical_tax_kind(expected_tax_kind),
        "expected_section": expected_section,
        "expected_tax_rate": reduced_rate(expected_tax_rate),
    }


def make_elss_check(
    asset_name: str,
    txs: list[dict],
    as_of_date: str,
    current_nav: str,
    expected_is_elss: bool,
    expected_total_units: str,
    expected_locked_units: str,
    expected_unlocked_units: str,
    first_sell_units: str,
    expected_first_allowed: bool,
    expected_first_estimated_value: str,
    second_sell_units: str,
    expected_second_allowed: bool,
) -> dict:
    return {
        "kind": "elss",
        "asset_name": asset_name,
        "transactions": txs,
        "as_of_date": parse_date(as_of_date),
        "current_nav": scaled_int(current_nav, 4),
        "expected_is_elss": bool(expected_is_elss),
        "expected_total_units": scaled_int(expected_total_units, 4),
        "expected_locked_units": scaled_int(expected_locked_units, 4),
        "expected_unlocked_units": scaled_int(expected_unlocked_units, 4),
        "first_sell_units": scaled_int(first_sell_units, 4),
        "expected_first_allowed": bool(expected_first_allowed),
        "expected_first_estimated_value": scaled_int(expected_first_estimated_value, 2),
        "second_sell_units": scaled_int(second_sell_units, 4),
        "expected_second_allowed": bool(expected_second_allowed),
    }


def make_classification_check(check: dict) -> dict:
    return {
        "kind": "classification",
        "is_equity": bool(check["is_equity"]),
        "buy_date": parse_date(check["buy_date"]),
        "sell_date": parse_date(check["sell_date"]),
        "tax_slab": reduced_rate(check["tax_slab"]),
        "expected_holding_kind": canonical_holding_kind(check["expected_holding_kind"]),
        "expected_tax_kind": canonical_tax_kind(check["expected_tax_kind"]),
        "expected_section": check["expected_section"],
        "expected_tax_rate": reduced_rate(check["expected_tax_rate"]),
        "expected_holding_days": int(check["expected_holding_days"]),
    }


def make_loss_set_off_check(item: dict) -> dict:
    return {
        "kind": "loss_set_off",
        "realized_stcg": scaled_int(item["realized_stcg"], 2),
        "realized_ltcg": scaled_int(item["realized_ltcg"], 2),
        "realized_slab": scaled_int(item["realized_slab"], 2),
        "expected_taxable_stcg": scaled_int(item["expected_taxable_stcg"], 2),
        "expected_taxable_ltcg": scaled_int(item["expected_taxable_ltcg"], 2),
        "expected_taxable_slab": scaled_int(item["expected_taxable_slab"], 2),
        "check_fy_helpers": bool(item.get("check_fy_helpers", False)),
    }


def make_asset_kind_check(kind: str, flags: dict) -> dict:
    return {
        "kind": "asset_kind",
        "asset_kind": kind,
        "expected_equity": bool(flags["expected_equity"]),
        "expected_alternative": bool(flags["expected_alternative"]),
        "expected_gold": bool(flags["expected_gold"]),
    }


NON_DOMESTIC_EQUITY_KEYWORDS = [
    "debt",
    "bond",
    "liquid",
    "gilt",
    "money market",
    "overnight",
    "floating rate",
    "banking & psu",
    "banking and psu",
    "dynamic bond",
    "credit risk",
    "conservative",
    "income",
    "duration",
    "treasury",
    "multi asset",
    "dynamic asset",
    "equity savings",
    "gold",
    "silver",
    "commodity",
    "fof",
    "fund of fund",
    "fund of funds",
    "international",
    "overseas",
    "global",
    "greater china",
    "emerging markets",
    "fang+",
    "hang seng",
    "nasdaq",
    "s&p 500",
    "us equity",
]


def domestic_equity_name_decision(name: str) -> bool:
    lower = name.strip().lower()
    return not any(keyword in lower for keyword in NON_DOMESTIC_EQUITY_KEYWORDS)


def is_equity_decision(kind: str, name: str) -> bool:
    if kind == "Stock":
        return True
    if kind == "MutualFund":
        return domestic_equity_name_decision(name)
    return False


def make_asset_equity_check(kind: str, name: str, expected: bool) -> dict:
    return {
        "kind": "asset_equity_decision",
        "asset_kind": kind,
        "name": name,
        "expected": bool(expected),
    }


def make_cas_tx_decision_check(raw: str, expected: str) -> dict:
    if expected not in CAS_TX_KIND_LEAN:
        raise ValueError(f"Unknown expected CAS transaction type: {expected!r}")
    return {
        "kind": "cas_tx_decision",
        "raw": raw,
        "expected": expected,
    }


def make_profile_deletion_check(item: dict) -> dict:
    profiles = item["profiles"]
    expected_index = item.get("expected_deleted_index")
    return {
        "kind": "profile_deletion",
        "profile_ids": [profile["id"] for profile in profiles],
        "user_ids": [profile["user_id"] for profile in profiles],
        "target_profile_id": item["target_profile_id"],
        "target_user_id": item["user_id"],
        "expected_deleted_index": expected_index,
        "expected_remaining_for_user": list(item.get("expected_remaining_for_user", [])),
        "expected_other_present": item["expected_other_present"],
    }


def mock_checks(item: dict) -> list[dict]:
    kind = item["kind"]
    if kind == "consolidation":
        folios = item["folios"]
        tx1 = [normalize_cross_tx(tx) for tx in folios[0]["transactions"]]
        tx2 = [normalize_cross_tx(tx) for tx in folios[1]["transactions"]]
        checks = [
            {
                "kind": "consolidation",
                "transactions1": tx1,
                "transactions2": tx2,
                "current_nav": scaled_int(item["current_nav"], 4),
                "expected_units1": scaled_int(folios[0]["expected_units"], 4),
                "expected_invested1": scaled_int(folios[0]["expected_invested"], 2),
                "expected_current1": scaled_int(folios[0]["expected_current"], 2),
                "expected_lot_count1": int(folios[0]["expected_lot_count"]),
                "expected_units2": scaled_int(folios[1]["expected_units"], 4),
                "expected_invested2": scaled_int(folios[1]["expected_invested"], 2),
                "expected_current2": scaled_int(folios[1]["expected_current"], 2),
                "expected_lot_count2": int(folios[1]["expected_lot_count"]),
                "expected_total_units": scaled_int(item["expected_consolidated_units"], 4),
                "expected_total_invested": scaled_int(item["expected_consolidated_invested"], 2),
                "expected_total_current": scaled_int(item["expected_consolidated_current"], 2),
                "expected_total_gain": scaled_int(item["expected_consolidated_gain"], 2),
            }
        ]
        if "tax_metrics" in item:
            tax = item["tax_metrics"]
            folio_index = int(tax.get("folio_index", 0))
            tax_txs = tx1 if folio_index == 0 else tx2
            checks.append(
                make_metrics_tax_check(
                    tax_txs,
                    tax["as_of_date"],
                    item["current_nav"],
                    tax["tax_slab"],
                    tax["asset_kind"],
                    tax["asset_name"],
                    tax["expected_estimated_tax"],
                    tax["expected_post_tax_value"],
                    int(tax["expected_post_tax_return_num"]),
                    int(tax["expected_post_tax_return_den"]),
                )
            )
        if "guard" in item:
            guard = item["guard"]
            folio_index = int(guard.get("folio_index", 0))
            guard_txs = tx1 if folio_index == 0 else tx2
            checks.append(
                make_guard_check(
                    guard_txs,
                    guard["as_of_date"],
                    item["folios"][folio_index]["expected_current"],
                    int(guard["expected_holding_days"]),
                    guard["expected_total_invested"],
                    guard["expected_total_redeemed"],
                    guard["expected_decision"],
                )
            )
        return checks
    if kind in {"metrics", "metrics_realized"}:
        txs = [normalize_cross_tx(tx) for tx in item["transactions"]]
        checks = [
            make_fifo_metrics_check(
                txs,
                item["current_nav"],
                item["expected_latest_units"],
                item["expected_invested"],
                item["expected_current"],
                item["expected_total_gain"],
                int(item["expected_lot_count"]),
            )
        ]
        if kind == "metrics_realized":
            checks.append(
                make_realized_tax_check(
                    txs,
                    item["asset_kind"],
                    item["asset_name"],
                    item["tax_slab"],
                    item["expected_realized_total"],
                )
            )
        if "asset_flags" in item:
            checks.append(make_asset_kind_check(item["asset_kind"], item["asset_flags"]))
        if "expected_is_equity" in item:
            checks.append(
                make_asset_equity_check(
                    item["asset_kind"], item["asset_name"], item["expected_is_equity"]
                )
            )
        return checks
    if kind == "profile_deletion":
        return [make_profile_deletion_check(item)]
    if kind == "gain":
        return [
            make_gain_check(
                item["asset_kind"],
                item["asset_name"],
                item["buy_date"],
                item["sell_date"],
                item["units"],
                item["buy_nav"],
                item["sell_nav"],
                item["tax_slab"],
                item["fmv_nav"],
                item["transfer_expenses"],
                item["is_bonus"],
                item["is_anchor"],
                item["expected_is_grandfathered"],
                item["expected_gross"],
                item["expected_deemed_cost"],
                item["expected_gain"],
                item["expected_tax_before_cess"],
                item["expected_cess"],
                item["expected_estimated_tax"],
                item["expected_holding_kind"],
                item["expected_tax_kind"],
                item["expected_section"],
                item["expected_tax_rate"],
            )
        ]
    if kind == "elss":
        txs = [normalize_cross_tx(tx) for tx in item["transactions"]]
        return [
            make_elss_check(
                item["asset_name"],
                txs,
                item["as_of_date"],
                item["current_nav"],
                item["expected_is_elss"],
                item["expected_total_units"],
                item["expected_locked_units"],
                item["expected_unlocked_units"],
                item["first_sell_units"],
                item["expected_first_allowed"],
                item["expected_first_estimated_value"],
                item["second_sell_units"],
                item["expected_second_allowed"],
            )
        ]
    if kind == "metrics_lifecycle":
        initial_txs = [normalize_cross_tx(tx) for tx in item["transactions"]]
        close = item["close_transaction"]["tx"]
        combined_txs = [normalize_cross_tx(tx) for tx in item["transactions"] + [close]]
        return [
            make_latest_units_check(initial_txs, item["expected_initial_units"]),
            make_fifo_metrics_check(
                combined_txs,
                item["current_nav_after_close"],
                item["expected_latest_units"],
                item["expected_invested"],
                item["expected_current"],
                item["expected_total_gain"],
                int(item["expected_lot_count"]),
            ),
        ]
    raise ValueError(f"Unsupported mock case kind: {kind!r}")


def defensive_checks(item: dict) -> list[dict]:
    kind = item["kind"]
    if kind == "classification_sequence":
        return [make_classification_check(check) for check in item["checks"]]
    if kind == "equity_decisions":
        return [
            make_asset_equity_check(item["asset_kind"], check["name"], check["expected"])
            for check in item["checks"]
        ]
    if kind == "gain":
        return [
            make_gain_check(
                item["asset_kind"],
                item["asset_name"],
                item["buy_date"],
                item["sell_date"],
                item["units"],
                item["buy_nav"],
                item["sell_nav"],
                item["tax_slab"],
                item["fmv_nav"],
                item["transfer_expenses"],
                item["is_bonus"],
                item["is_anchor"],
                item["expected_is_grandfathered"],
                item["expected_gross"],
                item["expected_deemed_cost"],
                item["expected_gain"],
                item["expected_tax_before_cess"],
                item["expected_cess"],
                item["expected_estimated_tax"],
                item["expected_holding_kind"],
                item["expected_tax_kind"],
                item["expected_section"],
                item["expected_tax_rate"],
            )
        ]
    if kind == "loss_set_off":
        return [make_loss_set_off_check(item)]
    if kind == "cas_tx_decisions":
        return [
            make_cas_tx_decision_check(check["raw"], check["expected"]) for check in item["checks"]
        ]
    if kind == "classification_parser_insights":
        checks = [
            {
                "kind": "domestic_equity_decision",
                "name": check["name"],
                "expected": bool(check["expected"]),
            }
            for check in item["equity_checks"]
        ]
        checks.extend(
            make_cas_tx_decision_check(check["raw"], check["expected"])
            for check in item["cas_tx_checks"]
        )
        insight = item["insight_input"]
        expected = item["expected_insights"]
        pct_value = Fraction(str(insight["max_single_stock_pct"]))
        checks.append(
            {
                "kind": "insight",
                "regular_plan_positive": Fraction(str(insight["regular_plan_value"])) > 0,
                "savings_positive": Fraction(str(insight["potential_annual_ter_savings"])) > 0,
                "max_single_stock_pct": float(pct_value),
                "max_single_stock_pct_tenths": int(pct_value * 10),
                "active_scheme_count": int(insight["active_scheme_count"]),
                "expected_regular_drag": bool(expected["regular_drag"]),
                "expected_single_stock_concentration": bool(expected["single_stock_concentration"]),
                "expected_scheme_proliferation": bool(expected["scheme_proliferation"]),
            }
        )
        return checks
    if kind == "tax_rules_defensive":
        checks = [
            {
                "kind": "elss_scheme_decision",
                "asset_kind": check["asset_kind"],
                "name": check["name"],
                "expected": bool(check["expected"]),
            }
            for check in item["elss_scheme_checks"]
        ]
        checks.extend(
            {
                "kind": "lot_lock",
                "purchase_date": parse_date(check["purchase_date"]),
                "as_of_date": parse_date(check["as_of_date"]),
                "expected": bool(check["expected_locked"]),
            }
            for check in item["lot_lock_checks"]
        )
        allocation = item["allocation"]
        checks.append(
            {
                "kind": "allocation",
                "components": [int(value) for value in allocation["components"]],
                "expected_numerators": [int(value) for value in allocation["expected_numerators"]],
                "expected_denominator": int(allocation["expected_denominator"]),
                "expected_total_numerator": int(allocation["expected_total_numerator"]),
            }
        )
        exit_checks = []
        for check in item["exit_load_checks"]:
            exit_checks.append(
                {
                    "category": check["category"],
                    "buy_date": parse_date(check["buy_date"]),
                    "sell_date": parse_date(check["sell_date"]),
                    "value": scaled_int(check["value"], 2),
                    "override_rate": None,
                    "expected_load": scaled_int(check["expected_load"], 2),
                }
            )
        checks.append({"kind": "exit_load_list", "checks": exit_checks})
        return checks
    raise ValueError(f"Unsupported defensive case kind: {kind!r}")


def normalize_stock_name(name: str) -> str:
    cleaned = "".join(ch.upper() if ch.isalnum() and ch.isascii() else " " for ch in name)
    stop_words = {
        "LIMITED",
        "LTD",
        "CORP",
        "CORPORATION",
        "INC",
        "PVT",
        "EQUITY",
        "HOLDING",
        "HOLDINGS",
        "COMPANY",
        "CO",
    }
    tokens = [token for token in cleaned.split() if token not in stop_words]
    if tokens:
        return " ".join(tokens)
    return " ".join(cleaned.split())


def parity_metrics_checks(
    txs: list[dict], current_nav: str, expected: dict, lot_count: int
) -> list[dict]:
    checks = [
        make_fifo_metrics_check(
            txs,
            current_nav,
            expected["total_units"]
            if "total_units" in expected
            else expected["latest_units"]
            if "latest_units" in expected
            else expected["remaining_units"],
            expected["invested_amount"],
            expected["current_value"],
            expected["total_gain"],
            lot_count,
        )
    ]
    return checks


def parity_checks(item: dict) -> list[dict]:
    category = item["category"]
    inputs = item["inputs"]
    expected = item["expected"]
    if category == "scheme_consolidation":
        folios = inputs["folios"]
        tx1 = [normalize_cross_tx(tx, parity=True) for tx in folios[0]["transactions"]]
        tx2 = [normalize_cross_tx(tx, parity=True) for tx in folios[1]["transactions"]]
        return [
            {
                "kind": "consolidation",
                "transactions1": tx1,
                "transactions2": tx2,
                "current_nav": scaled_int(inputs["current_nav"], 4),
                "expected_units1": scaled_int(expected["folio_1_units"], 4),
                "expected_invested1": scaled_int(expected["folio_1_invested"], 2),
                "expected_current1": scaled_int(expected["folio_1_current_value"], 2),
                "expected_lot_count1": 2,
                "expected_units2": scaled_int(expected["folio_2_units"], 4),
                "expected_invested2": scaled_int(expected["folio_2_invested"], 2),
                "expected_current2": scaled_int(expected["folio_2_current_value"], 2),
                "expected_lot_count2": 1,
                "expected_total_units": scaled_int(expected["consolidated_total_units"], 4),
                "expected_total_invested": scaled_int(expected["consolidated_invested_amount"], 2),
                "expected_total_current": scaled_int(expected["consolidated_current_value"], 2),
                "expected_total_gain": scaled_int(expected["consolidated_total_gain"], 2),
            }
        ]
    if category == "zero_holding_fund":
        txs = [normalize_cross_tx(tx, parity=True) for tx in inputs["transactions"]]
        checks = [
            make_fifo_metrics_check(
                txs,
                inputs["current_nav"],
                expected["latest_units"],
                expected["invested_amount"],
                expected["current_value"],
                expected["total_gain"],
                0,
            ),
            make_realized_tax_check(
                txs,
                "MutualFund",
                inputs["asset_name"],
                inputs["tax_slab"],
                expected["realized_gain_total"],
                expected.get("realized_stcg"),
                expected.get("realized_ltcg"),
                None,
            ),
        ]
        return checks
    if category == "partial_redemption":
        txs = [normalize_cross_tx(tx, parity=True) for tx in inputs["transactions"]]
        return [
            make_fifo_metrics_check(
                txs,
                inputs["current_nav"],
                expected["remaining_units"],
                expected["invested_amount"],
                expected["current_value"],
                expected["total_gain"],
                1,
            ),
            make_realized_tax_check(
                txs,
                "MutualFund",
                inputs["asset_name"],
                "0.30",
                expected["realized_gain_total"],
            ),
        ]
    if category == "section_112a_grandfathering":
        return [
            make_gain_check(
                "MutualFund",
                inputs["asset_name"],
                inputs["buy_date"],
                inputs["sell_date"],
                inputs["sell_units"],
                inputs["buy_nav"],
                inputs["sell_nav"],
                inputs["tax_slab"],
                inputs["grandfather_nav"],
                "0",
                False,
                False,
                expected["is_grandfathered"],
                expected["gross_consideration"],
                expected["deemed_cost_of_acquisition"],
                expected["gain"],
                expected["tax_before_cess"],
                expected["cess"],
                expected["estimated_tax"],
                "LongTerm",
                canonical_tax_kind(expected["tax_type"]),
                expected["tax_section"],
                expected["tax_rate"],
            )
        ]
    if category == "elss_3yr_lockin":
        txs = [normalize_cross_tx(tx, parity=True) for tx in inputs["transactions"]]
        return [
            make_elss_check(
                inputs["asset_name"],
                txs,
                inputs["as_of_date"],
                inputs["current_nav"],
                expected["is_elss"],
                expected["total_units"],
                expected["locked_units"],
                expected["unlocked_units"],
                "500",
                expected["sell_500_allowed"],
                expected["sell_500_estimated_value"],
                "700",
                expected["sell_700_allowed"],
            )
        ]
    if category == "alternative_assets_gold":
        txs = [normalize_cross_tx(tx, parity=True) for tx in inputs["transactions"]]
        return [
            make_fifo_metrics_check(
                txs,
                inputs["current_price"],
                expected["units"],
                expected["invested_amount"],
                expected["current_value"],
                expected["total_gain"],
                1,
            ),
            make_asset_kind_check(
                "Sgb",
                {
                    "expected_equity": False,
                    "expected_alternative": expected["is_alternative"],
                    "expected_gold": expected["is_gold"],
                },
            ),
        ]
    if category == "debt_fund_slab_tax":
        return [
            make_gain_check(
                "MutualFund",
                inputs["asset_name"],
                inputs["buy_date"],
                inputs["sell_date"],
                inputs["sell_units"],
                inputs["buy_nav"],
                inputs["sell_nav"],
                inputs["tax_slab"],
                None,
                "0",
                False,
                False,
                expected["is_grandfathered"],
                expected["gross_consideration"],
                expected["cost_of_acquisition"],
                expected["gain"],
                expected["tax_before_cess"],
                expected["cess"],
                expected["estimated_tax"],
                canonical_holding_kind(expected["holding_type"]),
                canonical_tax_kind(expected["tax_type"]),
                expected["section"],
                expected["tax_rate"],
            )
        ]
    if category == "multi_year_sip_xirr":
        txs = [normalize_cross_tx(tx, parity=True) for tx in inputs["transactions"]]
        checks = parity_metrics_checks(txs, inputs["current_nav"], expected, 3)
        as_of = parse_date(inputs["as_of_date"])
        first_date = min(tx["date"] for tx in txs)
        last_date = max(tx["date"] for tx in txs)
        current_paise = scaled_int(expected["current_value"], 2)
        if current_paise > 0 and as_of > last_date:
            last_date = as_of
        holding_days = (date(*last_date) - date(*first_date)).days
        total_invested = 0
        total_redeemed = 0
        for tx, raw in zip(txs, inputs["transactions"]):
            direction = cash_flow_direction(PARITY_TX_TYPE[raw["type"]])
            if direction == "outflow":
                total_invested += abs(tx["amount"])
            elif direction == "inflow":
                total_redeemed += abs(tx["amount"])
        total_redeemed += current_paise
        checks.append(
            make_guard_check(
                txs,
                inputs["as_of_date"],
                expected["current_value"],
                holding_days,
                str(Fraction(total_invested, 100)),
                str(Fraction(total_redeemed, 100)),
                "annualized",
            )
        )
        return checks
    if category == "fund_overlap":

        def fund_entries(fund: dict) -> list[dict]:
            result = []
            for holding in fund["holdings"]:
                result.append(
                    {
                        "normalized": normalize_stock_name(holding["name"]),
                        "weight": scaled_int(holding["weight"], 4),
                    }
                )
            return result

        entries_a = fund_entries(inputs["fund_a"])
        entries_b = fund_entries(inputs["fund_b"])
        ordered_names = []
        for entry in entries_a + entries_b:
            if entry["normalized"] not in ordered_names:
                ordered_names.append(entry["normalized"])
        id_by_name = {name: index for index, name in enumerate(ordered_names)}
        a_rows = [
            {"stock_id": id_by_name[entry["normalized"]], "weight": entry["weight"]}
            for entry in entries_a
        ]
        b_rows = [
            {"stock_id": id_by_name[entry["normalized"]], "weight": entry["weight"]}
            for entry in entries_b
        ]
        expected_common_names = [
            normalize_stock_name(stock["name"]) for stock in expected["common_stocks"]
        ]
        common_rows = []
        overlap = 0
        for name in expected_common_names:
            stock_id = id_by_name[name]
            weight_a = sum(row["weight"] for row in a_rows if row["stock_id"] == stock_id)
            weight_b = sum(row["weight"] for row in b_rows if row["stock_id"] == stock_id)
            overlap += min(weight_a, weight_b)
            common_rows.append({"stock_id": stock_id, "weight_a": weight_a, "weight_b": weight_b})
        fixture_overlap = scaled_int(expected["overlap_percentage"], 4)
        if overlap != fixture_overlap:
            raise ValueError(f"Parity overlap fixture mismatch: {overlap} != {fixture_overlap}")
        return [
            {
                "kind": "overlap",
                "stock_ids": list(range(len(ordered_names))),
                "entries_a": a_rows,
                "entries_b": b_rows,
                "expected_overlap": overlap,
                "expected_common": common_rows,
            }
        ]
    if category == "post_tax_xirr_and_unrealized_tax":
        txs = [normalize_cross_tx(tx, parity=True) for tx in inputs["transactions"]]
        units = inputs["transactions"][-1]["balance"]
        checks = [
            make_fifo_metrics_check(
                txs,
                inputs["current_nav"],
                units,
                expected["invested_amount"],
                expected["current_value"],
                expected["total_gain"],
                1,
            )
        ]
        current_paise = scaled_int(expected["current_value"], 2)
        invested_paise = scaled_int(expected["invested_amount"], 2)
        tax_paise = scaled_int(expected["estimated_tax"], 2)
        post_tax_paise = current_paise - tax_paise
        post_num, post_den = exact_ratio(post_tax_paise, invested_paise)
        checks.append(
            make_metrics_tax_check(
                txs,
                inputs["as_of_date"],
                inputs["current_nav"],
                inputs["tax_slab"],
                "MutualFund",
                inputs["asset_name"],
                expected["estimated_tax"],
                str(Fraction(post_tax_paise, 100)),
                post_num,
                post_den,
            )
        )
        as_of = parse_date(inputs["as_of_date"])
        first_date = min(tx["date"] for tx in txs)
        last_date = max(max(tx["date"] for tx in txs), as_of)
        holding_days = (date(*last_date) - date(*first_date)).days
        total_invested = 0
        total_redeemed = 0
        for tx, raw in zip(txs, inputs["transactions"]):
            direction = cash_flow_direction(PARITY_TX_TYPE[raw["type"]])
            if direction == "outflow":
                total_invested += abs(tx["amount"])
            elif direction == "inflow":
                total_redeemed += abs(tx["amount"])
        total_redeemed += current_paise
        checks.append(
            make_guard_check(
                txs,
                inputs["as_of_date"],
                expected["current_value"],
                holding_days,
                str(Fraction(total_invested, 100)),
                str(Fraction(total_redeemed, 100)),
                "annualized",
            )
        )
        return checks
    raise ValueError(f"Unsupported parity category: {category!r}")


def timeline_checks(item: dict) -> list[dict]:
    today = parse_date(item["today"])
    checks = []
    for check in item["checks"]:
        checks.append(
            {
                "kind": "checkpoint",
                "date": parse_date(check["date"]),
                "today": today,
                "expected_without_transaction": bool(
                    check["expected_checkpoint_without_transaction"]
                ),
                "expected_with_transaction": bool(check["expected_checkpoint_with_transaction"]),
                "expected_is_first": bool(check["expected_is_first"]),
                "expected_is_last": bool(check["expected_is_last"]),
                "expected_weekday": check["expected_weekday"],
            }
        )
    return checks


def render_lean_tx_inline(txs: list[dict], indent: int) -> str:
    return lean_tx_list(txs, indent)


def render_cross_lean_atom(check: dict) -> str:
    kind = check["kind"]
    if kind == "consolidation":
        return f"""CrossDomain.certifyConsolidationCase
      {{ transactions1 := {lean_tx_list(check["transactions1"], 4)}
        transactions2 := {lean_tx_list(check["transactions2"], 4)}
        currentNav := {check["current_nav"]}
        expectedUnits1 := {check["expected_units1"]}
        expectedInvested1 := {check["expected_invested1"]}
        expectedCurrent1 := {check["expected_current1"]}
        expectedLotCount1 := {check["expected_lot_count1"]}
        expectedUnits2 := {check["expected_units2"]}
        expectedInvested2 := {check["expected_invested2"]}
        expectedCurrent2 := {check["expected_current2"]}
        expectedLotCount2 := {check["expected_lot_count2"]}
        expectedTotalUnits := {check["expected_total_units"]}
        expectedTotalInvested := {check["expected_total_invested"]}
        expectedTotalCurrent := {check["expected_total_current"]}
        expectedTotalGain := {check["expected_total_gain"]} }}"""
    if kind == "latest_units":
        return f"""CrossDomain.certifyLatestUnitsCase
      {{ transactions := {lean_tx_list(check["transactions"], 4)}
        expectedLatestUnits := {check["expected_latest_units"]} }}"""
    if kind == "fifo_metrics":
        return f"""CrossDomain.certifyFifoMetricsCase
      {{ transactions := {lean_tx_list(check["transactions"], 4)}
        currentNav := {check["current_nav"]}
        expectedLatestUnits := {check["expected_latest_units"]}
        expectedInvested := {check["expected_invested"]}
        expectedCurrent := {check["expected_current"]}
        expectedTotalGain := {check["expected_total_gain"]}
        expectedRatioNum := {check["expected_ratio_num"]}
        expectedRatioDen := {check["expected_ratio_den"]}
        expectedLotCount := {check["expected_lot_count"]} }}"""
    if kind == "metrics_tax":
        return f"""CrossDomain.certifyMetricsTaxCase
      {{ transactions := {lean_tx_list(check["transactions"], 4)}
        asOf := {lean_date(check["as_of_date"])}
        currentNav := {check["current_nav"]}
        taxSlab := {lean_rate(*check["tax_slab"])}
        isEquity := {lean_bool(check["is_equity"])}
        expectedEstimatedTax := {check["expected_estimated_tax"]}
        expectedPostTaxValue := {check["expected_post_tax_value"]}
        expectedPostTaxRatioNum := {check["expected_post_tax_ratio_num"]}
        expectedPostTaxRatioDen := {check["expected_post_tax_ratio_den"]} }}"""
    if kind == "guard":
        directions = ", ".join(LEAN_GUARD_DIRECTION[direction] for direction in check["directions"])
        return f"""CrossDomain.certifyGuardCase
      {{ transactions := {lean_tx_list(check["transactions"], 4)}
        directions := [{directions}]
        asOf := {lean_date(check["as_of_date"])}
        currentValue := {check["current_value"]}
        expectedHoldingDays := {check["expected_holding_days"]}
        expectedTotalInvested := {check["expected_total_invested"]}
        expectedTotalRedeemed := {check["expected_total_redeemed"]}
        expectedDecision := {LEAN_XIRR_DECISION[check["expected_decision"]]} }}"""
    if kind == "realized_tax":

        def optional_int(value: object) -> str:
            return "none" if value is None else f"some ({value})"

        return f"""CrossDomain.certifyRealizedTaxCase
      {{ transactions := {lean_tx_list(check["transactions"], 4)}
        isEquity := {lean_bool(check["is_equity"])}
        taxSlab := {lean_rate(*check["tax_slab"])}
        expectedTotal := {check["expected_total"]}
        expectedStcg := {optional_int(check["expected_stcg"])}
        expectedLtcg := {optional_int(check["expected_ltcg"])}
        expectedSlab := {optional_int(check["expected_slab"])} }}"""
    if kind == "gain":
        return f"""CrossDomain.certifyGainCase
      {{ isEquity := {lean_bool(check["is_equity"])}
        buyDate := {lean_date(check["buy_date"])}
        sellDate := {lean_date(check["sell_date"])}
        units := {check["units"]}
        buyNav := {check["buy_nav"]}
        sellNav := {check["sell_nav"]}
        taxSlab := {lean_rate(*check["tax_slab"])}
        grandfatherNav := {lean_optional_nav(check["grandfather_nav"])}
        transferExpenses := {check["transfer_expenses"]}
        isBonus := {lean_bool(check["is_bonus"])}
        isAnchor := {lean_bool(check["is_anchor"])}
        expectedIsGrandfathered := {lean_bool(check["expected_is_grandfathered"])}
        expectedGross := {check["expected_gross"]}
        expectedDeemedCost := {check["expected_deemed_cost"]}
        expectedGain := {check["expected_gain"]}
        expectedTaxBeforeCess := {check["expected_tax_before_cess"]}
        expectedCess := {check["expected_cess"]}
        expectedEstimatedTax := {check["expected_estimated_tax"]}
        expectedHoldingKind := HoldingKind.{check["expected_holding_kind"]}
        expectedTaxKind := {lean_tax_kind(check["expected_tax_kind"])}
        expectedSection := {lean_section_kind(check["expected_section"])}
        expectedTaxRate := {lean_rate(*check["expected_tax_rate"])} }}"""
    if kind == "elss":
        return f"""CrossDomain.certifyElssCase
      {{ assetName := {lean_bytes(check["asset_name"])}
        transactions := {lean_tx_list(check["transactions"], 4)}
        asOf := {lean_date(check["as_of_date"])}
        currentNav := {check["current_nav"]}
        expectedIsElss := {lean_bool(check["expected_is_elss"])}
        expectedTotalUnits := {check["expected_total_units"]}
        expectedLockedUnits := {check["expected_locked_units"]}
        expectedUnlockedUnits := {check["expected_unlocked_units"]}
        firstSellUnits := {check["first_sell_units"]}
        expectedFirstAllowed := {lean_bool(check["expected_first_allowed"])}
        expectedFirstEstimatedValue := {check["expected_first_estimated_value"]}
        secondSellUnits := {check["second_sell_units"]}
        expectedSecondAllowed := {lean_bool(check["expected_second_allowed"])} }}"""
    if kind == "asset_kind":
        return (
            "CrossDomain.certifyAssetKindCase "
            f"{lean_asset_kind(check['asset_kind'])} "
            f"{lean_bool(check['expected_equity'])} "
            f"{lean_bool(check['expected_alternative'])} "
            f"{lean_bool(check['expected_gold'])}"
        )
    if kind == "asset_equity_decision":
        return (
            "CrossDomain.certifyAssetEquityDecision "
            f"{lean_asset_kind(check['asset_kind'])} "
            f"{lean_bytes(check['name'])} {lean_bool(check['expected'])}"
        )
    if kind == "elss_scheme_decision":
        return (
            "CrossDomain.certifyElssSchemeDecision "
            f"{lean_asset_kind(check['asset_kind'])} "
            f"{lean_bytes(check['name'])} {lean_bool(check['expected'])}"
        )
    if kind == "cas_tx_decision":
        return (
            f"CrossDomain.certifyCasTxTypeDecision ({lean_bytes(check['raw'])}) "
            f"{CAS_TX_KIND_LEAN[check['expected']]}"
        )
    if kind == "domestic_equity_decision":
        return (
            f"CrossDomain.certifyDomesticEquityDecision ({lean_bytes(check['name'])}) "
            f"{lean_bool(check['expected'])}"
        )
    if kind == "insight":
        single_stock_concentration = lean_bool(check["expected_single_stock_concentration"])
        return f"""CrossDomain.certifyInsightCase
      {{ regularPlanPositive := {lean_bool(check["regular_plan_positive"])}
        savingsPositive := {lean_bool(check["savings_positive"])}
        maxSingleStockPctTenths := {check["max_single_stock_pct_tenths"]}
        activeSchemeCount := {check["active_scheme_count"]}
        expectedRegularDrag := {lean_bool(check["expected_regular_drag"])}
        expectedSingleStockConcentration := {single_stock_concentration}
        expectedSchemeProliferation := {lean_bool(check["expected_scheme_proliferation"])} }}"""
    if kind == "profile_deletion":

        def bytes_list(values: list[str]) -> str:
            return "[" + ", ".join(lean_bytes(value) for value in values) + "]"

        expected_index = check["expected_deleted_index"]
        index_expr = "none" if expected_index is None else f"some {int(expected_index)}"
        return f"""CrossDomain.certifyProfileDeletionCase
      {{ profileIds := {bytes_list(check["profile_ids"])}
        userIds := {bytes_list(check["user_ids"])}
        targetProfileId := {lean_bytes(check["target_profile_id"])}
        targetUserId := {lean_bytes(check["target_user_id"])}
        expectedDeletedIndex := {index_expr}
        expectedRemainingForUser := {bytes_list(check["expected_remaining_for_user"])}
        expectedOtherPresentId := {lean_bytes(check["expected_other_present"])} }}"""
    if kind == "classification":
        return f"""certifyClassificationCase
      {{ isEquity := {lean_bool(check["is_equity"])}
        buyDate := {lean_date(check["buy_date"])}
        sellDate := {lean_date(check["sell_date"])}
        taxSlab := {lean_rate(*check["tax_slab"])}
        expectedHoldingKind := HoldingKind.{check["expected_holding_kind"]}
        expectedTaxKind := {lean_tax_kind(check["expected_tax_kind"])}
        expectedSectionKind := {lean_section_kind(check["expected_section"])}
        expectedTaxRate := {lean_rate(*check["expected_tax_rate"])}
        expectedHoldingDays := {check["expected_holding_days"]} }}"""
    if kind == "loss_set_off":
        return f"""certifyLossSetOffCase
      {{ realizedStcg := {check["realized_stcg"]}
        realizedLtcg := {check["realized_ltcg"]}
        realizedSlab := {check["realized_slab"]}
        expectedTaxableStcg := {check["expected_taxable_stcg"]}
        expectedTaxableLtcg := {check["expected_taxable_ltcg"]}
        expectedTaxableSlab := {check["expected_taxable_slab"]}
        checkFyHelpers := {lean_bool(check["check_fy_helpers"])} }}"""
    if kind == "overlap":
        entries_a = (
            "["
            + ", ".join(
                f"{{ stockId := {row['stock_id']}, weight := {row['weight']} }}"
                for row in check["entries_a"]
            )
            + "]"
        )
        entries_b = (
            "["
            + ", ".join(
                f"{{ stockId := {row['stock_id']}, weight := {row['weight']} }}"
                for row in check["entries_b"]
            )
            + "]"
        )
        common = (
            "["
            + ", ".join(
                f"{{ stockId := {row['stock_id']}, weightA := {row['weight_a']}, "
                f"weightB := {row['weight_b']} }}"
                for row in check["expected_common"]
            )
            + "]"
        )
        stock_ids = "[" + ", ".join(str(value) for value in check["stock_ids"]) + "]"
        return f"""certifyXrayCase
      (XrayCase.overlap
        {{ stockIds := {stock_ids}
          entriesA := {entries_a}
          entriesB := {entries_b}
          expectedOverlap := {check["expected_overlap"]}
          expectedCommon := {common} }})"""
    if kind == "allocation":
        components = "[" + ", ".join(str(v) for v in check["components"]) + "]"
        expected_numerators = "[" + ", ".join(str(v) for v in check["expected_numerators"]) + "]"
        return f"""certifyXrayCase
      (XrayCase.allocation
        {{ components := {components}
          expectedNumerators := {expected_numerators}
          expectedDenominator := {check["expected_denominator"]} }})"""
    if kind == "exit_load_list":
        rows = []
        for entry in check["checks"]:
            fields = [
                ("category", lean_exit_category(entry["category"])),
                ("buyDate", lean_date(entry["buy_date"])),
                ("sellDate", lean_date(entry["sell_date"])),
                ("value", str(entry["value"])),
                ("overrideRate", lean_optional_rate(entry["override_rate"])),
                ("expectedLoad", str(entry["expected_load"])),
            ]
            rendered = ", ".join(f"{name} := {value}" for name, value in fields)
            rows.append(f"          {{ {rendered} }}")
        body = ",\n".join(rows)
        return f"""certifyRulesCase
      (RulesCase.exitLoad [
{body}
      ])"""
    if kind == "lot_lock":
        return (
            "CrossDomain.certifyLotLockDecision "
            f"{lean_date(check['purchase_date'])} "
            f"{lean_date(check['as_of_date'])} "
            f"{lean_bool(check['expected'])}"
        )
    raise ValueError(f"Unsupported cross-domain check kind: {kind!r}")


def render_cross_rust_check(check: dict, statements: list[str], counter: list[int]) -> None:
    kind = check["kind"]

    def next_tx_var(txs: list[dict]) -> str:
        name = f"tx_{counter[0]}"
        counter[0] += 1
        statements.extend(rust_tx_array(name, txs))
        return name

    if kind == "consolidation":
        tx1 = next_tx_var(check["transactions1"])
        tx2 = next_tx_var(check["transactions2"])
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_consolidation_case(
        &{tx1},
        &{tx2},
        {check["current_nav"]},
        {check["expected_units1"]},
        {check["expected_invested1"]},
        {check["expected_current1"]},
        {check["expected_lot_count1"]},
        {check["expected_units2"]},
        {check["expected_invested2"]},
        {check["expected_current2"]},
        {check["expected_lot_count2"]},
        {check["expected_total_units"]},
        {check["expected_total_invested"]},
        {check["expected_total_current"]},
        {check["expected_total_gain"]},
    );"""
        )
    elif kind == "latest_units":
        tx = next_tx_var(check["transactions"])
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_latest_units_case(
        &{tx},
        {check["expected_latest_units"]},
    );"""
        )
    elif kind == "fifo_metrics":
        tx = next_tx_var(check["transactions"])
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_fifo_metrics_case(
        &{tx},
        {check["current_nav"]},
        {check["expected_latest_units"]},
        {check["expected_invested"]},
        {check["expected_current"]},
        {check["expected_total_gain"]},
        {check["expected_ratio_num"]},
        {check["expected_ratio_den"]},
        {check["expected_lot_count"]},
    );"""
        )
    elif kind == "metrics_tax":
        tx = next_tx_var(check["transactions"])
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_metrics_tax_case(
        &{tx},
        {rust_date_inline(check["as_of_date"])},
        {check["current_nav"]},
        {rust_rate_inline(check["tax_slab"])},
        {rust_bool(check["is_equity"])},
        {check["expected_estimated_tax"]},
        {check["expected_post_tax_value"]},
        {check["expected_post_tax_ratio_num"]},
        {check["expected_post_tax_ratio_den"]},
    );"""
        )
    elif kind == "guard":
        tx = next_tx_var(check["transactions"])
        directions = ",\n".join(
            f"        {RUST_GUARD_DIRECTION[direction]}" for direction in check["directions"]
        )
        statements.append(f"    let directions_{counter[0]} = [")
        statements.append(directions)
        statements.append("    ];")
        dir_name = f"directions_{counter[0]}"
        counter[0] += 1
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_guard_case(
        &{tx},
        &{dir_name},
        {rust_date_inline(check["as_of_date"])},
        {check["current_value"]},
        {check["expected_holding_days"]},
        {check["expected_total_invested"]},
        {check["expected_total_redeemed"]},
        {RUST_XIRR_DECISION[check["expected_decision"]]},
    );"""
        )
    elif kind == "realized_tax":
        tx = next_tx_var(check["transactions"])

        def optional(value: object) -> str:
            return "None" if value is None else f"Some({value})"

        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_realized_tax_case(
        &{tx},
        {rust_bool(check["is_equity"])},
        {rust_rate_inline(check["tax_slab"])},
        {check["expected_total"]},
        {optional(check["expected_stcg"])},
        {optional(check["expected_ltcg"])},
        {optional(check["expected_slab"])},
    );"""
        )
    elif kind == "gain":
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_gain_case(
        {rust_bool(check["is_equity"])},
        {rust_date_inline(check["buy_date"])},
        {rust_date_inline(check["sell_date"])},
        {check["units"]},
        {check["buy_nav"]},
        {check["sell_nav"]},
        {rust_rate_inline(check["tax_slab"])},
        {rust_optional_int(check["grandfather_nav"])},
        {check["transfer_expenses"]},
        {rust_bool(check["is_bonus"])},
        {rust_bool(check["is_anchor"])},
        {rust_bool(check["expected_is_grandfathered"])},
        {check["expected_gross"]},
        {check["expected_deemed_cost"]},
        {check["expected_gain"]},
        {check["expected_tax_before_cess"]},
        {check["expected_cess"]},
        {check["expected_estimated_tax"]},
        {rust_holding_kind(check["expected_holding_kind"])},
        {rust_tax_kind(check["expected_tax_kind"])},
        {rust_section_kind(check["expected_section"])},
        {rust_rate_inline(check["expected_tax_rate"])},
    );"""
        )
    elif kind == "elss":
        tx = next_tx_var(check["transactions"])
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_elss_case(
        {rust_bytes(check["asset_name"])},
        &{tx},
        {rust_date_inline(check["as_of_date"])},
        {check["current_nav"]},
        {rust_bool(check["expected_is_elss"])},
        {check["expected_total_units"]},
        {check["expected_locked_units"]},
        {check["expected_unlocked_units"]},
        {check["first_sell_units"]},
        {rust_bool(check["expected_first_allowed"])},
        {check["expected_first_estimated_value"]},
        {check["second_sell_units"]},
        {rust_bool(check["expected_second_allowed"])},
    );"""
        )
    elif kind == "asset_kind":
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_asset_kind_case(
        {rust_asset_kind(check["asset_kind"])},
        {rust_bool(check["expected_equity"])},
        {rust_bool(check["expected_alternative"])},
        {rust_bool(check["expected_gold"])},
    );"""
        )
    elif kind == "asset_equity_decision":
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_asset_equity_decision(
        {rust_asset_kind(check["asset_kind"])},
        {rust_bytes(check["name"])},
        {rust_bool(check["expected"])},
    );"""
        )
    elif kind == "elss_scheme_decision":
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_elss_scheme_decision(
        {rust_asset_kind(check["asset_kind"])},
        {rust_bytes(check["name"])},
        {rust_bool(check["expected"])},
    );"""
        )
    elif kind == "cas_tx_decision":
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_cas_tx_type_decision(
        {rust_bytes(check["raw"])},
        {CAS_TX_KIND_RUST[check["expected"]]},
    );"""
        )
    elif kind == "domestic_equity_decision":
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_domestic_equity_decision(
        {rust_bytes(check["name"])},
        {rust_bool(check["expected"])},
    );"""
        )
    elif kind == "insight":
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_insight_case(
        {float(check["max_single_stock_pct"])!r},
        {check["active_scheme_count"]},
        {rust_bool(check["expected_regular_drag"])},
        {rust_bool(check["expected_single_stock_concentration"])},
        {rust_bool(check["expected_scheme_proliferation"])},
        {rust_bool(check["regular_plan_positive"])},
        {rust_bool(check["savings_positive"])},
    );"""
        )
    elif kind == "profile_deletion":

        def rust_str_list(values: list[str]) -> str:
            return "[" + ", ".join(f'"{escape_rust_string(value)}"' for value in values) + "]"

        expected_index = check["expected_deleted_index"]
        index_expr = "None" if expected_index is None else f"Some({int(expected_index)})"
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_profile_deletion_case(
        &{rust_str_list(check["profile_ids"])},
        &{rust_str_list(check["user_ids"])},
        "{escape_rust_string(check["target_profile_id"])}",
        "{escape_rust_string(check["target_user_id"])}",
        {index_expr},
        &{rust_str_list(check["expected_remaining_for_user"])},
        "{escape_rust_string(check["expected_other_present"])}",
    );"""
        )
    elif kind == "classification":
        statements.append(
            f"""    portfolio_formal::scenarios::tax::check_classification_case(
        {rust_bool(check["is_equity"])},
        {rust_date_inline(check["buy_date"])},
        {rust_date_inline(check["sell_date"])},
        {rust_rate_inline(check["tax_slab"])},
        {rust_holding_kind(check["expected_holding_kind"])},
        {rust_tax_kind(check["expected_tax_kind"])},
        {rust_section_kind(check["expected_section"])},
        {rust_rate_inline(check["expected_tax_rate"])},
        {check["expected_holding_days"]},
    );"""
        )
    elif kind == "loss_set_off":
        statements.append(
            f"""    portfolio_formal::scenarios::tax_rules::check_loss_set_off_case(
        {check["realized_stcg"]},
        {check["realized_ltcg"]},
        {check["realized_slab"]},
        {check["expected_taxable_stcg"]},
        {check["expected_taxable_ltcg"]},
        {check["expected_taxable_slab"]},
        {rust_bool(check["check_fy_helpers"])},
    );"""
        )
    elif kind == "overlap":
        entries_a = ",\n".join(
            f"        portfolio_formal::scenarios::xray::WeightInput "
            f"{{ stock_id: {row['stock_id']}, weight: {row['weight']} }}"
            for row in check["entries_a"]
        )
        entries_b = ",\n".join(
            f"        portfolio_formal::scenarios::xray::WeightInput "
            f"{{ stock_id: {row['stock_id']}, weight: {row['weight']} }}"
            for row in check["entries_b"]
        )
        common = ",\n".join(
            f"        portfolio_formal::scenarios::xray::CommonInput "
            f"{{ stock_id: {row['stock_id']}, weight_a: {row['weight_a']}, "
            f"weight_b: {row['weight_b']} }}"
            for row in check["expected_common"]
        )
        statements.extend(
            [
                "    let entries_a = [",
                entries_a,
                "    ];",
                "    let entries_b = [",
                entries_b,
                "    ];",
                "    let expected_common = [",
                common,
                "    ];",
                f"""    portfolio_formal::scenarios::xray::check_overlap_case(
        &entries_a,
        &entries_b,
        {check["expected_overlap"]},
        &expected_common,
    );""",
            ]
        )
    elif kind == "allocation":
        components = "[" + ", ".join(str(v) for v in check["components"]) + "]"
        expected_numerators = "[" + ", ".join(str(v) for v in check["expected_numerators"]) + "]"
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_allocation_case(
        {components},
        {expected_numerators},
        {check["expected_denominator"]},
        {check["expected_total_numerator"]},
    );"""
        )
    elif kind == "exit_load_list":
        for entry in check["checks"]:
            statements.append(
                f"""    portfolio_formal::scenarios::tax_rules::check_rules_case(
        RulesFormalCase::ExitLoad(ExitLoadCheck {{
            category: {rust_exit_category(entry["category"])},
            buy_date: {rust_date_inline(entry["buy_date"])},
            sell_date: {rust_date_inline(entry["sell_date"])},
            value: {entry["value"]},
            override_rate: {rust_optional_rate_inline(entry["override_rate"])},
            expected_load: {entry["expected_load"]},
        }}),
    );"""
            )
    elif kind == "lot_lock":
        statements.append(
            f"""    portfolio_formal::scenarios::cross_domain::check_lot_lock_decision(
        {rust_date_inline(check["purchase_date"])},
        {rust_date_inline(check["as_of_date"])},
        {rust_bool(check["expected"])},
    );"""
        )
    else:
        raise ValueError(f"Unsupported cross-domain check kind: {kind!r}")


def render_cross_domain_case(symbol: str, checks: list[dict]) -> tuple[str, str]:
    atoms = [render_cross_lean_atom(check) for check in checks]
    joined_atoms = " &&\n    ".join(atoms)
    lean = f"""theorem scenario_{symbol} :
    {joined_atoms} = true := by decide
"""
    statements: list[str] = []
    counter = [0]
    for check in checks:
        render_cross_rust_check(check, statements, counter)
    body = "\n".join(statements)
    decision_kinds = {
        "asset_equity_decision",
        "cas_tx_decision",
        "domestic_equity_decision",
        "elss_scheme_decision",
        "elss",
        "profile_deletion",
    }
    unwind = (
        DECISION_UNWIND
        if any(check["kind"] in decision_kinds for check in checks)
        else CROSS_DOMAIN_UNWIND
    )
    rust = f"""#[rustfmt::skip]
#[kani::proof]
#[kani::unwind({unwind})]
fn scenario_{symbol}() {{
{body}
}}
"""
    return lean, rust


def render_timeline_case(symbol: str, checks: list[dict]) -> tuple[str, str]:
    atoms = []
    for check in checks:
        weekday = LEAN_TIMELINE_WEEKDAY[check["expected_weekday"]]
        atoms.append(
            f"""Timeline.certifyCheckpointCase
      {{ date := {lean_date(check["date"])}
        today := {lean_date(check["today"])}
        expectedWithoutTransaction := {lean_bool(check["expected_without_transaction"])}
        expectedWithTransaction := {lean_bool(check["expected_with_transaction"])}
        expectedIsFirst := {lean_bool(check["expected_is_first"])}
        expectedIsLast := {lean_bool(check["expected_is_last"])}
        expectedWeekday := {weekday} }}"""
        )
    joined = " &&\n    ".join(atoms)
    lean = f"""theorem scenario_{symbol} :
    {joined} = true := by decide
"""
    calls = []
    for check in checks:
        calls.append(
            f"""    portfolio_formal::scenarios::timeline::check_checkpoint_case(
        {rust_date_inline(check["date"])},
        {rust_date_inline(check["today"])},
        {rust_bool(check["expected_without_transaction"])},
        {rust_bool(check["expected_with_transaction"])},
        {rust_bool(check["expected_is_first"])},
        {rust_bool(check["expected_is_last"])},
    );"""
        )
    rust = f"""#[rustfmt::skip]
#[kani::proof]
#[kani::unwind({SINGLE_KERNEL_UNWIND})]
fn scenario_{symbol}() {{
{chr(10).join(calls)}
}}
"""
    return lean, rust


def cross_domain_checks_for(scenario: dict, item: dict) -> list[dict]:
    domain = scenario.get("domain")
    if domain == "mock.cross_domain":
        return mock_checks(item)
    if domain == "parity.cross_domain":
        return parity_checks(item)
    if domain == "defensive.cross_domain":
        return defensive_checks(item)
    if domain == "timeline.policy":
        return timeline_checks(item)
    raise ValueError(f"Unsupported cross-domain domain: {domain!r}")


def lean_camel_case(rust_name: str) -> str:
    parts = rust_name.lower().split("_")
    return parts[0] + "".join(part.capitalize() for part in parts[1:])


def load_statutory_constants() -> dict:
    return json.loads(STATUTORY_SOURCE.read_text(encoding="utf-8"))


REGIME_PACK_KEYS = {
    "id",
    "effective_from",
    "effective_to",
    "equity_stcg_rate",
    "equity_ltcg_rate",
    "debt_ltcg_rate",
    "debt_indexation",
    "section_112a_exemption_paise",
    "holding_months_equity",
    "holding_months_debt",
}


def _is_nonneg_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and value >= 0


def _validate_rate_pair(label: str, value: object) -> None:
    if (
        not isinstance(value, list)
        or len(value) != RATE_PART_COUNT
        or not all(isinstance(part, int) and not isinstance(part, bool) for part in value)
        or value[0] < 0
        or value[1] <= 0
    ):
        raise ValueError(
            f"Statutory rate {label!r} must be [non-negative numerator, positive denominator]: {value!r}"
        )


def _validate_regime_packs(packs: object) -> None:
    if not isinstance(packs, list) or not packs:
        raise ValueError("Statutory constants missing non-empty 'regime_packs' array")
    seen_ids: set[str] = set()
    prev_end: date | None = None
    for idx, pack in enumerate(packs):
        if not isinstance(pack, dict) or set(pack) != REGIME_PACK_KEYS:
            raise ValueError(f"Regime pack {idx} keys must be exactly {sorted(REGIME_PACK_KEYS)}")
        pack_id = pack["id"]
        if not isinstance(pack_id, str) or not pack_id or pack_id in seen_ids:
            raise ValueError(f"Regime pack {idx} has invalid or duplicate id: {pack_id!r}")
        seen_ids.add(pack_id)
        start = date(*parse_date(pack["effective_from"]))
        if idx > 0 and (prev_end is None or start != prev_end + timedelta(days=1)):
            raise ValueError(f"Regime pack {pack_id!r} is not contiguous with previous pack")
        raw_end = pack["effective_to"]
        if raw_end is None:
            if idx != len(packs) - 1:
                raise ValueError(f"Open-ended regime pack {pack_id!r} must be the last entry")
            prev_end = None
        else:
            end = date(*parse_date(raw_end))
            if end < start:
                raise ValueError(f"Regime pack {pack_id!r} ends before effective_from")
            prev_end = end
        for rate_key in ("equity_stcg_rate", "equity_ltcg_rate", "debt_ltcg_rate"):
            _validate_rate_pair(f"{pack_id}.{rate_key}", pack[rate_key])
        if not isinstance(pack["debt_indexation"], bool):
            raise ValueError(f"Regime pack {pack_id!r} debt_indexation must be a boolean")
        if not _is_nonneg_int(pack["section_112a_exemption_paise"]):
            raise ValueError(f"Regime pack {pack_id!r} exemption must be a non-negative integer")
        for month_key in ("holding_months_equity", "holding_months_debt"):
            months = pack[month_key]
            if not _is_nonneg_int(months) or months == 0:
                raise ValueError(f"Regime pack {pack_id!r} {month_key} must be a positive integer")


def validate_statutory(data: dict) -> None:
    if data.get("version") != 1:
        raise ValueError(f"Unsupported statutory constants version: {data.get('version')!r}")
    dates = data.get("dates")
    if not isinstance(dates, dict):
        raise ValueError("Statutory constants missing 'dates' object")
    for key in ("grandfather", "budget_2024", "debt_new_regime"):
        value = dates.get(key)
        if not isinstance(value, str):
            raise ValueError(f"Statutory date {key!r} missing")
        try:
            parse_date(value)
        except ValueError as error:
            raise ValueError(f"Statutory date {key!r} is invalid: {value!r}") from error
    cii = data.get("cost_inflation_index")
    if not isinstance(cii, dict) or not cii:
        raise ValueError("Statutory constants missing 'cost_inflation_index'")
    previous_year = 0
    for year_text, index in cii.items():
        if not year_text.isdigit() or int(year_text) <= previous_year:
            raise ValueError(
                f"Cost inflation index years must be strictly increasing: {year_text!r}"
            )
        if not isinstance(index, int) or index <= 0:
            raise ValueError(f"Cost inflation index for {year_text} must be positive")
        previous_year = int(year_text)
    rates = data.get("tax_rates")
    if not isinstance(rates, dict) or set(rates) != set(STATUTORY_RATE_KEYS):
        raise ValueError(f"Statutory tax rate keys must be exactly {sorted(STATUTORY_RATE_KEYS)}")
    for key, value in {**rates, "cess": data.get("cess_rate")}.items():
        _validate_rate_pair(key, value)
    exemption = data.get("section_112a_exemption")
    if not isinstance(exemption, dict):
        raise ValueError("Statutory constants missing 'section_112a_exemption'")
    for key in ("pre_budget_2024_paise", "budget_2024_paise"):
        if not _is_nonneg_int(exemption.get(key)):
            raise ValueError(f"Section 112A exemption {key!r} must be a non-negative integer")
    _validate_regime_packs(data.get("regime_packs"))


def _render_rust_regime_packs(packs: list[dict]) -> list[str]:
    lines = [
        "/// Effective-date-versioned Indian capital-gains statutory regime pack.",
        "#[derive(Debug, Clone, Copy, PartialEq, Eq)]",
        "pub struct RegimePack {",
        "    /// Stable regime identifier.",
        "    pub id: &'static str,",
        "    /// Inclusive start date of the regime.",
        "    pub effective_from: CivilDate,",
        "    /// Inclusive end date of the regime, or `None` when open-ended.",
        "    pub effective_to: Option<CivilDate>,",
        "    /// Equity short-term capital gains tax rate.",
        "    pub equity_stcg_rate: Rate,",
        "    /// Equity long-term capital gains tax rate.",
        "    pub equity_ltcg_rate: Rate,",
        "    /// Debt long-term capital gains tax rate for pre-Section 50AA lots.",
        "    pub debt_ltcg_rate: Rate,",
        "    /// Whether CII indexation applies to debt LTCG in this regime.",
        "    pub debt_indexation: bool,",
        "    /// Annual Section 112A exemption limit in paise.",
        "    pub section_112a_exemption_paise: Paise,",
        "    /// Equity LTCG holding-period threshold in calendar months.",
        "    pub holding_months_equity: u32,",
        "    /// Debt LTCG holding-period threshold in calendar months.",
        "    pub holding_months_debt: u32,",
        "}",
        "",
        "/// Effective-date-versioned statutory regime packs ordered chronologically.",
        "#[rustfmt::skip]",
        "pub const REGIME_PACKS: &[RegimePack] = &[",
    ]
    for pack in packs:
        sy, sm, sd = parse_date(pack["effective_from"])
        if pack["effective_to"] is None:
            end_expr = "None"
        else:
            ey, em, ed = parse_date(pack["effective_to"])
            end_expr = f"Some(CivilDate::new({ey}, {em}, {ed}))"
        eq_stcg_n, eq_stcg_d = pack["equity_stcg_rate"]
        eq_ltcg_n, eq_ltcg_d = pack["equity_ltcg_rate"]
        dt_ltcg_n, dt_ltcg_d = pack["debt_ltcg_rate"]
        lines.extend(
            [
                "    RegimePack {",
                f"        id: {json.dumps(pack['id'])},",
                f"        effective_from: CivilDate::new({sy}, {sm}, {sd}),",
                f"        effective_to: {end_expr},",
                f"        equity_stcg_rate: Rate {{ numerator: {eq_stcg_n}, denominator: {eq_stcg_d} }},",
                f"        equity_ltcg_rate: Rate {{ numerator: {eq_ltcg_n}, denominator: {eq_ltcg_d} }},",
                f"        debt_ltcg_rate: Rate {{ numerator: {dt_ltcg_n}, denominator: {dt_ltcg_d} }},",
                f"        debt_indexation: {rust_bool(pack['debt_indexation'])},",
                f"        section_112a_exemption_paise: {pack['section_112a_exemption_paise']},",
                f"        holding_months_equity: {pack['holding_months_equity']},",
                f"        holding_months_debt: {pack['holding_months_debt']},",
                "    },",
            ]
        )
    lines.extend(["];", ""])
    return lines


def _render_lean_regime_packs(packs: list[dict]) -> list[str]:
    lines = [
        "/-- Generated raw statutory regime pack (lifted to `CivilDate` in `Tax.Regimes`). -/",
        "structure GeneratedRegimePack where",
        "  id : String",
        "  effectiveFrom : Int × Int × Int",
        "  effectiveTo : Option (Int × Int × Int)",
        "  equityStcgRate : Int × Int",
        "  equityLtcgRate : Int × Int",
        "  debtLtcgRate : Int × Int",
        "  debtIndexation : Bool",
        "  section112aExemptionPaise : Int",
        "  holdingMonthsEquity : Int",
        "  holdingMonthsDebt : Int",
        "deriving DecidableEq, Repr",
        "",
        "/-- Effective-date-versioned statutory regime packs ordered chronologically. -/",
        "def regimePacks : List GeneratedRegimePack :=",
    ]
    entries: list[str] = []
    for pack in packs:
        sy, sm, sd = parse_date(pack["effective_from"])
        if pack["effective_to"] is None:
            end_expr = "none"
        else:
            ey, em, ed = parse_date(pack["effective_to"])
            end_expr = f"some ({ey}, {em}, {ed})"
        eq_stcg_n, eq_stcg_d = pack["equity_stcg_rate"]
        eq_ltcg_n, eq_ltcg_d = pack["equity_ltcg_rate"]
        dt_ltcg_n, dt_ltcg_d = pack["debt_ltcg_rate"]
        entries.append(
            f"  {{ id := {json.dumps(pack['id'])},\n"
            f"    effectiveFrom := ({sy}, {sm}, {sd}),\n"
            f"    effectiveTo := {end_expr},\n"
            f"    equityStcgRate := ({eq_stcg_n}, {eq_stcg_d}),\n"
            f"    equityLtcgRate := ({eq_ltcg_n}, {eq_ltcg_d}),\n"
            f"    debtLtcgRate := ({dt_ltcg_n}, {dt_ltcg_d}),\n"
            f"    debtIndexation := {lean_bool(pack['debt_indexation'])},\n"
            f"    section112aExemptionPaise := {pack['section_112a_exemption_paise']},\n"
            f"    holdingMonthsEquity := {pack['holding_months_equity']},\n"
            f"    holdingMonthsDebt := {pack['holding_months_debt']} }}"
        )
    lines.append("  [\n" + ",\n".join(entries) + "\n  ]")
    lines.append("")
    return lines


def render_statutory_rust(data: dict) -> str:
    dates = data["dates"]
    lines = [
        "// @generated",
        "// GENERATED FILE - DO NOT EDIT",
        "// Generated by scripts/formal/generate_formal_cases.py from",
        "// backend-rs/formal/data/statutory_constants.json.",
        "",
        "//! Statutory constants shared by the Lean models and the Rust kernels.",
        "",
        "use crate::arithmetic::{Paise, Rate};",
        "use crate::date::CivilDate;",
        "",
    ]
    for key, name in (
        ("grandfather", "GRANDFATHER_DATE"),
        ("budget_2024", "BUDGET_2024_DATE"),
        ("debt_new_regime", "DEBT_NEW_REGIME_DATE"),
    ):
        year, month, day = parse_date(dates[key])
        lines.extend(
            [
                f"/// Statutory `{key}` date ({dates[key]}).",
                "#[rustfmt::skip]",
                f"pub const {name}: CivilDate = CivilDate::new({year}, {month}, {day});",
                "",
            ]
        )
    lines.extend(
        [
            "/// Cost-inflation index for a financial-year start year.",
            "#[rustfmt::skip]",
            "pub const fn cost_inflation_index(fy_start_year: i32) -> Option<u32> {",
            "    match fy_start_year {",
        ]
    )
    for year in sorted(data["cost_inflation_index"], key=int):
        lines.append(f"        {year} => Some({data['cost_inflation_index'][year]}),")
    lines.extend(["        _ => None,", "    }", "}", ""])
    for key, name in STATUTORY_RATE_KEYS.items():
        numerator, denominator = data["tax_rates"][key]
        lines.extend(
            [
                f"/// Statutory rate `{key}`.",
                "#[rustfmt::skip]",
                f"pub const {name}: Rate = Rate {{ numerator: {numerator}, denominator: {denominator} }};",
                "",
            ]
        )
    numerator, denominator = data["cess_rate"]
    lines.extend(
        [
            "/// Statutory health and education cess rate.",
            "#[rustfmt::skip]",
            f"pub const CESS_RATE: Rate = Rate {{ numerator: {numerator}, denominator: {denominator} }};",
            "",
        ]
    )
    for key, name in (
        ("pre_budget_2024_paise", "EXEMPTION_LIMIT_PRE_BUDGET_2024"),
        ("budget_2024_paise", "EXEMPTION_LIMIT_BUDGET_2024"),
    ):
        lines.extend(
            [
                "/// Section 112A exemption limit in paise.",
                "#[rustfmt::skip]",
                f"pub const {name}: Paise = {data['section_112a_exemption'][key]};",
                "",
            ]
        )
    lines.extend(_render_rust_regime_packs(data["regime_packs"]))
    return "\n".join(lines)


def render_statutory_lean(data: dict) -> str:
    dates = data["dates"]
    lines = [
        "-- GENERATED FILE - DO NOT EDIT",
        "-- Generated by scripts/formal/generate_formal_cases.py from",
        "-- backend-rs/formal/data/statutory_constants.json.",
        "",
        "namespace PortfolioSpec.Generated.Statutory",
        "",
    ]
    for key, stem in (
        ("grandfather", "grandfather"),
        ("budget_2024", "budget2024"),
        ("debt_new_regime", "debtNewRegime"),
    ):
        year, month, day = parse_date(dates[key])
        lines.extend(
            [
                f"def {stem}Year : Int := {year}",
                f"def {stem}Month : Int := {month}",
                f"def {stem}Day : Int := {day}",
                "",
            ]
        )
    lines.extend(
        [
            "/-- Cost-inflation index for a financial-year start year. -/",
            "def costInflationIndex (fyStartYear : Int) : Option Int :=",
            "  match fyStartYear with",
        ]
    )
    for year in sorted(data["cost_inflation_index"], key=int):
        lines.append(f"  | {year} => some {data['cost_inflation_index'][year]}")
    lines.extend(["  | _ => none", ""])
    for key, rust_name in STATUTORY_RATE_KEYS.items():
        numerator, denominator = data["tax_rates"][key]
        lines.append(
            f"def {lean_camel_case(rust_name)} : Int × Int := ({numerator}, {denominator})"
        )
    lines.append("")
    numerator, denominator = data["cess_rate"]
    lines.extend(
        [
            f"def cessNumerator : Int := {numerator}",
            f"def cessDenominator : Int := {denominator}",
            "",
        ]
    )
    lines.extend(
        [
            f"def exemptionLimitPreBudget2024 : Int := {data['section_112a_exemption']['pre_budget_2024_paise']}",
            f"def exemptionLimitBudget2024 : Int := {data['section_112a_exemption']['budget_2024_paise']}",
            "",
        ]
    )
    lines.extend(_render_lean_regime_packs(data["regime_packs"]))
    lines.append("end PortfolioSpec.Generated.Statutory")
    return "\n".join(lines)


def render_statutory_outputs() -> dict[Path, str]:
    data = load_statutory_constants()
    validate_statutory(data)
    return {
        STATUTORY_RUST_OUTPUT: render_statutory_rust(data),
        STATUTORY_LEAN_OUTPUT: render_statutory_lean(data),
    }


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
                raise ValueError(
                    f"xray.overlap requires overlap fixture for {scenario.get('id')!r}"
                )
            lean_sections.append(render_xray_overlap_lean(symbol, case))
            rust_sections.append(render_xray_overlap_rust(symbol, case))
        elif domain == "xray.allocation":
            case = xray_case(item)
            if case["kind"] == "hierarchy":
                lean_sections.append(render_xray_hierarchy_lean(symbol, case))
                rust_sections.append(render_xray_hierarchy_rust(symbol, case))
            elif case["kind"] == "allocation_suite":
                lean_sections.append(render_xray_allocation_suite_lean(symbol, case))
                rust_sections.append(render_xray_allocation_suite_rust(symbol, case))
            elif case["kind"] == "basis_points":
                lean_sections.append(render_xray_basis_points_lean(symbol, case))
                rust_sections.append(render_xray_basis_points_rust(symbol, case))
            else:
                raise ValueError(
                    f"xray.allocation requires hierarchy or allocation fixture for {scenario.get('id')!r}"
                )
        elif domain == "security.master":
            equities = load_catalog_equities()
            case = security_case(item, equities)
            lean_sections.append(render_security_lean(symbol, case))
            rust_sections.append(render_security_rust(symbol, case))
        elif domain in {
            "mock.cross_domain",
            "parity.cross_domain",
            "defensive.cross_domain",
            "timeline.policy",
        }:
            checks = cross_domain_checks_for(scenario, item)
            if domain == "timeline.policy":
                lean_text, rust_text = render_timeline_case(symbol, checks)
            else:
                lean_text, rust_text = render_cross_domain_case(symbol, checks)
            lean_sections.append(lean_text)
            rust_sections.append(rust_text)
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
import PortfolioSpec.Timeline
import PortfolioSpec.CrossDomain
import PortfolioSpec.Generated.SecurityCatalog

namespace PortfolioSpec.Generated.Scenarios

set_option maxRecDepth 100000

open PortfolioSpec
open PortfolioSpec.Dates
open PortfolioSpec.Fifo
open PortfolioSpec.Performance
open PortfolioSpec.Xray
open PortfolioSpec.Timeline
open PortfolioSpec.CrossDomain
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
use portfolio_exact::decision::{AssetKind, CasTxType};
use portfolio_exact::fifo::{KernelTransaction, KernelTxKind};
use portfolio_exact::performance::{CashFlowDirection, XirrGuardDecision};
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
    outputs.update(render_statutory_outputs())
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


SELF_TEST_WORKSPACE_FILES = [
    "backend-rs/formal/scenarios",
    "backend-rs/formal/data",
    "tests/fixtures/synthetic/portfolio_scenarios.json",
    "backend-rs/crates/portfolio-core/tests/fixtures/golden_tax_vectors.json",
    "backend-rs/formal/lean/PortfolioSpec/Generated/Scenarios.lean",
    "backend-rs/formal/lean/PortfolioSpec/Generated/SecurityCatalog.lean",
    "backend-rs/formal/lean/PortfolioSpec/Generated/Statutory.lean",
    "backend-rs/crates/portfolio-formal/src/generated_scenarios.rs",
    "backend-rs/crates/portfolio-core/src/xray/generated_catalog.rs",
    "backend-rs/crates/portfolio-exact/src/statutory_generated.rs",
]


def _copy_workspace_item(root: Path, relative: str) -> None:
    source = SOURCE_ROOT / relative
    target = root / relative
    target.parent.mkdir(parents=True, exist_ok=True)
    if source.is_dir():
        shutil.copytree(source, target)
    else:
        shutil.copy2(source, target)


def run_self_test() -> int:
    """Mutate a temporary workspace and assert the generator notices each change."""
    failures: list[str] = []
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for relative in SELF_TEST_WORKSPACE_FILES:
            _copy_workspace_item(root, relative)
        configure_paths(root)
        try:
            manifest = load_manifest(DEFAULT_MANIFEST)
            outputs = render_outputs(manifest)
            if compare_with_committed(outputs):
                failures.append(
                    "clean self-test workspace does not reproduce the committed outputs"
                )

            lean_text = outputs[LEAN_OUTPUT]
            rust_text = outputs[RUST_OUTPUT]
            for scenario in manifest["scenarios"]:
                symbol = f"scenario_{sanitize(scenario['id'])}"
                if len(re.findall(rf"theorem\s+{re.escape(symbol)}\b", lean_text)) != 1:
                    failures.append(
                        f"Lean certificate for {scenario['id']} is not emitted exactly once"
                    )
                if len(re.findall(rf"fn\s+{re.escape(symbol)}\s*\(", rust_text)) != 1:
                    failures.append(
                        f"Kani harness for {scenario['id']} is not emitted exactly once"
                    )

            golden = (
                root
                / "backend-rs"
                / "crates"
                / "portfolio-core"
                / "tests"
                / "fixtures"
                / "golden_tax_vectors.json"
            )
            golden_original = golden.read_text(encoding="utf-8")
            golden_data = json.loads(golden_original)
            vector = golden_data["grandfathering_vectors"][0]
            vector["expected_gain"] = (
                "10000.01" if vector["expected_gain"] != "10000.01" else "10000.02"
            )
            golden.write_text(json.dumps(golden_data), encoding="utf-8")
            mutated = compare_with_committed(render_outputs(load_manifest(DEFAULT_MANIFEST)))
            if not mutated or "1000001" not in "\n".join(mutated):
                failures.append("flipped fixture value was not caught by --check")
            golden.write_text(golden_original, encoding="utf-8")

            lean_original = LEAN_OUTPUT.read_text(encoding="utf-8")
            lines = lean_original.splitlines()
            for index, line in enumerate(lines):
                if line.startswith("theorem "):
                    del lines[index]
                    break
            LEAN_OUTPUT.write_text("\n".join(lines) + "\n", encoding="utf-8")
            if not compare_with_committed(render_outputs(load_manifest(DEFAULT_MANIFEST))):
                failures.append("deleted generated theorem was not caught by --check")
            LEAN_OUTPUT.write_text(lean_original, encoding="utf-8")

            unknown_domain = json.loads(DEFAULT_MANIFEST.read_text(encoding="utf-8"))
            unknown_domain["scenarios"][0]["domain"] = "tax.unknown"
            try:
                render_outputs(unknown_domain)
            except ValueError as error:
                if "tax.unknown" not in str(error):
                    failures.append(f"unknown-domain error did not name the domain: {error}")
            else:
                failures.append("unknown domain was accepted by the generator")
        finally:
            configure_paths(SOURCE_ROOT)
    if failures:
        for failure in failures:
            print(f"generator self-test FAILED: {failure}", file=sys.stderr)
        return 1
    print(
        "formal generator self-test passed "
        "(mutated fixture, deleted theorem, unknown domain, unique emission)"
    )
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", default=None)
    parser.add_argument("--root", default=None)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)

    if args.root is not None:
        configure_paths(Path(args.root))
    if args.self_test:
        return run_self_test()

    manifest_path = Path(args.manifest) if args.manifest else DEFAULT_MANIFEST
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
