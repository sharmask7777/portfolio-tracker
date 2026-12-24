#![cfg(kani)]
//! Kani scenario adapters for Section 70 loss set-off, Schedule CG Table F,
//! ITR invariants, ELSS lock-in, exit load, harvesting, and sell simulation.
//!
//! Every adapter calls production `portfolio-exact` kernels with literal
//! fixture inputs. No decimal, chrono, serde, or formatting code is reachable.

use portfolio_exact::arithmetic::{Nav4, Paise, Rate, Units4, apply_rate, nav_times_units};
use portfolio_exact::date::{
    AdvanceTaxQuarter, CivilDate, add_months, advance_tax_quarter, cost_inflation_index,
    days_between, days_in_month, elss_lock_in_expiry,
};
use portfolio_exact::tax::advance::{
    GainPoint, QUARTER_COUNT, SectionPoint, aggregate_section_totals, annual_aggregate,
    quarter_index, section_index, table_f_quarter_totals,
};
use portfolio_exact::tax::itr::{ItrInvariantErrorKind, ItrInvariantInput, check_itr_invariants};
use portfolio_exact::tax::loss_setoff::apply_capital_loss_set_off_with_slab;
use portfolio_exact::tax::regulatory::{
    dtaa_credit_cap_paise, equity_category_eligible, lrs_tcs_paise,
    sgb_redemption_taxable_gain_paise,
};
use portfolio_exact::tax::rules::{
    ExitLoadCategory, SellSimulationInput, exit_load_amount, exit_load_rate, harvest_cap,
    harvestable_gain, is_lot_locked, simulate_sell_numeric,
};
use portfolio_exact::tax::slabs::{
    apply_section_87a_rebate_paise, apply_surcharge_and_cess_paise,
    compute_new_regime_slab_tax_paise, compute_surcharge_rate_bps,
};
use portfolio_exact::tax::{
    HoldingKind, RATE_EQUITY_LTCG_POST_BUDGET, RATE_EQUITY_LTCG_PRE_BUDGET, TaxClass, TaxKind,
    TaxSectionKind, calculate_gain_with_expenses, classify,
};

/// Checks one Section 70 loss set-off scenario against the exact kernel.
pub fn check_loss_set_off_case(
    realized_stcg: Paise,
    realized_ltcg: Paise,
    realized_slab: Paise,
    expected_stcg: Paise,
    expected_ltcg: Paise,
    expected_slab: Paise,
    check_fy_helpers: bool,
) {
    match apply_capital_loss_set_off_with_slab(realized_stcg, realized_ltcg, realized_slab) {
        Ok((stcg, ltcg, slab)) => {
            assert!(stcg == expected_stcg);
            assert!(ltcg == expected_ltcg);
            assert!(slab == expected_slab);
        }
        Err(_) => assert!(false),
    }
    if check_fy_helpers {
        assert!(QUARTER_COUNT == 6);
        match table_f_quarter_totals(&[]) {
            Ok(quarters) => {
                assert!(quarters.len() == 6);
                assert!(quarters[0].total_gain == 0);
                assert!(quarters[5].total_gain == 0);
            }
            Err(_) => assert!(false),
        }
        match aggregate_section_totals(&[]) {
            Ok(totals) => {
                assert!(totals[0].is_none());
                assert!(totals[1].is_none());
                assert!(totals[2].is_none());
                assert!(totals[3].is_none());
                assert!(totals[4].is_none());
                assert!(totals[5].is_none());
                assert!(totals[6].is_none());
                assert!(totals[7].is_none());
            }
            Err(_) => assert!(false),
        }
    }
}

/// Checks one advance-tax quarter boundary scenario.
pub fn check_advance_tax_case(date: CivilDate, expected: AdvanceTaxQuarter) {
    assert!(advance_tax_quarter(date) == expected);
}

/// Numeric single-lot report projection input for FY-scoped/Table F reports.
pub struct ReportTotalsInput {
    /// Whether the lot is equity.
    pub is_equity: bool,
    /// Purchase date.
    pub buy_date: CivilDate,
    /// Realization date.
    pub sell_date: CivilDate,
    /// Units sold scaled by `10^4`.
    pub units: Units4,
    /// Purchase NAV scaled by `10^4`.
    pub buy_nav: Nav4,
    /// Sale NAV scaled by `10^4`.
    pub sell_nav: Nav4,
    /// Investor marginal slab rate.
    pub tax_slab: Rate,
    /// Optional grandfathering FMV NAV scaled by `10^4`.
    pub grandfather_nav: Option<Nav4>,
    /// Expected net gain in paise.
    pub expected_gain: Paise,
    /// Expected tax before cess in paise.
    pub expected_tax_before_cess: Paise,
    /// Expected 4% cess in paise.
    pub expected_cess: Paise,
    /// Expected estimated tax in paise.
    pub expected_estimated_tax: Paise,
    /// Expected tax kind.
    pub expected_tax_kind: TaxKind,
    /// Expected statutory section.
    pub expected_section: TaxSectionKind,
    /// Expected nominal rate.
    pub expected_rate: Rate,
    /// Expected advance-tax quarter.
    pub expected_quarter: AdvanceTaxQuarter,
    /// Expected Table F quarter gain total in paise.
    pub expected_table_f_gain: Paise,
    /// Expected Table F quarter tax total in paise.
    pub expected_table_f_tax: Paise,
    /// Expected section total gain in paise.
    pub expected_section_total_gain: Paise,
    /// Expected section total tax in paise.
    pub expected_section_total_tax: Paise,
}

