//! Emits refinement observations for the shared vector corpus.
//!
//! Run by `backend-rs/scripts/verify-formal.sh`; the output feeds
//! `scripts/formal/generate_refinement_lean.py`, which turns every observation
//! into a `by decide` Lean theorem about the matching model.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use portfolio_exact::arithmetic::Rate;
use portfolio_exact::date::{AdvanceTaxQuarter, CivilDate, advance_tax_quarter};
use portfolio_exact::performance::{XirrGuardDecision, xirr_guard};
use portfolio_exact::tax::loss_setoff::apply_capital_loss_set_off_with_slab;
use portfolio_exact::tax::{HoldingKind, TaxKind, TaxSectionKind, classify, compute_deemed_cost};

include!("support/refinement_vectors.rs");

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
        let result =
            portfolio_exact::date::add_months(CivilDate::new(*year, *month, *day), *offset)
                .expect("refinement vectors must be valid dates");
        println!(
            "REFINE|{id}|1,{},{},{}",
            result.year, result.month, result.day
        );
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
    for (
        id,
        (is_equity, (buy_year, buy_month, buy_day), (sell_year, sell_month, sell_day), slab),
    ) in CLASSIFICATION_IDS.iter().zip(CLASSIFICATION_CASES.iter())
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

#[test]
#[ignore = "run by verify-formal.sh"]
fn emit_grandfathering_observations() {
    for (
        id,
        (
            is_equity,
            (buy_year, buy_month, buy_day),
            (sell_year, sell_month, sell_day),
            units,
            actual_nav,
            sell_nav,
            grandfather_nav,
            is_anchor,
        ),
    ) in GRANDFATHERING_IDS.iter().zip(GRANDFATHERING_CASES.iter())
    {
        let result = compute_deemed_cost(
            CivilDate::new(*buy_year, *buy_month, *buy_day),
            CivilDate::new(*sell_year, *sell_month, *sell_day),
            *units,
            *actual_nav,
            *sell_nav,
            *grandfather_nav,
            *is_equity,
            *is_anchor,
        )
        .expect("refinement vectors must be in the deemed-cost kernel domain");
        println!(
            "REFINE|{id}|{},{},{},{}",
            result.deemed_cost,
            u8::from(result.is_grandfathered),
            result.fmv_nav,
            result.total_fmv
        );
    }
}

#[test]
#[ignore = "run by verify-formal.sh"]
fn emit_loss_set_off_observations() {
    for (id, (stcg, ltcg, slab)) in LOSS_SET_OFF_IDS.iter().zip(LOSS_SET_OFF_CASES.iter()) {
        let (out_stcg, out_ltcg, out_slab) =
            apply_capital_loss_set_off_with_slab(*stcg, *ltcg, *slab)
                .expect("refinement vectors must be in the set-off kernel domain");
        println!("REFINE|{id}|{out_stcg},{out_ltcg},{out_slab}");
    }
}

fn advance_quarter_ordinal(quarter: AdvanceTaxQuarter) -> i128 {
    match quarter {
        AdvanceTaxQuarter::Q1 => 1,
        AdvanceTaxQuarter::Q2A => 2,
        AdvanceTaxQuarter::Q2B => 3,
        AdvanceTaxQuarter::Q3 => 4,
        AdvanceTaxQuarter::Q4 => 5,
        AdvanceTaxQuarter::Q5 => 6,
    }
}

#[test]
#[ignore = "run by verify-formal.sh"]
fn emit_advance_tax_observations() {
    for (id, (year, month, day)) in ADVANCE_TAX_IDS.iter().zip(ADVANCE_TAX_CASES.iter()) {
        let quarter = advance_tax_quarter(CivilDate::new(*year, *month, *day));
        println!("REFINE|{id}|{}", advance_quarter_ordinal(quarter));
    }
}

fn xirr_guard_ordinal(decision: XirrGuardDecision) -> i128 {
    match decision {
        XirrGuardDecision::InvalidFlowDirections => 1,
        XirrGuardDecision::AbsoluteReturn => 2,
        XirrGuardDecision::Annualized => 3,
    }
}

#[test]
#[ignore = "run by verify-formal.sh"]
fn emit_performance_guard_observations() {
    for (id, (days, invested, redeemed)) in PERFORMANCE_GUARD_IDS
        .iter()
        .zip(PERFORMANCE_GUARD_CASES.iter())
    {
        let decision = xirr_guard(*days, *invested, *redeemed);
        println!("REFINE|{id}|{}", xirr_guard_ordinal(decision));
    }
}
