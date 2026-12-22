//! Emits refinement observations for the shared vector corpus.
//!
//! Run by `backend-rs/scripts/verify-formal.sh`; the output feeds
//! `scripts/formal/generate_refinement_lean.py`, which turns every observation
//! into a `by decide` Lean theorem about the matching model.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use portfolio_exact::arithmetic::Rate;
use portfolio_exact::date::CivilDate;
use portfolio_exact::tax::{HoldingKind, TaxKind, TaxSectionKind, classify};

include!("refinement_vectors.rs");

#[test]
#[ignore = "run by verify-formal.sh"]
fn emit_refinement_observations() {
    for (id, (num, den)) in ARITHMETIC_IDS.iter().zip(ARITHMETIC_CASES.iter()) {
        let result = portfolio_exact::arithmetic::round_div_nearest_even(*num, *den)
            .expect("refinement vectors must stay in the kernel domain");
        println!("REFINE|{id}|{result}");
    }
}

#[test]
#[ignore = "run by verify-formal.sh"]
fn emit_date_observations() {
    for (id, (year, month, day, offset)) in DATE_IDS.iter().zip(DATE_CASES.iter()) {
        let result = portfolio_exact::date::add_months(CivilDate::new(*year, *month, *day), *offset)
            .expect("refinement vectors must be valid dates");
        println!("REFINE|{id}|1,{},{},{}", result.year, result.month, result.day);
    }
}

fn holding_ordinal(kind: HoldingKind) -> i128 {
    match kind {
        HoldingKind::ShortTerm => 1,
        HoldingKind::LongTerm => 2,
    }
}

fn tax_kind_ordinal(kind: TaxKind) -> i128 {
    match kind {
        TaxKind::Stcg => 1,
        TaxKind::Ltcg => 2,
        TaxKind::Slab => 3,
    }
}

fn section_ordinal(section: TaxSectionKind) -> i128 {
    match section {
        TaxSectionKind::Sec111A15 => 1,
        TaxSectionKind::Sec111A20 => 2,
        TaxSectionKind::Sec112A10 => 3,
        TaxSectionKind::Sec112A12_5 => 4,
        TaxSectionKind::Sec50AA => 5,
        TaxSectionKind::Sec112Debt12_5 => 6,
        TaxSectionKind::Sec112Debt20 => 7,
        TaxSectionKind::Slab => 8,
    }
}

#[test]
#[ignore = "run by verify-formal.sh"]
fn emit_classification_observations() {
    for (id, (is_equity, (buy_year, buy_month, buy_day), (sell_year, sell_month, sell_day), slab)) in
        CLASSIFICATION_IDS
            .iter()
            .zip(CLASSIFICATION_CASES.iter())
    {
        let result = classify(
            *is_equity,
            CivilDate::new(*buy_year, *buy_month, *buy_day),
            CivilDate::new(*sell_year, *sell_month, *sell_day),
            Rate {
                numerator: slab.0,
                denominator: slab.1,
            },
        )
        .expect("refinement vectors must be valid classification inputs");
        println!(
            "REFINE|{id}|{},{},{},{},{},{}",
            holding_ordinal(result.holding_kind),
            tax_kind_ordinal(result.tax_kind),
            section_ordinal(result.section_kind),
            result.rate.numerator,
            result.rate.denominator,
            result.holding_days
        );
    }
}
