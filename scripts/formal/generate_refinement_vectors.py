#!/usr/bin/env python3
# ruff: noqa: E501, PLR2004
"""Generate the shared Lean/Rust refinement vector corpus.

The corpus is deterministic (fixed seed). Rust and Lean consume the same numbers,
so a disagreement between a kernel and its model fails the Lean refinement build.
"""

from __future__ import annotations

import argparse
import calendar
import json
import random
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
VECTORS_OUTPUT = REPO_ROOT / "backend-rs" / "formal" / "refinement" / "vectors.json"
RUST_VECTORS_OUTPUT = (
    REPO_ROOT
    / "backend-rs"
    / "crates"
    / "portfolio-exact"
    / "tests"
    / "support"
    / "refinement_vectors.rs"
)

SEED = 0xC0FFEE
ARITHMETIC_COUNT = 200
DATE_COUNT = 100
CLASSIFICATION_COUNT = 100
SLAB_OPTIONS = [(3, 10), (1, 5), (1, 4)]
GRANDFATHERING_COUNT = 100
LOSS_SET_OFF_COUNT = 50
ADVANCE_TAX_COUNT = 50
PERFORMANCE_GUARD_COUNT = 50
PAISE_BOUND = 1_000_000
INT32_MIN = -(2**31)
INT32_MAX = 2**31 - 1

ARITHMETIC_BOUNDARIES = [
    (0, 1),
    (1, 1),
    (-1, 1),
    (1, 2),
    (-1, 2),
    (5, 2),
    (-5, 2),
    (7, 2),
    (-7, 2),
    (25, 10),
    (-25, 10),
    (15, 10),
    (-15, 10),
    (2_147_483_647, 1),
    (2_147_483_647, 1000),
    (-2_147_483_648, 1),
    (-2_147_483_648, 1000),
    (1, 1000),
    (-1, 1000),
]

DATE_BOUNDARIES = [
    (2016, 2, 29, 12),
    (2016, 2, 29, 48),
    (2020, 2, 29, 12),
    (2020, 2, 29, -12),
    (2024, 1, 31, 1),
    (2024, 3, 31, -1),
    (2023, 1, 31, 13),
    (2024, 12, 31, 1),
    (2015, 6, 1, 0),
    (2015, 6, 1, 24),
    (2015, 6, 1, -24),
]

CLASSIFICATION_BOUNDARIES = [
    (True, (2023, 3, 1), (2024, 2, 29)),
    (True, (2023, 3, 1), (2024, 3, 1)),
    (True, (2023, 7, 23), (2024, 7, 22)),
    (True, (2023, 7, 23), (2024, 7, 23)),
    (False, (2020, 1, 1), (2024, 6, 1)),
    (False, (2022, 3, 31), (2024, 6, 1)),
    (False, (2023, 4, 1), (2024, 6, 1)),
    (False, (2022, 1, 1), (2024, 7, 22)),
    (False, (2022, 1, 1), (2024, 7, 23)),
]


def _random_valid_date(rng: random.Random) -> tuple[int, int, int]:
    year = rng.randint(2015, 2030)
    month = rng.randint(1, 12)
    day = rng.randint(1, calendar.monthrange(year, month)[1])
    return year, month, day


def arithmetic_cases() -> list[dict]:
    """Boundary cases first, then seeded random in-range cases."""
    rng = random.Random(SEED)
    cases: list[tuple[int, int]] = []
    seen: set[tuple[int, int]] = set()
    for pair in ARITHMETIC_BOUNDARIES:
        cases.append(pair)
        seen.add(pair)
    while len(cases) < ARITHMETIC_COUNT:
        pair = (rng.randint(INT32_MIN, INT32_MAX), rng.randint(1, 1000))
        if pair in seen:
            continue
        seen.add(pair)
        cases.append(pair)
    return [
        {"id": f"arith.{index:04d}", "num": str(num), "den": str(den)}
        for index, (num, den) in enumerate(cases)
    ]


def date_cases() -> list[dict]:
    """Valid civil dates with month offsets, including leap days and month ends."""
    rng = random.Random(SEED + 1)
    rows: list[tuple[int, int, int, int]] = []
    seen: set[tuple[int, int, int, int]] = set()
    for row in DATE_BOUNDARIES:
        rows.append(row)
        seen.add(row)
    while len(rows) < DATE_COUNT:
        year, month, day = _random_valid_date(rng)
        row = (year, month, day, rng.randint(-24, 24))
        if row in seen:
            continue
        seen.add(row)
        rows.append(row)
    return [
        {"id": f"date.{index:04d}", "year": year, "month": month, "day": day, "offset": offset}
        for index, (year, month, day, offset) in enumerate(rows)
    ]


