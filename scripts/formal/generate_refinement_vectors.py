#!/usr/bin/env python3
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
    REPO_ROOT / "backend-rs" / "crates" / "portfolio-exact" / "tests" / "refinement_vectors.rs"
)

SEED = 0xC0FFEE
ARITHMETIC_COUNT = 200
DATE_COUNT = 100
CLASSIFICATION_COUNT = 100
SLAB_OPTIONS = [(3, 10), (1, 5), (1, 4)]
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
        rows.append(
            (rng.random() < 0.5, buy, sell, SLAB_OPTIONS[rng.randrange(len(SLAB_OPTIONS))])
        )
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


def _ints(values: list[int]) -> str:
    return ", ".join(str(value) for value in values)


def render() -> dict[Path, str]:
    """Return the corpus JSON and the generated Rust vector file."""
    arithmetic = arithmetic_cases()
    dates = date_cases()
    classification = classification_cases()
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
    }
    vectors_text = json.dumps(data, indent=2) + "\n"

    arithmetic_ids = ", ".join(f'"{case["id"]}"' for case in arithmetic)
    arithmetic_pairs = ",\n    ".join(
        f'({case["num"]}_i128, {case["den"]}_i128)' for case in arithmetic
    )
    date_ids = ", ".join(f'"{case["id"]}"' for case in dates)
    date_rows = ",\n    ".join(
        f'({case["year"]}, {case["month"]}, {case["day"]}, {case["offset"]})' for case in dates
    )
    classification_ids = ", ".join(f'"{case["id"]}"' for case in classification)
    classification_rows = ",\n    ".join(
        f'({str(case["is_equity"]).lower()}, ({_ints(case["buy"])}), '
        f'({_ints(case["sell"])}), ({_ints(case["slab"])}))'
        for case in classification
    )
    rust_text = f"""// @generated
// GENERATED FILE - DO NOT EDIT
// Generated by scripts/formal/generate_refinement_vectors.py.

/// Case ids, aligned with [`ARITHMETIC_CASES`].
pub static ARITHMETIC_IDS: &[&str] = &[
    {arithmetic_ids},
];

/// `(numerator, positive denominator)` inputs for `round_div_nearest_even`.
pub static ARITHMETIC_CASES: &[(i128, i128)] = &[
    {arithmetic_pairs},
];

/// Case ids, aligned with [`DATE_CASES`].
pub static DATE_IDS: &[&str] = &[
    {date_ids},
];

/// `(year, month, day, months offset)` inputs for `add_months`.
pub static DATE_CASES: &[(i32, u8, u8, i32)] = &[
    {date_rows},
];

/// Case ids, aligned with [`CLASSIFICATION_CASES`].
pub static CLASSIFICATION_IDS: &[&str] = &[
    {classification_ids},
];

/// `(is_equity, buy, sell, slab)` inputs for `classify`.
pub static CLASSIFICATION_CASES: &[(bool, (i32, u8, u8), (i32, u8, u8), (i128, i128))] = &[
    {classification_rows},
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