/// ITR scenario case variants used by generated harnesses.
pub enum ItrFormalCase {
    /// Invariant gate check.
    Invariant {
        /// Numeric invariant input.
        input: ItrInvariantInput,
        /// Expected invariant error (`None` means ok).
        expected_error: Option<ItrInvariantErrorKind>,
        /// Expected primary value.
        expected_value: Paise,
        /// Expected related value.
        expected_related: Paise,
    },
    /// Numeric report totals projection.
    ReportTotals(ReportTotalsInput),
}

fn check_report_totals(input: &ReportTotalsInput) {
    let gain = match calculate_gain_with_expenses(
        input.is_equity,
        input.buy_date,
        input.sell_date,
        input.units,
        input.buy_nav,
        input.sell_nav,
        input.tax_slab,
        input.grandfather_nav,
        0,
        false,
    ) {
        Ok(result) => result,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(gain.gain == input.expected_gain);
    assert!(gain.tax_before_cess == input.expected_tax_before_cess);
    assert!(gain.cess == input.expected_cess);
    assert!(gain.estimated_tax == input.expected_estimated_tax);
    assert!(gain.tax_class.tax_kind == input.expected_tax_kind);
    assert!(gain.tax_class.section_kind == input.expected_section);
    assert!(gain.tax_rate == input.expected_rate);

    let quarter = advance_tax_quarter(input.sell_date);
    assert!(quarter == input.expected_quarter);
    let point = GainPoint {
        quarter,
        section: gain.tax_class.section_kind,
        gain: gain.gain,
        tax_before_cess: gain.tax_before_cess,
        cess: gain.cess,
        estimated_tax: gain.estimated_tax,
    };
    match table_f_quarter_totals(&[point]) {
        Ok(totals) => {
            let quarter_totals = totals[quarter_index(input.expected_quarter)];
            assert!(quarter_totals.total_gain == input.expected_table_f_gain);
            assert!(quarter_totals.estimated_tax == input.expected_table_f_tax);
        }
        Err(_) => assert!(false),
    }
    match annual_aggregate(&[point]) {
        Ok(annual) => {
            assert!(annual.total_gain == input.expected_table_f_gain);
            assert!(annual.estimated_tax == input.expected_table_f_tax);
        }
        Err(_) => assert!(false),
    }
    let cost_of_acquisition = match nav_times_units(input.units, input.buy_nav) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let section_point = SectionPoint {
        section: gain.tax_class.section_kind,
        gross_consideration: gain.gross_consideration,
        cost_of_acquisition,
        deemed_cost_of_acquisition: gain.deemed_cost_of_acquisition,
        transfer_expenses: 0,
        gain: gain.gain,
        tax_before_cess: gain.tax_before_cess,
        cess: gain.cess,
        estimated_tax: gain.estimated_tax,
    };
    match aggregate_section_totals(&[section_point]) {
        Ok(totals) => match totals[section_index(gain.tax_class.section_kind)] {
            Some(section_totals) => {
                assert!(section_totals.total_gain == input.expected_section_total_gain);
                assert!(section_totals.total_tax == input.expected_section_total_tax);
            }
            None => assert!(false),
        },
        Err(_) => assert!(false),
    }
}

/// Checks one ITR invariant or report-totals scenario.
pub fn check_itr_case(case: ItrFormalCase) {
    match case {
        ItrFormalCase::Invariant {
            input,
            expected_error,
            expected_value,
            expected_related,
        } => match check_itr_invariants(&input) {
            Ok(()) => {
                assert!(expected_error.is_none());
                assert!(expected_value == 0);
                assert!(expected_related == 0);
            }
            Err(violation) => match expected_error {
                Some(kind) => {
                    assert!(violation.kind == kind);
                    assert!(violation.value == expected_value);
                    assert!(violation.related == expected_related);
                }
                None => assert!(false),
            },
        },
        ItrFormalCase::ReportTotals(input) => check_report_totals(&input),
    }
}

/// Fixture input for one single-lot sell simulation projection.
pub struct SellSimulationCase {
    /// Whether the lot is equity.
    pub is_equity: bool,
    /// Purchase date.
    pub buy_date: CivilDate,
    /// Redemption date.
    pub sell_date: CivilDate,
    /// Units redeemed scaled by `10^4`.
    pub units: Units4,
    /// Purchase NAV scaled by `10^4`.
    pub buy_nav: Nav4,
    /// Redemption NAV scaled by `10^4`.
    pub sell_nav: Nav4,
    /// Investor marginal slab rate.
    pub tax_slab: Rate,
    /// Optional grandfathering FMV NAV scaled by `10^4`.
    pub grandfather_nav: Option<Nav4>,
    /// Resolved exit-load rate.
    pub exit_load_rate: Rate,
    /// Expected gross value in paise.
    pub expected_value: Paise,
    /// Expected exit load in paise.
    pub expected_exit_load: Paise,
    /// Expected deemed cost in paise.
    pub expected_deemed_cost: Paise,
    /// Expected net gain in paise.
    pub expected_gain: Paise,
    /// Expected tax before cess in paise.
    pub expected_tax_before_cess: Paise,
    /// Expected 4% cess in paise.
    pub expected_cess: Paise,
    /// Expected estimated tax in paise.
    pub expected_estimated_tax: Paise,
    /// Expected tax kind.
    pub expected_tax_kind: TaxKind,
    /// Expected statutory section.
    pub expected_section: TaxSectionKind,
    /// Expected nominal rate.
    pub expected_rate: Rate,
}

/// Fixture input for one exit-load check.
pub struct ExitLoadCheck {
    /// Resolved category.
    pub category: ExitLoadCategory,
    /// Purchase date.
    pub buy_date: CivilDate,
    /// Redemption date.
    pub sell_date: CivilDate,
    /// Redemption value in paise.
    pub value: Paise,
    /// Optional metadata rate override.
    pub override_rate: Option<Rate>,
    /// Expected exit load in paise.
    pub expected_load: Paise,
}

/// Fixture input for a Section 112A harvesting projection.
pub struct HarvestCase {
    /// Statutory exemption limit in paise.
    pub exemption_limit: Paise,
    /// Realized LTCG in the FY in paise.
    pub realized_ltcg_fy: Paise,
    /// Eligible lot gain in paise.
    pub lot_gain: Paise,
    /// Expected remaining exemption in paise.
    pub expected_remaining_exemption: Paise,
    /// Expected harvestable gain in paise.
    pub expected_harvestable_gain: Paise,
    /// ELSS lot purchase date.
    pub elss_buy_date: CivilDate,
    /// ELSS evaluation date.
    pub elss_as_of: CivilDate,
    /// Expected ELSS lock-in expiry.
    pub expected_elss_expiry: CivilDate,
    /// Expected ELSS locked flag.
    pub expected_elss_locked: bool,
    /// Parag Parikh Flexi lot purchase date.
    pub pp_buy_date: CivilDate,
    /// Parag Parikh Flexi evaluation date.
    pub pp_as_of: CivilDate,
    /// Expected Parag Parikh exit-load rate.
    pub expected_pp_exit_load_rate: Rate,
    /// LTCG tax rate for savings.
    pub tax_rate: Rate,
    /// Expected tax savings in paise.
    pub expected_tax_savings: Paise,
}

/// Fixture input for cost-inflation-index table coverage.
pub struct CiiTableCase {
    /// First FY start year in range.
    pub range_start: i32,
    /// Number of years in range.
    pub range_count: i32,
    /// Out-of-range year.
    pub out_of_range_year: i32,
    /// Expected all-present flag.
    pub expected_all_present: bool,
    /// Expected out-of-range none flag.
    pub expected_out_none: bool,
}

/// Tax-rules scenario case variants used by generated harnesses.
pub enum RulesFormalCase {
    /// Single-lot sell simulation.
    SellSimulation(SellSimulationCase),
    /// One exit-load check.
    ExitLoad(ExitLoadCheck),
    /// Harvesting projection.
    Harvest(HarvestCase),
    /// Cost inflation index coverage.
    CiiTable(CiiTableCase),
}

fn check_sell_simulation(case: &SellSimulationCase) {
    let result = match simulate_sell_numeric(SellSimulationInput {
        is_equity: case.is_equity,
        buy_date: case.buy_date,
        sell_date: case.sell_date,
        units: case.units,
        buy_nav: case.buy_nav,
        sell_nav: case.sell_nav,
        tax_slab: case.tax_slab,
        grandfather_nav: case.grandfather_nav,
        exit_load_rate: case.exit_load_rate,
    }) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(result.estimated_value == case.expected_value);
    assert!(result.exit_load == case.expected_exit_load);
    assert!(result.gross_consideration == case.expected_value);
    assert!(result.deemed_cost_of_acquisition == case.expected_deemed_cost);
    assert!(result.gain == case.expected_gain);
    assert!(result.tax_before_cess == case.expected_tax_before_cess);
    assert!(result.cess == case.expected_cess);
    assert!(result.estimated_tax == case.expected_estimated_tax);
    assert!(result.tax_class.tax_kind == case.expected_tax_kind);
    assert!(result.tax_class.section_kind == case.expected_section);
    assert!(result.tax_rate == case.expected_rate);
}

fn check_exit_load(check: &ExitLoadCheck) {
    match exit_load_amount(
        check.value,
        check.category,
        check.buy_date,
        check.sell_date,
        check.override_rate,
    ) {
        Ok(load) => assert!(load == check.expected_load),
        Err(_) => assert!(false),
    }
}

fn check_harvest(case: &HarvestCase) {
    let remaining = match harvest_cap(case.exemption_limit, case.realized_ltcg_fy) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let harvestable = match harvestable_gain(case.lot_gain, remaining) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let expiry = match elss_lock_in_expiry(case.elss_buy_date) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let locked = match is_lot_locked(case.elss_buy_date, case.elss_as_of) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let days = match days_between(case.pp_buy_date, case.pp_as_of) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let pp_rate = exit_load_rate(ExitLoadCategory::ParagParikhFlexi, days);
    let savings = match apply_rate(harvestable, case.tax_rate) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(remaining == case.expected_remaining_exemption);
    assert!(harvestable == case.expected_harvestable_gain);
    assert!(expiry == case.expected_elss_expiry);
    assert!(locked == case.expected_elss_locked);
    assert!(pp_rate == case.expected_pp_exit_load_rate);
    assert!(savings == case.expected_tax_savings);
}

fn check_cii_table(case: &CiiTableCase) {
    let mut all_present = true;
    let mut offset = 0;
    while offset < case.range_count {
        if cost_inflation_index(case.range_start + offset).is_none() {
            all_present = false;
        }
        offset += 1;
    }
    assert!(all_present == case.expected_all_present);
    assert!(cost_inflation_index(case.out_of_range_year).is_none() == case.expected_out_none);
}

/// Checks one tax-rules scenario against the exact kernels.
pub fn check_rules_case(case: RulesFormalCase) {
    match case {
        RulesFormalCase::SellSimulation(sim) => check_sell_simulation(&sim),
        RulesFormalCase::ExitLoad(check) => check_exit_load(&check),
        RulesFormalCase::Harvest(harvest) => check_harvest(&harvest),
        RulesFormalCase::CiiTable(cii) => check_cii_table(&cii),
    }
}

// Bounded symbolic properties mirroring Lean universal theorems.
#[kani::proof]
fn property_loss_set_off_bounds() {
    let stcg: i32 = kani::any();
    let ltcg: i32 = kani::any();
    let slab: i32 = kani::any();
    let other_ltcl: i32 = kani::any();
    kani::assume(stcg >= -1_000_000 && stcg <= 1_000_000);
    kani::assume(ltcg >= -1_000_000 && ltcg <= 1_000_000);
    kani::assume(slab >= -1_000_000 && slab <= 1_000_000);
    kani::assume(other_ltcl >= -1_000_000 && other_ltcl <= 1_000_000);
    match apply_capital_loss_set_off_with_slab(i128::from(stcg), i128::from(ltcg), i128::from(slab))
    {
        Ok((out_stcg, out_ltcg, out_slab)) => {
            assert!(out_stcg >= 0 && out_ltcg >= 0 && out_slab >= 0);
            let pos_stcg = if stcg > 0 { i128::from(stcg) } else { 0 };
            let pos_ltcg = if ltcg > 0 { i128::from(ltcg) } else { 0 };
            let pos_slab = if slab > 0 { i128::from(slab) } else { 0 };
            assert!(out_stcg <= pos_stcg);
            assert!(out_ltcg <= pos_ltcg);
            assert!(out_slab <= pos_slab);
            // LTCL can only touch LTCG: changing it never moves STCG or slab.
            let (other_stcg, _, other_slab) = match apply_capital_loss_set_off_with_slab(
                i128::from(stcg),
                i128::from(other_ltcl),
                i128::from(slab),
            ) {
                Ok(value) => value,
                Err(_) => {
                    assert!(false);
                    return;
                }
            };
            assert!(other_stcg == out_stcg);
            assert!(other_slab == out_slab);
        }
        Err(_) => assert!(false),
    }
}

#[kani::proof]
fn property_harvest_cap_bounds() {
    let limit: i32 = kani::any();
    let realized: i32 = kani::any();
    kani::assume(limit >= 0 && limit <= 1_000_000_000);
    kani::assume(realized >= 0 && realized <= 1_000_000_000);
    let cap = match harvest_cap(i128::from(limit), i128::from(realized)) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(cap >= 0);
    assert!(cap <= i128::from(limit));
    let gain: i32 = kani::any();
    kani::assume(gain >= 0 && gain <= 1_000_000_000);
    let harvestable = match harvestable_gain(i128::from(gain), cap) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(harvestable >= 0);
    assert!(harvestable <= cap);
    assert!(harvestable <= i128::from(gain));
}

fn assert_exit_load_nonnegative(value: Paise, days: i64, category: ExitLoadCategory) {
    let rate = exit_load_rate(category, days);
    assert!(rate.denominator > 0);
    assert!(rate.numerator >= 0);
    // Later redemptions never cost more than earlier ones (tier ordering).
    let later = exit_load_rate(category, days + 365);
    assert!(later.denominator > 0);
    assert!(later.numerator * rate.denominator <= rate.numerator * later.denominator);
    match apply_rate(value, rate) {
        Ok(load) => assert!(load >= 0),
        Err(_) => assert!(false),
    }
}

#[kani::proof]
fn property_exit_load_nonnegative() {
    let value: i32 = kani::any();
    let days: i16 = kani::any();
    kani::assume(value >= 0 && value <= 1_000_000_000);
    kani::assume(days >= 0 && days <= 10_000);
    let value = i128::from(value);
    let days = i64::from(days);
    assert_exit_load_nonnegative(value, days, ExitLoadCategory::Exempt);
    assert_exit_load_nonnegative(value, days, ExitLoadCategory::Overnight);
    assert_exit_load_nonnegative(value, days, ExitLoadCategory::Liquid);
    assert_exit_load_nonnegative(value, days, ExitLoadCategory::Arbitrage);
    assert_exit_load_nonnegative(value, days, ExitLoadCategory::ParagParikhFlexi);
    assert_exit_load_nonnegative(value, days, ExitLoadCategory::Equity);
    assert_exit_load_nonnegative(value, days, ExitLoadCategory::Debt);
}

fn classify_checked(is_equity: bool, buy: CivilDate, sell: CivilDate) -> Option<TaxClass> {
    classify(
        is_equity,
        buy,
        sell,
        Rate {
            numerator: 3,
            denominator: 10,
        },
    )
    .ok()
}

/// Bounded property mirroring the Lean classification cutoffs: valid calendar
/// dates are never rejected, same-day sales are short-term, and the Budget
/// 2024, Section 50AA and 12-month anniversary boundaries flip as statute says.
#[kani::proof]
fn property_classification_cutoffs() {
    let year: i16 = kani::any();
    let month: u8 = kani::any();
    let day: u8 = kani::any();
    kani::assume(year >= 2015 && year <= 2030);
    kani::assume(month >= 1 && month <= 12);
    let dim = match days_in_month(i32::from(year), month) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    kani::assume(day >= 1 && day <= dim);
    let is_equity: bool = kani::any();
    let date = CivilDate::new(i32::from(year), month, day);
    let Some(same_day) = classify_checked(is_equity, date, date) else {
        assert!(false);
        return;
    };
    assert!(same_day.holding_days == 0);
    assert!(same_day.holding_kind == HoldingKind::ShortTerm);

    let Some(pre_budget) = classify_checked(
        true,
        CivilDate::new(2022, 7, 23),
        CivilDate::new(2024, 7, 22),
    ) else {
        assert!(false);
        return;
    };
    let Some(post_budget) = classify_checked(
        true,
        CivilDate::new(2022, 7, 23),
        CivilDate::new(2024, 7, 23),
    ) else {
        assert!(false);
        return;
    };
    assert!(pre_budget.section_kind == TaxSectionKind::Sec112A10);
    assert!(post_budget.section_kind == TaxSectionKind::Sec112A12_5);
    assert!(pre_budget.rate == RATE_EQUITY_LTCG_PRE_BUDGET);
    assert!(post_budget.rate == RATE_EQUITY_LTCG_POST_BUDGET);

    let Some(pre_50aa) = classify_checked(
        false,
        CivilDate::new(2020, 1, 1),
        CivilDate::new(2024, 6, 1),
    ) else {
        assert!(false);
        return;
    };
    let Some(post_50aa) = classify_checked(
        false,
        CivilDate::new(2023, 4, 1),
        CivilDate::new(2024, 6, 1),
    ) else {
        assert!(false);
        return;
    };
    assert!(pre_50aa.section_kind == TaxSectionKind::Sec112Debt20);
    assert!(post_50aa.section_kind == TaxSectionKind::Sec50AA);

    let Some(day_before) = classify_checked(
        true,
        CivilDate::new(2023, 3, 1),
        CivilDate::new(2024, 2, 29),
    ) else {
        assert!(false);
        return;
    };
    let Some(anniversary) =
        classify_checked(true, CivilDate::new(2023, 3, 1), CivilDate::new(2024, 3, 1))
    else {
        assert!(false);
        return;
    };
    assert!(day_before.holding_kind == HoldingKind::ShortTerm);
    assert!(anniversary.holding_kind == HoldingKind::LongTerm);
    assert!(
        anniversary.holding_days
            == days_between(CivilDate::new(2023, 3, 1), CivilDate::new(2024, 3, 1))
                .expect("valid holding period")
    );
}

fn quarter_rank(quarter: AdvanceTaxQuarter) -> u8 {
    match quarter {
        AdvanceTaxQuarter::Q1 => 0,
        AdvanceTaxQuarter::Q2A => 1,
        AdvanceTaxQuarter::Q2B => 2,
        AdvanceTaxQuarter::Q3 => 3,
        AdvanceTaxQuarter::Q4 => 4,
        AdvanceTaxQuarter::Q5 => 5,
    }
}

/// Bounded property mirroring Lean `advanceTaxQuarter_partition`: every valid
/// date maps to exactly one quarter, the documented boundary days flip, and the
/// quarter rank is monotone inside a financial year.
#[kani::proof]
fn property_advance_tax_quarter_partition() {
    let year: i16 = kani::any();
    let month: u8 = kani::any();
    let day: u8 = kani::any();
    kani::assume(year >= 2020 && year <= 2030);
    kani::assume(month >= 1 && month <= 12);
    let dim = match days_in_month(i32::from(year), month) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    kani::assume(day >= 1 && day <= dim);
    let date = CivilDate::new(i32::from(year), month, day);

    assert!(advance_tax_quarter(CivilDate::new(2024, 6, 15)) == AdvanceTaxQuarter::Q1);
    assert!(advance_tax_quarter(CivilDate::new(2024, 6, 16)) == AdvanceTaxQuarter::Q2A);
    assert!(advance_tax_quarter(CivilDate::new(2024, 7, 22)) == AdvanceTaxQuarter::Q2A);
    assert!(advance_tax_quarter(CivilDate::new(2024, 7, 23)) == AdvanceTaxQuarter::Q2B);
    assert!(advance_tax_quarter(CivilDate::new(2024, 9, 15)) == AdvanceTaxQuarter::Q2B);
    assert!(advance_tax_quarter(CivilDate::new(2024, 9, 16)) == AdvanceTaxQuarter::Q3);
    assert!(advance_tax_quarter(CivilDate::new(2024, 12, 15)) == AdvanceTaxQuarter::Q3);
    assert!(advance_tax_quarter(CivilDate::new(2024, 12, 16)) == AdvanceTaxQuarter::Q4);
    assert!(advance_tax_quarter(CivilDate::new(2024, 3, 15)) == AdvanceTaxQuarter::Q4);
    assert!(advance_tax_quarter(CivilDate::new(2024, 3, 16)) == AdvanceTaxQuarter::Q5);

    let later_year: i16 = kani::any();
    let later_month: u8 = kani::any();
    let later_day: u8 = kani::any();
    kani::assume(later_year == 2024 || later_year == 2025);
    kani::assume(later_month >= 1 && later_month <= 12);
    let later_dim = match days_in_month(i32::from(later_year), later_month) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    kani::assume(later_day >= 1 && later_day <= later_dim);
    let later = CivilDate::new(i32::from(later_year), later_month, later_day);
    // Rank is monotone only inside one financial year (Q5 is followed by Q1).
    kani::assume(CivilDate::new(2024, 4, 1) <= date && date <= CivilDate::new(2025, 3, 31));
    kani::assume(CivilDate::new(2024, 4, 1) <= later && later <= CivilDate::new(2025, 3, 31));
    kani::assume(date >= later);
    assert!(quarter_rank(advance_tax_quarter(date)) >= quarter_rank(advance_tax_quarter(later)));
}

fn gain_point(quarter: AdvanceTaxQuarter, section: TaxSectionKind, gain: i128) -> GainPoint {
    GainPoint {
        quarter,
        section,
        gain,
        tax_before_cess: 0,
        cess: 0,
        estimated_tax: 0,
    }
}

/// Bounded property mirroring Lean `tableF_sum_equals_annual_gain`: the Table F
/// quarters aggregate exactly the input gains.
#[kani::proof]
#[kani::unwind(12)]
fn property_itr_table_f_symmetry() {
    let gain0: i32 = kani::any();
    let gain1: i32 = kani::any();
    let gain2: i32 = kani::any();
    let points = [
        gain_point(
            AdvanceTaxQuarter::Q1,
            TaxSectionKind::Sec112A12_5,
            i128::from(gain0),
        ),
        gain_point(
            AdvanceTaxQuarter::Q2A,
            TaxSectionKind::Sec112Debt20,
            i128::from(gain1),
        ),
        gain_point(
            AdvanceTaxQuarter::Q2B,
            TaxSectionKind::Sec50AA,
            i128::from(gain2),
        ),
    ];
    let totals = match table_f_quarter_totals(&points) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    for point in &points {
        assert!(totals[quarter_index(point.quarter)].total_gain == point.gain);
    }
    let mut quarterly_gain = 0;
    for quarter in totals {
        quarterly_gain += quarter.total_gain;
    }
    assert!(quarterly_gain == i128::from(gain0) + i128::from(gain1) + i128::from(gain2));
}

/// Bounded symbolic property mirroring Lean slab-tax and Section 87A rebate
/// theorems across all six FY 2024-25 new-regime brackets.
///
/// Sweeps a symbolic window around zero and every statutory bracket boundary
/// (`0`, `3L`, `7L`, `10L`, `12L`, `15L`) checking non-negativity, zero tax at
/// or below `3L`, step monotonicity `tax(x) <= tax(x + 1)`, and Section 87A
/// rebate / marginal-relief bounds while keeping CBMC fast.
#[kani::proof]
fn property_slabs_monotone_and_nonneg() {
    let bracket_idx: u8 = kani::any();
    let offset: i16 = kani::any();
    kani::assume(bracket_idx < 6);
    kani::assume(offset >= -500 && offset <= 500);

    let base: i128 = match bracket_idx {
        0 => 0,
        1 => 30_000_000,
        2 => 70_000_000,
        3 => 100_000_000,
        4 => 120_000_000,
        _ => 150_000_000,
    };
    let low_i = base + i128::from(offset);
    let high_i = low_i + 1;
    let low_tax = match compute_new_regime_slab_tax_paise(low_i) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let high_tax = match compute_new_regime_slab_tax_paise(high_i) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };

    assert!(low_tax >= 0);
    assert!(high_tax >= low_tax);
    if low_i <= 30_000_000 {
        assert!(low_tax == 0);
    }

    let after_rebate = apply_section_87a_rebate_paise(high_i, high_tax);
    assert!(after_rebate >= 0);
    if high_i <= 70_000_000 {
        assert!(after_rebate == 0);
    } else {
        assert!(after_rebate <= high_i - 70_000_000);
    }
}