def classification_cases() -> list[dict]:
    """Classification inputs around every statutory cutoff and anniversary."""
    rng = random.Random(SEED + 2)
    rows: list[tuple[bool, tuple[int, int, int], tuple[int, int, int], tuple[int, int]]] = []
    for index, (is_equity, buy, sell) in enumerate(CLASSIFICATION_BOUNDARIES):
        rows.append((is_equity, buy, sell, SLAB_OPTIONS[index % len(SLAB_OPTIONS)]))
    while len(rows) < CLASSIFICATION_COUNT:
        buy = _random_valid_date(rng)
        sell = _random_valid_date(rng)
        if sell < buy:
            buy, sell = sell, buy
        rows.append((rng.random() < 0.5, buy, sell, SLAB_OPTIONS[rng.randrange(len(SLAB_OPTIONS))]))
    return [
        {
            "id": f"class.{index:04d}",
            "is_equity": is_equity,
            "buy": list(buy),
            "sell": list(sell),
            "slab": list(slab),
        }
        for index, (is_equity, buy, sell, slab) in enumerate(rows)
    ]


def grandfathering_cases() -> list[dict]:
    """Deemed-cost inputs across equity/debt, anchor, bonus and FMV presence."""
    rng = random.Random(SEED + 3)
    rows = [
        (True, (2015, 1, 1), (2024, 8, 1), 10000, 10000, 20000, 15000, False),
        (True, (2015, 1, 1), (2024, 8, 1), 10000, 10000, 20000, None, True),
        (False, (2015, 6, 1), (2023, 6, 1), 10000, 10000, 20000, None, False),
        (False, (2015, 6, 1), (2024, 8, 1), 10000, 10000, 20000, None, False),
        (False, (2022, 6, 1), (2023, 1, 1), 10000, 10000, 20000, None, False),
        (True, (2015, 1, 1), (2024, 8, 1), 10000, 10000, 20000, 15000, True),
    ]
    while len(rows) < GRANDFATHERING_COUNT:
        buy = _random_valid_date(rng)
        sell = _random_valid_date(rng)
        if sell < buy:
            buy, sell = sell, buy
        fmv = None if rng.random() < 0.4 else rng.randint(1, 100000)
        rows.append(
            (
                rng.random() < 0.5,
                buy,
                sell,
                rng.randint(1, 10000),
                rng.randint(1, 100000),
                rng.randint(1, 100000),
                fmv,
                rng.random() < 0.2,
            )
        )
    return [
        {
            "id": f"gf.{index:04d}",
            "is_equity": is_equity,
            "buy": list(buy),
            "sell": list(sell),
            "units": units,
            "actual_nav": actual_nav,
            "sell_nav": sell_nav,
            "grandfather_nav": fmv,
            "is_anchor": is_anchor,
        }
        for index, (is_equity, buy, sell, units, actual_nav, sell_nav, fmv, is_anchor) in enumerate(
            rows
        )
    ]


def loss_set_off_cases() -> list[dict]:
    """Set-off inputs across gains and losses; averages keep Kani-style bounds."""
    rng = random.Random(SEED + 4)
    rows = [(1000, 500, -200), (-1000, 500, 200), (1000, -500, -200), (-1000, -500, -200)]
    while len(rows) < LOSS_SET_OFF_COUNT:
        rows.append(tuple(rng.randint(-PAISE_BOUND, PAISE_BOUND) for _ in range(3)))
    return [
        {"id": f"setoff.{index:04d}", "stcg": stcg, "ltcg": ltcg, "slab": slab}
        for index, (stcg, ltcg, slab) in enumerate(rows)
    ]


def advance_tax_cases() -> list[dict]:
    """Valid dates spanning every advance-tax quarter boundary."""
    rng = random.Random(SEED + 5)
    rows = [
        (2024, 6, 15),
        (2024, 6, 16),
        (2024, 7, 22),
        (2024, 7, 23),
        (2024, 9, 15),
        (2024, 9, 16),
        (2024, 12, 15),
        (2024, 12, 16),
        (2024, 3, 15),
        (2024, 3, 16),
    ]
    while len(rows) < ADVANCE_TAX_COUNT:
        rows.append(_random_valid_date(rng))
    unique = list(dict.fromkeys(rows))
    while len(unique) < ADVANCE_TAX_COUNT:
        unique.append(_random_valid_date(rng))
    return [
        {"id": f"quarter.{index:04d}", "year": year, "month": month, "day": day}
        for index, (year, month, day) in enumerate(unique[:ADVANCE_TAX_COUNT])
    ]


