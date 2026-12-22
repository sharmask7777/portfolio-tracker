//! Direct unit tests for exact date, tax classification, and grandfathering kernels.
#![allow(clippy::unwrap_used)]

use portfolio_exact::arithmetic::Rate;
use portfolio_exact::date::{
    AdvanceTaxQuarter, CivilDate, add_months, advance_tax_quarter, cost_inflation_index,
    days_between, financial_year_start_year,
};
use portfolio_exact::tax::{
    HoldingKind, TaxKind, TaxSectionKind, calculate_gain_with_expenses, classify,
    compute_deemed_cost,
};

fn date(year: i32, month: u8, day: u8) -> CivilDate {
    CivilDate { year, month, day }
}

fn rate(numerator: i128, denominator: i128) -> Rate {
    Rate {
        numerator,
        denominator,
    }
}

fn units4(value: i128) -> i128 {
    value * 10_000
}

fn nav4(value: i128) -> i128 {
    value * 10_000
}

fn paise(value: i128) -> i128 {
    value * 100
}

#[test]
fn add_months_clamps_leap_day_like_chrono_months() {
    assert_eq!(
        add_months(date(2016, 2, 29), 12).unwrap(),
        date(2017, 2, 28)
    );
    assert_eq!(
        add_months(date(2016, 2, 29), 48).unwrap(),
        date(2020, 2, 29)
    );
    assert_eq!(add_months(date(2024, 1, 31), 1).unwrap(), date(2024, 2, 29));
}

#[test]
fn leap_day_anniversary_is_long_term_for_equity() {
    let result = classify(true, date(2016, 2, 29), date(2017, 2, 28), rate(3, 10)).unwrap();

    assert_eq!(result.holding_kind, HoldingKind::LongTerm);
    assert_eq!(result.tax_kind, TaxKind::Ltcg);
    assert_eq!(result.section_kind, TaxSectionKind::Sec112A10);
    assert_eq!(result.rate, rate(1, 10));
    assert_eq!(result.holding_days, 365);
}

#[test]
fn debt_threshold_uses_sale_date_and_budget_cutoff() {
    let pre_budget = classify(false, date(2020, 1, 10), date(2024, 1, 15), rate(3, 10)).unwrap();
    assert_eq!(pre_budget.holding_kind, HoldingKind::LongTerm);
    assert_eq!(pre_budget.tax_kind, TaxKind::Ltcg);
    assert_eq!(pre_budget.section_kind, TaxSectionKind::Sec112Debt20);
    assert_eq!(pre_budget.rate, rate(1, 5));
    assert_eq!(pre_budget.holding_days, 1466);

    let post_budget = classify(false, date(2020, 1, 10), date(2024, 8, 1), rate(3, 10)).unwrap();
    assert_eq!(post_budget.holding_kind, HoldingKind::LongTerm);
    assert_eq!(post_budget.tax_kind, TaxKind::Ltcg);
    assert_eq!(post_budget.section_kind, TaxSectionKind::Sec112Debt12_5);
    assert_eq!(post_budget.rate, rate(1, 8));
    assert_eq!(post_budget.holding_days, 1665);

    let pre_budget_short =
        classify(false, date(2022, 7, 22), date(2024, 7, 22), rate(3, 10)).unwrap();
    assert_eq!(pre_budget_short.holding_kind, HoldingKind::ShortTerm);
    assert_eq!(pre_budget_short.tax_kind, TaxKind::Slab);
    assert_eq!(pre_budget_short.section_kind, TaxSectionKind::Slab);
}

#[test]
fn budget_2024_cutoff_day_before_and_on() {
    let day_before = classify(true, date(2024, 1, 1), date(2024, 7, 22), rate(3, 10)).unwrap();
    assert_eq!(day_before.holding_kind, HoldingKind::ShortTerm);
    assert_eq!(day_before.tax_kind, TaxKind::Stcg);
    assert_eq!(day_before.section_kind, TaxSectionKind::Sec111A15);
    assert_eq!(day_before.rate, rate(3, 20));
    assert_eq!(day_before.holding_days, 203);

    let on_cutoff = classify(true, date(2024, 1, 1), date(2024, 7, 23), rate(3, 10)).unwrap();
    assert_eq!(on_cutoff.holding_kind, HoldingKind::ShortTerm);
    assert_eq!(on_cutoff.tax_kind, TaxKind::Stcg);
    assert_eq!(on_cutoff.section_kind, TaxSectionKind::Sec111A20);
    assert_eq!(on_cutoff.rate, rate(1, 5));
    assert_eq!(on_cutoff.holding_days, 204);
}