/// Bounded symbolic property mirroring Lean surcharge equity-CG cap and
/// non-negative surcharge/cess theorems across all five tiers (up to ₹10Cr).
#[kani::proof]
fn property_surcharge_equity_cap() {
    let income: i64 = kani::any();
    let base_tax: i32 = kani::any();
    let is_equity_cg: bool = kani::any();
    kani::assume(income >= -100_000 && income <= 10_000_000_000);
    kani::assume(base_tax >= -100_000 && base_tax <= 100_000_000);

    let income_i = i128::from(income);
    let base_i = i128::from(base_tax);
    let eq_rate = compute_surcharge_rate_bps(income_i, true);
    let std_rate = compute_surcharge_rate_bps(income_i, false);
    assert!(eq_rate >= 0 && eq_rate <= 1_500);
    assert!(std_rate >= eq_rate);

    let total = match apply_surcharge_and_cess_paise(base_i, income_i, is_equity_cg) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(total >= 0);
    if base_i <= 0 {
        assert!(total == 0);
    } else {
        assert!(total >= base_i);
    }
}

/// Bounded symbolic property mirroring Lean SGB maturity exemption and LRS TCS
/// threshold/non-negativity theorems.
#[kani::proof]
fn property_sgb_and_lrs_bounds() {
    let gain: i32 = kani::any();
    let is_maturity: bool = kani::any();
    let gain_i = i128::from(gain);
    let taxable = sgb_redemption_taxable_gain_paise(gain_i, is_maturity);
    assert!(taxable >= 0);
    if is_maturity || gain_i <= 0 {
        assert!(taxable == 0);
    } else {
        assert!(taxable == gain_i);
    }

    let remittance: i32 = kani::any();
    let threshold: i32 = kani::any();
    let rate_bps: i16 = kani::any();
    kani::assume(remittance >= -100_000 && remittance <= 1_000_000_000);
    kani::assume(threshold >= 0 && threshold <= 1_000_000_000);
    kani::assume(rate_bps >= 0 && rate_bps <= 10_000);

    let tcs = match lrs_tcs_paise(
        i128::from(remittance),
        i128::from(threshold),
        i128::from(rate_bps),
    ) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(tcs >= 0);
    if remittance <= threshold {
        assert!(tcs == 0);
    }
}