def performance_guard_cases() -> list[dict]:
    """XIRR guard inputs around the 30-day branch and invalid flow totals."""
    rng = random.Random(SEED + 6)
    rows = [
        (0, 1000, 1000),
        (29, 1000, 1000),
        (30, 1000, 1000),
        (31, 1000, 1000),
        (40, 0, 1000),
        (40, 1000, 0),
        (40, 1000, 5000),
    ]
    while len(rows) < PERFORMANCE_GUARD_COUNT:
        rows.append(
            (
                rng.randint(-10, 100),
                rng.randint(0, PAISE_BOUND),
                rng.randint(0, PAISE_BOUND),
            )
        )
    return [
        {"id": f"guard.{index:04d}", "days": days, "invested": invested, "redeemed": redeemed}
        for index, (days, invested, redeemed) in enumerate(rows)
    ]


def _ints(values: list[int]) -> str:
    return ", ".join(str(value) for value in values)


def render() -> dict[Path, str]:
    """Return the corpus JSON and the generated Rust vector file."""
    arithmetic = arithmetic_cases()
    dates = date_cases()
    classification = classification_cases()
    grandfathering = grandfathering_cases()
    loss_set_off = loss_set_off_cases()
    advance_tax = advance_tax_cases()
    performance_guard = performance_guard_cases()
    data = {
        "version": 1,
        "seed": SEED,
        "description": (
            "Shared refinement vectors. Rust kernels and Lean models consume the same "
            "inputs; Lean proves the model equals the Rust observation for each case."
        ),
        "arithmetic": arithmetic,
        "dates": dates,
        "classification": classification,
        "grandfathering": grandfathering,
        "loss_set_off": loss_set_off,
        "advance_tax": advance_tax,
        "performance_guard": performance_guard,
    }
    vectors_text = json.dumps(data, indent=2) + "\n"

    arithmetic_ids = ", ".join(f'"{case["id"]}"' for case in arithmetic)
    arithmetic_pairs = ",\n    ".join(
        f"({case['num']}_i128, {case['den']}_i128)" for case in arithmetic
    )
    date_ids = ", ".join(f'"{case["id"]}"' for case in dates)
    date_rows = ",\n    ".join(
        f"({case['year']}, {case['month']}, {case['day']}, {case['offset']})" for case in dates
    )
    classification_ids = ", ".join(f'"{case["id"]}"' for case in classification)
    classification_rows = ",\n    ".join(
        f"({str(case['is_equity']).lower()}, ({_ints(case['buy'])}), "
        f"({_ints(case['sell'])}), ({_ints(case['slab'])}))"
        for case in classification
    )
    grandfathering_ids = ", ".join(f'"{case["id"]}"' for case in grandfathering)
    grandfathering_rows = ",\n    ".join(
        f"({str(case['is_equity']).lower()}, ({_ints(case['buy'])}), ({_ints(case['sell'])}), "
        f"{case['units']}_i128, {case['actual_nav']}_i128, {case['sell_nav']}_i128, "
        f"{('Some(' + str(case['grandfather_nav']) + ')') if case['grandfather_nav'] is not None else 'None'}, "
        f"{str(case['is_anchor']).lower()})"
        for case in grandfathering
    )
    loss_set_off_ids = ", ".join(f'"{case["id"]}"' for case in loss_set_off)
    loss_set_off_rows = ",\n    ".join(
        f"({case['stcg']}_i128, {case['ltcg']}_i128, {case['slab']}_i128)" for case in loss_set_off
    )
    advance_tax_ids = ", ".join(f'"{case["id"]}"' for case in advance_tax)
    advance_tax_rows = ",\n    ".join(
        f"({case['year']}, {case['month']}, {case['day']})" for case in advance_tax
    )
    performance_guard_ids = ", ".join(f'"{case["id"]}"' for case in performance_guard)
    performance_guard_rows = ",\n    ".join(
        f"({case['days']}_i64, {case['invested']}_i128, {case['redeemed']}_i128)"
        for case in performance_guard
    )
    rust_text = f"""// @generated
// GENERATED FILE - DO NOT EDIT
// Generated by scripts/formal/generate_refinement_vectors.py.

/// Case ids, aligned with [`ARITHMETIC_CASES`].
#[rustfmt::skip]
#[allow(missing_docs)]
pub static ARITHMETIC_IDS: &[&str] = &[
    {arithmetic_ids},
];

/// `(numerator, positive denominator)` inputs for `round_div_nearest_even`.
#[rustfmt::skip]
#[allow(missing_docs)]
pub static ARITHMETIC_CASES: &[(i128, i128)] = &[
    {arithmetic_pairs},
];

/// Case ids, aligned with [`DATE_CASES`].
#[rustfmt::skip]
#[allow(missing_docs)]
pub static DATE_IDS: &[&str] = &[
    {date_ids},
];

/// `(year, month, day, months offset)` inputs for `add_months`.
#[rustfmt::skip]
#[allow(missing_docs)]
pub static DATE_CASES: &[(i32, u8, u8, i32)] = &[
    {date_rows},
];

/// Case ids, aligned with [`CLASSIFICATION_CASES`].
#[rustfmt::skip]
#[allow(missing_docs)]
pub static CLASSIFICATION_IDS: &[&str] = &[
    {classification_ids},
];

/// `(is_equity, buy, sell, slab)` inputs for `classify`.
#[rustfmt::skip]
#[allow(missing_docs, clippy::type_complexity)]
pub static CLASSIFICATION_CASES: &[(bool, (i32, u8, u8), (i32, u8, u8), (i128, i128))] = &[
    {classification_rows},
];

/// Case ids, aligned with [`GRANDFATHERING_CASES`].
#[rustfmt::skip]
#[allow(missing_docs)]
pub static GRANDFATHERING_IDS: &[&str] = &[
    {grandfathering_ids},
];

/// `(is_equity, buy, sell, units, actual_nav, sell_nav, fmv, is_anchor)` inputs
/// for `compute_deemed_cost`.
#[rustfmt::skip]
#[allow(missing_docs, clippy::type_complexity)]
pub static GRANDFATHERING_CASES: &[(bool, (i32, u8, u8), (i32, u8, u8), i128, i128, i128, Option<i128>, bool)] = &[
    {grandfathering_rows},
];

/// Case ids, aligned with [`LOSS_SET_OFF_CASES`].
#[rustfmt::skip]
#[allow(missing_docs)]
pub static LOSS_SET_OFF_IDS: &[&str] = &[
    {loss_set_off_ids},
];

/// `(stcg, ltcg, slab)` inputs for `apply_capital_loss_set_off_with_slab`.
#[rustfmt::skip]
#[allow(missing_docs)]
pub static LOSS_SET_OFF_CASES: &[(i128, i128, i128)] = &[
    {loss_set_off_rows},
];

/// Case ids, aligned with [`ADVANCE_TAX_CASES`].
#[rustfmt::skip]
#[allow(missing_docs)]
pub static ADVANCE_TAX_IDS: &[&str] = &[
    {advance_tax_ids},
];

/// `(year, month, day)` inputs for `advance_tax_quarter`.
#[rustfmt::skip]
#[allow(missing_docs)]
pub static ADVANCE_TAX_CASES: &[(i32, u8, u8)] = &[
    {advance_tax_rows},
];

/// Case ids, aligned with [`PERFORMANCE_GUARD_CASES`].
#[rustfmt::skip]
#[allow(missing_docs)]
pub static PERFORMANCE_GUARD_IDS: &[&str] = &[
    {performance_guard_ids},
];

/// `(holding_days, total_invested, total_redeemed)` inputs for `xirr_guard`.
#[rustfmt::skip]
#[allow(missing_docs)]
pub static PERFORMANCE_GUARD_CASES: &[(i64, i128, i128)] = &[
    {performance_guard_rows},
];
"""
    return {VECTORS_OUTPUT: vectors_text, RUST_VECTORS_OUTPUT: rust_text}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)

    outputs = render()
    if args.check:
        problems = [
            f"Generated file drift: {path}"
            for path, content in outputs.items()
            if not path.exists() or path.read_text(encoding="utf-8") != content
        ]
        if problems:
            for problem in problems:
                print(problem, file=sys.stderr)
            return 1
        print(f"refinement vector check passed ({len(outputs)} files)")
        return 0

    for path, content in outputs.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")
        print(f"wrote {path.relative_to(REPO_ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