#[test]
fn section_50aa_purchase_cutoff_is_2023_04_01() {
    let on_cutoff = classify(false, date(2023, 4, 1), date(2026, 5, 1), rate(3, 10)).unwrap();
    assert_eq!(on_cutoff.holding_kind, HoldingKind::ShortTerm);
    assert_eq!(on_cutoff.tax_kind, TaxKind::Slab);
    assert_eq!(on_cutoff.section_kind, TaxSectionKind::Sec50AA);
    assert_eq!(on_cutoff.rate, rate(3, 10));

    let day_before = classify(false, date(2023, 3, 31), date(2026, 5, 1), rate(3, 10)).unwrap();
    assert_eq!(day_before.section_kind, TaxSectionKind::Sec112Debt12_5);
    assert_eq!(day_before.holding_kind, HoldingKind::LongTerm);
}

#[test]
fn dates_helpers_mirror_calendar_and_statutory_tables() {
    assert_eq!(
        days_between(date(2024, 1, 10), date(2024, 5, 15)).unwrap(),
        126
    );
    assert_eq!(financial_year_start_year(date(2024, 3, 31)), 2023);
    assert_eq!(financial_year_start_year(date(2024, 4, 1)), 2024);
    assert_eq!(cost_inflation_index(2001), Some(100));
    assert_eq!(cost_inflation_index(2024), Some(363));
    assert_eq!(cost_inflation_index(2026), None);
    assert_eq!(
        advance_tax_quarter(date(2024, 5, 10)),
        AdvanceTaxQuarter::Q1
    );
    assert_eq!(
        advance_tax_quarter(date(2024, 7, 15)),
        AdvanceTaxQuarter::Q2A
    );
    assert_eq!(
        advance_tax_quarter(date(2024, 7, 25)),
        AdvanceTaxQuarter::Q2B
    );
    assert_eq!(
        advance_tax_quarter(date(2024, 11, 10)),
        AdvanceTaxQuarter::Q3
    );
    assert_eq!(
        advance_tax_quarter(date(2025, 1, 20)),
        AdvanceTaxQuarter::Q4
    );
    assert_eq!(
        advance_tax_quarter(date(2025, 3, 25)),
        AdvanceTaxQuarter::Q5
    );
}

#[test]
fn grandfathering_branch_sale_gt_fmv_gt_buy() {
    let deemed = compute_deemed_cost(
        date(2017, 1, 10),
        date(2024, 8, 1),
        units4(100),
        nav4(100),
        nav4(300),
        Some(nav4(200)),
        true,
        false,
    )
    .unwrap();
    assert_eq!(deemed.deemed_cost, paise(20_000));
    assert!(deemed.is_grandfathered);
    assert_eq!(deemed.fmv_nav, nav4(200));
    assert_eq!(deemed.total_fmv, paise(20_000));

    let gain = calculate_gain_with_expenses(
        true,
        date(2017, 1, 10),
        date(2024, 8, 1),
        units4(100),
        nav4(100),
        nav4(300),
        rate(3, 10),
        Some(nav4(200)),
        0,
        false,
    )
    .unwrap();
    assert_eq!(gain.gross_consideration, paise(30_000));
    assert_eq!(gain.deemed_cost_of_acquisition, paise(20_000));
    assert_eq!(gain.gain, paise(10_000));
    assert_eq!(gain.tax_before_cess, 125_000);
    assert_eq!(gain.cess, 5_000);
    assert_eq!(gain.estimated_tax, 130_000);
    assert_eq!(gain.tax_rate, rate(1, 8));
    assert_eq!(gain.tax_class.section_kind, TaxSectionKind::Sec112A12_5);
    assert_eq!(gain.tax_class.holding_kind, HoldingKind::LongTerm);
    assert_eq!(gain.tax_class.tax_kind, TaxKind::Ltcg);
    assert!(gain.is_grandfathered);
}

#[test]
fn grandfathering_branch_buy_lt_sell_lt_fmv_loss_limitation() {
    let gain = calculate_gain_with_expenses(
        true,
        date(2016, 5, 12),
        date(2024, 8, 1),
        units4(100),
        nav4(100),
        nav4(180),
        rate(3, 10),
        Some(nav4(250)),
        0,
        false,
    )
    .unwrap();
    assert_eq!(gain.deemed_cost_of_acquisition, paise(18_000));
    assert_eq!(gain.gain, 0);
    assert_eq!(gain.tax_before_cess, 0);
    assert_eq!(gain.cess, 0);
    assert_eq!(gain.estimated_tax, 0);
    assert!(gain.is_grandfathered);
}

