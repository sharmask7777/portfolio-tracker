//! Direct tests for exact tax set-off, advance tax, ITR invariant, and rule kernels.
#![allow(clippy::unwrap_used)]

use portfolio_exact::arithmetic::{KernelError, Paise, Rate};
use portfolio_exact::date::{
    AdvanceTaxQuarter, CivilDate, advance_tax_quarter, cost_inflation_index, elss_lock_in_expiry,
};
use portfolio_exact::tax::advance::{
    GainPoint, SectionPoint, annual_aggregate, table_f_quarter_totals,
};
use portfolio_exact::tax::itr::{
    ItrInvariantErrorKind, ItrInvariantInput, TableFQuarterNumeric, check_itr_invariants,
    check_table_f_quarter, section_112a_exemption_limit,
};
use portfolio_exact::tax::loss_setoff::apply_capital_loss_set_off_with_slab;
use portfolio_exact::tax::rules::{
    ExitLoadCategory, SellSimulationInput, exit_load_amount, exit_load_rate, harvest_cap,
    harvestable_gain, is_lot_locked, simulate_sell_numeric,
};
use portfolio_exact::tax::{HoldingKind, TaxKind, TaxSectionKind, aggregate_section_totals};

fn date(year: i32, month: u8, day: u8) -> CivilDate {
    CivilDate { year, month, day }
}

fn rate(numerator: i128, denominator: i128) -> Rate {
    Rate {
        numerator,
        denominator,
    }
}

fn paise(rupees: i128) -> Paise {
    rupees * 100
}

fn units4(value: i128) -> i128 {
    value * 10_000
}

fn nav4(value: i128) -> i128 {
    value * 10_000
}

#[test]
fn golden_loss_setoff_vectors() {
    // lso_01: LTCL cannot absorb STCG.
    assert_eq!(
        apply_capital_loss_set_off_with_slab(paise(50_000), paise(-40_000), 0).unwrap(),
        (paise(50_000), 0, 0)
    );
    // lso_02: STCL absorbs LTCG.
    assert_eq!(
        apply_capital_loss_set_off_with_slab(paise(-30_000), paise(50_000), 0).unwrap(),
        (0, paise(20_000), 0)
    );
    // lso_03: STCL exceeds LTCG.
    assert_eq!(
        apply_capital_loss_set_off_with_slab(paise(-60_000), paise(40_000), 0).unwrap(),
        (0, 0, 0)
    );
    // lso_04: Slab STCL absorbs STCG then LTCG.
    assert_eq!(
        apply_capital_loss_set_off_with_slab(paise(15_000), paise(25_000), paise(-20_000)).unwrap(),
        (0, paise(20_000), 0)
    );
    // lso_05: all losses.
    assert_eq!(
        apply_capital_loss_set_off_with_slab(paise(-15_000), paise(-25_000), paise(-10_000))
            .unwrap(),
        (0, 0, 0)
    );
    // lso_06: all gains.
    assert_eq!(
        apply_capital_loss_set_off_with_slab(paise(30_000), paise(50_000), paise(20_000)).unwrap(),
        (paise(30_000), paise(50_000), paise(20_000))
    );
    // Exhaustive helper vector: STCL waterfall slab -> STCG -> LTCG.
    assert_eq!(
        apply_capital_loss_set_off_with_slab(paise(-20_000), paise(60_000), paise(10_000)).unwrap(),
        (0, paise(50_000), 0)
    );
    // Slab loss (Section 50AA) also offsets slab gain first when STCG has a loss.
    assert_eq!(
        apply_capital_loss_set_off_with_slab(paise(-20_000), paise(60_000), paise(10_000)).unwrap(),
        (0, paise(50_000), 0)
    );
    // i128::MIN loss magnitude overflows checked negation.
    assert_eq!(
        apply_capital_loss_set_off_with_slab(i128::MIN, 0, 0),
        Err(KernelError::Overflow)
    );
}