/// Bounded symbolic property mirroring Lean DTAA foreign tax credit cap bounds.
#[kani::proof]
fn property_dtaa_credit_cap_bounds() {
    let foreign_tax: i32 = kani::any();
    let indian_tax: i32 = kani::any();
    let f = i128::from(foreign_tax);
    let ind = i128::from(indian_tax);
    let credit = dtaa_credit_cap_paise(f, ind);
    assert!(credit >= 0);
    if f > 0 && ind > 0 {
        assert!(credit <= f);
        assert!(credit <= ind);
    } else {
        assert!(credit == 0);
    }
}

/// Bounded symbolic property mirroring Lean `equityCategory_monotone`.
#[kani::proof]
fn property_equity_category_monotone() {
    let share_low: i16 = kani::any();
    let share_high: i16 = kani::any();
    let threshold: i16 = kani::any();
    kani::assume(share_low >= -100 && share_low <= share_high && share_high <= 10_000);
    kani::assume(threshold >= -100 && threshold <= 10_100);
    if equity_category_eligible(i128::from(share_low), i128::from(threshold)) {
        assert_eq!(
            equity_category_eligible(i128::from(share_high), i128::from(threshold)),
            true
        );
    }
}

/// Day before a valid civil date.
fn previous_day(date: CivilDate) -> Option<CivilDate> {
    if date.day > 1 {
        return Some(CivilDate::new(date.year, date.month, date.day - 1));
    }
    if date.month > 1 {
        let month = date.month - 1;
        return days_in_month(date.year, month).map(|day| CivilDate::new(date.year, month, day));
    }
    Some(CivilDate::new(date.year.checked_sub(1)?, 12, 31))
}

