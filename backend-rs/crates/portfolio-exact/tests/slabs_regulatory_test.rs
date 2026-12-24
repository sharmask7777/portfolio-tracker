//! Unit tests for FY 2024-25 progressive income-tax slabs, Section 87A rebate
//! & marginal relief, surcharge caps, cess, SGB maturity exemption, LRS TCS,
//! DTAA credit caps, and equity-category eligibility thresholds.
#![allow(clippy::unwrap_used)]

use portfolio_exact::arithmetic::{KernelError, Paise};
use portfolio_exact::tax::regulatory::{
    dtaa_credit_cap_paise, equity_category_eligible, lrs_tcs_paise,
    sgb_redemption_taxable_gain_paise,
};
use portfolio_exact::tax::slabs::{
    apply_section_87a_rebate_paise, apply_surcharge_and_cess_paise,
    compute_new_regime_slab_tax_paise, compute_surcharge_rate_bps,
};

fn rupees(amount: i128) -> Paise {
    amount * 100
}

#[test]
fn new_regime_slab_boundaries_and_nonpositive() {
    assert_eq!(
        compute_new_regime_slab_tax_paise(rupees(-50_000)).unwrap(),
        0
    );
    assert_eq!(compute_new_regime_slab_tax_paise(0).unwrap(), 0);
    assert_eq!(
        compute_new_regime_slab_tax_paise(rupees(300_000)).unwrap(),
        0
    );
    assert_eq!(
        compute_new_regime_slab_tax_paise(rupees(700_000)).unwrap(),
        rupees(20_000)
    );
    assert_eq!(
        compute_new_regime_slab_tax_paise(rupees(1_000_000)).unwrap(),
        rupees(50_000)
    );
    assert_eq!(
        compute_new_regime_slab_tax_paise(rupees(1_200_000)).unwrap(),
        rupees(80_000)
    );
    assert_eq!(
        compute_new_regime_slab_tax_paise(rupees(1_500_000)).unwrap(),
        rupees(140_000)
    );
    assert_eq!(
        compute_new_regime_slab_tax_paise(rupees(2_000_000)).unwrap(),
        rupees(290_000)
    );
}

#[test]
fn new_regime_slab_rounding_and_overflow() {
    // 10 paise above ₹3L at 5% = 0.5 paise -> banker's round to even (0).
    assert_eq!(
        compute_new_regime_slab_tax_paise(rupees(300_000) + 10).unwrap(),
        0
    );
    // 30 paise above ₹3L at 5% = 1.5 paise -> banker's round to even (2).
    assert_eq!(
        compute_new_regime_slab_tax_paise(rupees(300_000) + 30).unwrap(),
        2
    );
    assert_eq!(
        compute_new_regime_slab_tax_paise(i128::MAX),
        Err(KernelError::Overflow)
    );
}

#[test]
fn section_87a_rebate_and_marginal_relief() {
    // Zero or negative tax stays zero.
    assert_eq!(apply_section_87a_rebate_paise(rupees(800_000), 0), 0);
    assert_eq!(apply_section_87a_rebate_paise(rupees(800_000), -500), 0);
    // Up to ₹7,00,000 gets full rebate.
    assert_eq!(
        apply_section_87a_rebate_paise(rupees(700_000), rupees(20_000)),
        0
    );
    assert_eq!(
        apply_section_87a_rebate_paise(rupees(500_000), rupees(10_000)),
        0
    );
    // Marginal relief at ₹7,10,000: slab tax ₹21,000 capped at ₹10,000 excess.
    let tax_710 = compute_new_regime_slab_tax_paise(rupees(710_000)).unwrap();
    assert_eq!(tax_710, rupees(21_000));
    assert_eq!(
        apply_section_87a_rebate_paise(rupees(710_000), tax_710),
        rupees(10_000)
    );
    // Above break-even (₹7,50,000): slab tax ₹25,000 < ₹50,000 excess -> full tax.
    let tax_750 = compute_new_regime_slab_tax_paise(rupees(750_000)).unwrap();
    assert_eq!(tax_750, rupees(25_000));
    assert_eq!(
        apply_section_87a_rebate_paise(rupees(750_000), tax_750),
        rupees(25_000)
    );
}