#[test]
fn grandfathering_branch_sell_lt_buy_lt_fmv_preserves_loss() {
    let gain = calculate_gain_with_expenses(
        true,
        date(2017, 6, 1),
        date(2024, 8, 1),
        units4(100),
        nav4(150),
        nav4(120),
        rate(3, 10),
        Some(nav4(180)),
        0,
        false,
    )
    .unwrap();
    assert_eq!(gain.deemed_cost_of_acquisition, paise(15_000));
    assert_eq!(gain.gain, paise(-3_000));
    assert_eq!(gain.tax_before_cess, 0);
    assert_eq!(gain.cess, 0);
    assert_eq!(gain.estimated_tax, 0);
    assert!(gain.is_grandfathered);
}

#[test]
fn grandfathering_branch_buy_gt_fmv_gt_sell_preserves_loss() {
    let deemed = compute_deemed_cost(
        date(2017, 3, 1),
        date(2024, 8, 1),
        units4(50),
        nav4(200),
        nav4(100),
        Some(nav4(150)),
        true,
        false,
    )
    .unwrap();
    assert_eq!(deemed.deemed_cost, paise(10_000));
    assert_eq!(deemed.total_fmv, paise(7_500));
    assert!(deemed.is_grandfathered);

    let gain = calculate_gain_with_expenses(
        true,
        date(2017, 3, 1),
        date(2024, 8, 1),
        units4(50),
        nav4(200),
        nav4(100),
        rate(3, 10),
        Some(nav4(150)),
        0,
        false,
    )
    .unwrap();
    assert_eq!(gain.deemed_cost_of_acquisition, paise(10_000));
    assert_eq!(gain.gain, paise(-5_000));
    assert!(gain.is_grandfathered);
}

fn gain_with_delta_paise(delta_paise: i128) -> portfolio_exact::tax::GainResult {
    calculate_gain_with_expenses(
        true,
        date(2017, 1, 10),
        date(2024, 8, 1),
        units4(100),
        nav4(100),
        nav4(200) + delta_paise,
        rate(3, 10),
        Some(nav4(200)),
        0,
        false,
    )
    .unwrap()
}

#[test]
fn tax_and_four_percent_cess_use_bankers_rounding() {
    // 4 paise * 12.5% = 0.5 paise -> tie rounds to even (0).
    let tie_to_zero = gain_with_delta_paise(4);
    assert_eq!(tie_to_zero.gain, 4);
    assert_eq!(tie_to_zero.tax_before_cess, 0);
    assert_eq!(tie_to_zero.cess, 0);
    assert_eq!(tie_to_zero.estimated_tax, 0);

    // 12 paise * 12.5% = 1.5 paise -> tie rounds to even (2).
    let tie_to_two = gain_with_delta_paise(12);
    assert_eq!(tie_to_two.tax_before_cess, 2);
    assert_eq!(tie_to_two.cess, 0);
    assert_eq!(tie_to_two.estimated_tax, 2);

    // 20 paise * 12.5% = 2.5 paise -> tie rounds to even (2).
    assert_eq!(gain_with_delta_paise(20).tax_before_cess, 2);
    // 28 paise * 12.5% = 3.5 paise -> tie rounds to even (4).
    assert_eq!(gain_with_delta_paise(28).tax_before_cess, 4);

    // 104 paise * 12.5% = 13 paise; cess = 4% of 13 = 0.52 -> 1 paise.
    let cess_rounds_up = gain_with_delta_paise(104);
    assert_eq!(cess_rounds_up.tax_before_cess, 13);
    assert_eq!(cess_rounds_up.cess, 1);
    assert_eq!(cess_rounds_up.estimated_tax, 14);

    // Non-positive gain produces zero tax and cess even for an out-of-band slab.
    let loss = calculate_gain_with_expenses(
        true,
        date(2017, 3, 1),
        date(2024, 8, 1),
        units4(50),
        nav4(200),
        nav4(100),
        rate(3, 10),
        Some(nav4(150)),
        0,
        false,
    )
    .unwrap();
    assert_eq!(loss.tax_before_cess, 0);
    assert_eq!(loss.cess, 0);
    assert_eq!(loss.estimated_tax, 0);
}

#[test]
fn debt_cost_inflation_indexation_matches_existing_behavior() {
    let deemed = compute_deemed_cost(
        date(2020, 1, 1),
        date(2024, 6, 1),
        units4(100),
        nav4(100),
        nav4(150),
        None,
        false,
        false,
    )
    .unwrap();
    assert_eq!(deemed.deemed_cost, 1_256_055);
    assert!(deemed.is_grandfathered);
    assert_eq!(deemed.fmv_nav, 0);
    assert_eq!(deemed.total_fmv, 0);
}