/// Bounded property mirroring the Lean `addMonths` theorems: adding months to a
/// valid date always yields a valid date, and leap-day anniversaries clamp.
#[kani::proof]
fn property_dates_add_months_clamp() {
    let year: i16 = kani::any();
    let month: u8 = kani::any();
    let day: u8 = kani::any();
    let offset: i8 = kani::any();
    kani::assume(year >= 2000 && year <= 2030);
    kani::assume(month >= 1 && month <= 12);
    let dim = match days_in_month(i32::from(year), month) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    kani::assume(day >= 1 && day <= dim);
    kani::assume(offset >= -24 && offset <= 24);
    let shifted = match add_months(
        CivilDate::new(i32::from(year), month, day),
        i32::from(offset),
    ) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(shifted.month >= 1 && shifted.month <= 12);
    let shifted_dim = match days_in_month(shifted.year, shifted.month) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    assert!(shifted.day >= 1 && shifted.day <= shifted_dim);

    assert!(add_months(CivilDate::new(2020, 2, 29), 12) == Ok(CivilDate::new(2021, 2, 28)));
    assert!(add_months(CivilDate::new(2020, 2, 29), 48) == Ok(CivilDate::new(2024, 2, 29)));
    assert!(add_months(CivilDate::new(2024, 1, 31), 1) == Ok(CivilDate::new(2024, 2, 29)));
}

/// Bounded property mirroring the Lean ELSS theorems: the lot is locked strictly
/// before the 3-year expiry and unlocked on it, for every valid purchase date.
#[kani::proof]
fn property_elss_lock_in_boundary() {
    let year: i16 = kani::any();
    let month: u8 = kani::any();
    let day: u8 = kani::any();
    kani::assume(year >= 2015 && year <= 2030);
    kani::assume(month >= 1 && month <= 12);
    let dim = match days_in_month(i32::from(year), month) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    kani::assume(day >= 1 && day <= dim);
    let purchase = CivilDate::new(i32::from(year), month, day);
    let expiry = match elss_lock_in_expiry(purchase) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let before = match previous_day(expiry) {
        Some(value) => value,
        None => {
            assert!(false);
            return;
        }
    };
    let locked_before = match is_lot_locked(purchase, before) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    let locked_on_expiry = match is_lot_locked(purchase, expiry) {
        Ok(value) => value,
        Err(_) => {
            assert!(false);
            return;
        }
    };
    assert!(locked_before);
    assert!(!locked_on_expiry);
    assert!(days_between(purchase, expiry).unwrap_or(0) >= 1095);
}