#[test]
fn surcharge_tiers_equity_cg_cap_and_cess() {
    assert_eq!(compute_surcharge_rate_bps(rupees(-1_000), false), 0);
    assert_eq!(compute_surcharge_rate_bps(rupees(5_000_000), false), 0);
    assert_eq!(compute_surcharge_rate_bps(rupees(5_000_001), false), 1_000);
    assert_eq!(compute_surcharge_rate_bps(rupees(10_000_000), false), 1_000);
    assert_eq!(compute_surcharge_rate_bps(rupees(10_000_001), false), 1_500);
    assert_eq!(compute_surcharge_rate_bps(rupees(20_000_000), false), 1_500);
    assert_eq!(compute_surcharge_rate_bps(rupees(20_000_001), false), 2_500);
    assert_eq!(compute_surcharge_rate_bps(rupees(50_000_000), false), 2_500);
    assert_eq!(compute_surcharge_rate_bps(rupees(50_000_001), false), 3_700);

    // Equity capital gains surcharge is capped at 15% (1500 bps).
    assert_eq!(compute_surcharge_rate_bps(rupees(30_000_000), true), 1_500);
    assert_eq!(compute_surcharge_rate_bps(rupees(100_000_000), true), 1_500);

    // Non-positive base tax returns 0.
    assert_eq!(
        apply_surcharge_and_cess_paise(0, rupees(100_000_000), false).unwrap(),
        0
    );
    assert_eq!(
        apply_surcharge_and_cess_paise(-100, rupees(100_000_000), false).unwrap(),
        0
    );

    // Base tax ₹1,00,000 at ₹6Cr:
    // Non-equity: 37% surcharge -> ₹1,37,000; +4% cess -> ₹1,42,480.
    assert_eq!(
        apply_surcharge_and_cess_paise(rupees(100_000), rupees(60_000_000), false).unwrap(),
        rupees(142_480)
    );
    // Equity CG: capped 15% surcharge -> ₹1,15,000; +4% cess -> ₹1,19,600.
    assert_eq!(
        apply_surcharge_and_cess_paise(rupees(100_000), rupees(60_000_000), true).unwrap(),
        rupees(119_600)
    );
    assert_eq!(
        apply_surcharge_and_cess_paise(i128::MAX, rupees(60_000_000), false),
        Err(KernelError::Overflow)
    );
}

#[test]
fn sgb_maturity_exemption() {
    assert_eq!(sgb_redemption_taxable_gain_paise(rupees(250_000), true), 0);
    assert_eq!(
        sgb_redemption_taxable_gain_paise(rupees(250_000), false),
        rupees(250_000)
    );
    assert_eq!(sgb_redemption_taxable_gain_paise(0, false), 0);
    assert_eq!(sgb_redemption_taxable_gain_paise(rupees(-10_000), false), 0);
    assert_eq!(sgb_redemption_taxable_gain_paise(rupees(-10_000), true), 0);
}

#[test]
fn lrs_tcs_thresholds_rates_and_errors() {
    // ₹7,00,000 threshold, 20% TCS (2000 bps).
    assert_eq!(
        lrs_tcs_paise(rupees(500_000), rupees(700_000), 2_000).unwrap(),
        0
    );
    assert_eq!(
        lrs_tcs_paise(rupees(700_000), rupees(700_000), 2_000).unwrap(),
        0
    );
    assert_eq!(
        lrs_tcs_paise(rupees(1_000_000), rupees(700_000), 2_000).unwrap(),
        rupees(60_000)
    );
    // 5% education/medical TCS (500 bps) on ₹2L excess = ₹10,000.
    assert_eq!(
        lrs_tcs_paise(rupees(900_000), rupees(700_000), 500).unwrap(),
        rupees(10_000)
    );
    // Banker's rounding at half-paisa tie: excess=10 paise, rate=500 bps -> 0.5 paise -> 0.
    assert_eq!(
        lrs_tcs_paise(rupees(700_000) + 10, rupees(700_000), 500).unwrap(),
        0
    );
    // Negative threshold or rate rejected.
    assert_eq!(
        lrs_tcs_paise(rupees(1_000_000), -1, 2_000),
        Err(KernelError::OutOfDomain)
    );
    assert_eq!(
        lrs_tcs_paise(rupees(1_000_000), rupees(700_000), -1),
        Err(KernelError::OutOfDomain)
    );
    // Overflow check.
    assert_eq!(
        lrs_tcs_paise(i128::MAX, 0, 2_000),
        Err(KernelError::Overflow)
    );
}

#[test]
fn dtaa_credit_cap_and_equity_category_eligibility() {
    assert_eq!(
        dtaa_credit_cap_paise(rupees(50_000), rupees(80_000)),
        rupees(50_000)
    );
    assert_eq!(
        dtaa_credit_cap_paise(rupees(100_000), rupees(60_000)),
        rupees(60_000)
    );
    assert_eq!(dtaa_credit_cap_paise(0, rupees(60_000)), 0);
    assert_eq!(dtaa_credit_cap_paise(rupees(-10_000), rupees(60_000)), 0);
    assert_eq!(dtaa_credit_cap_paise(rupees(50_000), rupees(-1)), 0);

    // 65% domestic equity threshold (6500 bps).
    assert!(equity_category_eligible(6_500, 6_500));
    assert!(equity_category_eligible(10_000, 6_500));
    assert!(!equity_category_eligible(6_499, 6_500));
    assert!(!equity_category_eligible(10_001, 6_500));
    assert!(!equity_category_eligible(7_000, -1));
}