#[test]
fn advance_tax_quarter_boundaries_and_fiscal_year_wrap() {
    let cases = [
        (date(2024, 4, 1), AdvanceTaxQuarter::Q1),
        (date(2024, 6, 15), AdvanceTaxQuarter::Q1),
        (date(2024, 6, 16), AdvanceTaxQuarter::Q2A),
        (date(2024, 7, 22), AdvanceTaxQuarter::Q2A),
        (date(2024, 7, 23), AdvanceTaxQuarter::Q2B),
        (date(2024, 9, 15), AdvanceTaxQuarter::Q2B),
        (date(2024, 9, 16), AdvanceTaxQuarter::Q3),
        (date(2024, 12, 15), AdvanceTaxQuarter::Q3),
        (date(2024, 12, 16), AdvanceTaxQuarter::Q4),
        (date(2025, 1, 20), AdvanceTaxQuarter::Q4),
        (date(2025, 3, 15), AdvanceTaxQuarter::Q4),
        (date(2025, 3, 16), AdvanceTaxQuarter::Q5),
        (date(2025, 3, 25), AdvanceTaxQuarter::Q5),
        (date(2025, 3, 31), AdvanceTaxQuarter::Q5),
    ];
    for (day, expected) in cases {
        assert_eq!(advance_tax_quarter(day), expected);
    }
    // Golden advance-tax vectors.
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
fn table_f_totals_and_section_totals_are_numeric_sums() {
    let points = [
        GainPoint {
            quarter: AdvanceTaxQuarter::Q2B,
            section: TaxSectionKind::Sec112A12_5,
            gain: paise(10_000),
            tax_before_cess: paise(1_250),
            cess: paise(50),
            estimated_tax: paise(1_300),
        },
        GainPoint {
            quarter: AdvanceTaxQuarter::Q2B,
            section: TaxSectionKind::Sec111A20,
            gain: paise(2_000),
            tax_before_cess: paise(400),
            cess: paise(16),
            estimated_tax: paise(416),
        },
        GainPoint {
            quarter: AdvanceTaxQuarter::Q4,
            section: TaxSectionKind::Sec50AA,
            gain: paise(-500),
            tax_before_cess: 0,
            cess: 0,
            estimated_tax: 0,
        },
    ];
    let totals = table_f_quarter_totals(&points).unwrap();
    assert_eq!(totals[2].total_gain, paise(12_000));
    assert_eq!(totals[2].estimated_tax, paise(1_716));
    assert_eq!(totals[2].buckets[3], paise(10_000));
    assert_eq!(totals[2].buckets[1], paise(2_000));
    assert_eq!(totals[4].total_gain, paise(-500));
    assert_eq!(totals[4].buckets[6], paise(-500));
    assert_eq!(totals[0].total_gain, 0);
    let annual = annual_aggregate(&points).unwrap();
    assert_eq!(annual.total_gain, paise(11_500));
    assert_eq!(annual.estimated_tax, paise(1_716));
    assert_eq!(
        totals.iter().map(|q| q.total_gain).sum::<i128>(),
        annual.total_gain
    );

    let section_points = [
        SectionPoint {
            section: TaxSectionKind::Sec112A12_5,
            gross_consideration: paise(20_000),
            cost_of_acquisition: paise(10_000),
            deemed_cost_of_acquisition: paise(10_000),
            transfer_expenses: 0,
            gain: paise(10_000),
            tax_before_cess: paise(1_250),
            cess: paise(50),
            estimated_tax: paise(1_300),
        },
        SectionPoint {
            section: TaxSectionKind::Sec112A12_5,
            gross_consideration: paise(5_000),
            cost_of_acquisition: paise(4_000),
            deemed_cost_of_acquisition: paise(4_000),
            transfer_expenses: 0,
            gain: paise(1_000),
            tax_before_cess: paise(125),
            cess: paise(5),
            estimated_tax: paise(130),
        },
    ];
    let section_totals = aggregate_section_totals(&section_points).unwrap();
    let ltcg = section_totals[3].unwrap();
    assert_eq!(ltcg.gross_consideration, paise(25_000));
    assert_eq!(ltcg.total_gain, paise(11_000));
    assert_eq!(ltcg.total_tax, paise(1_430));
    assert!(section_totals[0].is_none());
}

#[test]
fn itr_invariant_predicates_and_limits() {
    assert_eq!(section_112a_exemption_limit(2024), paise(125_000));
    assert_eq!(section_112a_exemption_limit(2023), paise(100_000));

    let base = ItrInvariantInput {
        financial_year_start: 2024,
        quarterly_gain_sum: paise(100_000),
        net_realized: paise(100_000),
        exempt_ltcg_112a: paise(80_000),
        eligible_ltcg_112a: None,
        taxable_stcg: paise(20_000),
        taxable_ltcg: 0,
        taxable_slab: 0,
        realized_stcg: paise(20_000),
        realized_ltcg: 0,
        realized_slab: 0,
    };
    assert!(check_itr_invariants(&base).is_ok());

    let mismatch = check_itr_invariants(&ItrInvariantInput {
        quarterly_gain_sum: paise(100),
        net_realized: paise(500),
        ..base
    })
    .unwrap_err();
    assert_eq!(mismatch.kind, ItrInvariantErrorKind::QuarterlyMismatch);
    assert_eq!(mismatch.value, paise(100));
    assert_eq!(mismatch.related, paise(500));

    let negative = check_itr_invariants(&ItrInvariantInput {
        exempt_ltcg_112a: paise(-5_000),
        ..base
    })
    .unwrap_err();
    assert_eq!(negative.kind, ItrInvariantErrorKind::NegativeExemption);
    assert_eq!(negative.value, paise(-5_000));

    let exceeds = check_itr_invariants(&ItrInvariantInput {
        exempt_ltcg_112a: paise(130_000),
        ..base
    })
    .unwrap_err();
    assert_eq!(exceeds.kind, ItrInvariantErrorKind::ExemptionExceedsLimit);
    assert_eq!(exceeds.value, paise(130_000));
    assert_eq!(exceeds.related, paise(125_000));

    let pre_budget = check_itr_invariants(&ItrInvariantInput {
        financial_year_start: 2023,
        exempt_ltcg_112a: paise(105_000),
        ..base
    })
    .unwrap_err();
    assert_eq!(
        pre_budget.kind,
        ItrInvariantErrorKind::ExemptionExceedsLimit
    );
    assert_eq!(pre_budget.related, paise(100_000));

    let negative_gain = check_itr_invariants(&ItrInvariantInput {
        taxable_stcg: paise(-50),
        taxable_ltcg: paise(150),
        realized_stcg: paise(-50),
        realized_ltcg: paise(150),
        ..base
    })
    .unwrap_err();
    assert_eq!(
        negative_gain.kind,
        ItrInvariantErrorKind::NegativeTaxableGain
    );
    assert_eq!(negative_gain.value, paise(-50));

    let valid_quarter = TableFQuarterNumeric {
        bucket_sum: paise(1_000),
        total_gain: paise(1_000),
        tax_before_cess: paise(125),
        cess: paise(5),
        estimated_tax: paise(130),
        quarter_total: Some(paise(130)),
    };
    assert!(check_table_f_quarter(&valid_quarter).is_ok());
    let bad_bucket = check_table_f_quarter(&TableFQuarterNumeric {
        bucket_sum: paise(999),
        ..valid_quarter
    })
    .unwrap_err();
    assert_eq!(bad_bucket.kind, ItrInvariantErrorKind::TableFBucketMismatch);
    let bad_tax = check_table_f_quarter(&TableFQuarterNumeric {
        cess: paise(4),
        ..valid_quarter
    })
    .unwrap_err();
    assert_eq!(bad_tax.kind, ItrInvariantErrorKind::TableFTaxMismatch);
}

#[test]
fn elss_lock_in_leap_day_and_locked_units() {
    assert_eq!(
        elss_lock_in_expiry(date(2016, 2, 29)).unwrap(),
        date(2019, 2, 28)
    );
    assert_eq!(
        elss_lock_in_expiry(date(2023, 1, 1)).unwrap(),
        date(2026, 1, 1)
    );
    assert!(is_lot_locked(date(2023, 1, 1), date(2025, 3, 15)).unwrap());
    assert!(!is_lot_locked(date(2023, 1, 1), date(2026, 1, 1)).unwrap());
    assert!(!is_lot_locked(date(2016, 2, 29), date(2019, 2, 28)).unwrap());
}

#[test]
fn exit_load_tiers_and_metadata_rates() {
    // Liquid graduated schedule (0..=6 days), zero afterwards.
    assert_eq!(
        exit_load_rate(ExitLoadCategory::Liquid, 0),
        rate(70, 1_000_000)
    );
    assert_eq!(
        exit_load_rate(ExitLoadCategory::Liquid, 1),
        rate(70, 1_000_000)
    );
    assert_eq!(
        exit_load_rate(ExitLoadCategory::Liquid, 2),
        rate(65, 1_000_000)
    );
    assert_eq!(
        exit_load_rate(ExitLoadCategory::Liquid, 6),
        rate(45, 1_000_000)
    );
    assert_eq!(exit_load_rate(ExitLoadCategory::Liquid, 7), rate(0, 1));
    // Arbitrage: 0.25% below 30 days.
    assert_eq!(
        exit_load_rate(ExitLoadCategory::Arbitrage, 29),
        rate(25, 10_000)
    );
    assert_eq!(exit_load_rate(ExitLoadCategory::Arbitrage, 30), rate(0, 1));
    // Equity 1% below 365 days; debt 0.5% below 90 days.
    assert_eq!(exit_load_rate(ExitLoadCategory::Equity, 364), rate(1, 100));
    assert_eq!(exit_load_rate(ExitLoadCategory::Equity, 365), rate(0, 1));
    assert_eq!(exit_load_rate(ExitLoadCategory::Debt, 89), rate(5, 1_000));
    assert_eq!(exit_load_rate(ExitLoadCategory::Debt, 90), rate(0, 1));
    // Parag Parikh Flexi: 2% < 365d, 1% < 730d, then 0.
    assert_eq!(
        exit_load_rate(ExitLoadCategory::ParagParikhFlexi, 364),
        rate(2, 100)
    );
    assert_eq!(
        exit_load_rate(ExitLoadCategory::ParagParikhFlexi, 365),
        rate(1, 100)
    );
    assert_eq!(
        exit_load_rate(ExitLoadCategory::ParagParikhFlexi, 730),
        rate(0, 1)
    );
    assert_eq!(exit_load_rate(ExitLoadCategory::Exempt, 0), rate(0, 1));
    assert_eq!(exit_load_rate(ExitLoadCategory::Overnight, 0), rate(0, 1));

    let buy = date(2024, 1, 1);
    let sell = date(2024, 1, 15);
    assert_eq!(
        exit_load_amount(paise(100_000), ExitLoadCategory::Arbitrage, buy, sell, None).unwrap(),
        paise(250)
    );
    assert_eq!(
        exit_load_amount(
            paise(100_000),
            ExitLoadCategory::Exempt,
            buy,
            sell,
            Some(rate(1, 100))
        )
        .unwrap(),
        paise(1_000)
    );
    assert_eq!(
        exit_load_amount(paise(100_000), ExitLoadCategory::Equity, buy, sell, None).unwrap(),
        paise(1_000)
    );
    assert_eq!(
        exit_load_amount(
            paise(100_000),
            ExitLoadCategory::Exempt,
            buy,
            sell,
            Some(rate(1, 0))
        ),
        Err(KernelError::DivisionByZero)
    );
}

#[test]
fn harvest_cap_never_exceeds_remaining_exemption() {
    assert_eq!(
        harvest_cap(paise(125_000), paise(50_000)).unwrap(),
        paise(75_000)
    );
    assert_eq!(harvest_cap(paise(125_000), paise(200_000)).unwrap(), 0);
    assert_eq!(harvest_cap(paise(125_000), paise(125_000)).unwrap(), 0);
    assert_eq!(
        harvestable_gain(paise(50_000), paise(75_000)).unwrap(),
        paise(50_000)
    );
    assert_eq!(
        harvestable_gain(paise(200_000), paise(75_000)).unwrap(),
        paise(75_000)
    );
    assert_eq!(harvestable_gain(paise(50_000), 0).unwrap(), 0);
    assert_eq!(harvestable_gain(paise(50_000), paise(-10)).unwrap(), 0);
}

#[test]
fn simulate_sell_matches_ltcg_and_stcg_withdrawal_scenarios() {
    let ltcg = simulate_sell_numeric(SellSimulationInput {
        is_equity: true,
        buy_date: date(2023, 1, 1),
        sell_date: date(2024, 8, 1),
        units: units4(100),
        buy_nav: nav4(100),
        sell_nav: nav4(200),
        tax_slab: rate(3, 10),
        grandfather_nav: None,
        exit_load_rate: rate(0, 1),
    })
    .unwrap();
    assert_eq!(ltcg.estimated_value, paise(20_000));
    assert_eq!(ltcg.exit_load, 0);
    assert_eq!(ltcg.gross_consideration, paise(20_000));
    assert_eq!(ltcg.deemed_cost_of_acquisition, paise(10_000));
    assert_eq!(ltcg.gain, paise(10_000));
    assert_eq!(ltcg.tax_before_cess, paise(1_250));
    assert_eq!(ltcg.cess, paise(50));
    assert_eq!(ltcg.estimated_tax, paise(1_300));
    assert_eq!(ltcg.tax_class.tax_kind, TaxKind::Ltcg);
    assert_eq!(ltcg.tax_class.section_kind, TaxSectionKind::Sec112A12_5);
    assert_eq!(ltcg.tax_class.holding_kind, HoldingKind::LongTerm);
    assert_eq!(ltcg.tax_rate, rate(1, 8));
    assert!(!ltcg.is_grandfathered);

    let stcg = simulate_sell_numeric(SellSimulationInput {
        is_equity: true,
        buy_date: date(2024, 5, 1),
        sell_date: date(2024, 8, 1),
        units: units4(100),
        buy_nav: nav4(100),
        sell_nav: nav4(200),
        tax_slab: rate(3, 10),
        grandfather_nav: None,
        exit_load_rate: rate(1, 100),
    })
    .unwrap();
    assert_eq!(stcg.estimated_value, paise(20_000));
    assert_eq!(stcg.exit_load, paise(200));
    assert_eq!(stcg.gain, paise(9_800));
    assert_eq!(stcg.tax_before_cess, 196_000);
    assert_eq!(stcg.cess, 7_840);
    assert_eq!(stcg.estimated_tax, 203_840);
    assert_eq!(stcg.tax_class.tax_kind, TaxKind::Stcg);
    assert_eq!(stcg.tax_class.section_kind, TaxSectionKind::Sec111A20);
    assert_eq!(stcg.tax_rate, rate(1, 5));

    let loss = simulate_sell_numeric(SellSimulationInput {
        is_equity: true,
        buy_date: date(2024, 1, 1),
        sell_date: date(2024, 10, 1),
        units: units4(10),
        buy_nav: nav4(100),
        sell_nav: nav4(80),
        tax_slab: rate(3, 10),
        grandfather_nav: None,
        exit_load_rate: rate(0, 1),
    })
    .unwrap();
    assert_eq!(loss.estimated_value, paise(800));
    assert_eq!(loss.gain, paise(-200));
    assert_eq!(loss.tax_before_cess, 0);
    assert_eq!(loss.cess, 0);
    assert_eq!(loss.estimated_tax, 0);
}

#[test]
fn cost_inflation_index_table_is_complete() {
    for year in 2001..=2025 {
        assert!(cost_inflation_index(year).is_some());
    }
    assert!(cost_inflation_index(1999).is_none());
}
