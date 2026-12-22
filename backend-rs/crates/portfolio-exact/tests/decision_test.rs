//! Direct tests for allocation-free pure decision kernels.

use portfolio_exact::decision::{
    AssetKind, CasTxType, find_owned_profile_index, has_regular_plan_drag,
    has_scheme_proliferation, has_single_stock_concentration, is_domestic_equity_name,
    is_elss_name, is_equity_for_asset, normalize_cas_tx_type, profile_owned_by,
};

#[test]
fn domestic_equity_and_elss_name_decisions() {
    for name in [
        "Nippon India ETF Gold BeES",
        "HDFC Gold Fund",
        "ICICI Prudential Silver ETF",
        "Motilal Oswal Nasdaq 100 FoF",
        "Franklin Asian Equity Fund of Fund",
        "DSP World Gold Fund",
        "Aditya Birla Sun Life Liquid Fund",
        "HDFC Short Term Debt Fund",
        "ICICI Prudential Multi Asset Fund",
        "Nippon India Gold ETF",
        "SBI International Global Opportunities Fund",
        "Franklin Templeton Treasury Bill Fund",
    ] {
        assert!(!is_domestic_equity_name(name.as_bytes()), "{name}");
    }
    for name in [
        "Parag Parikh Flexi Cap Fund",
        "SBI Small Cap Fund",
        "UTI Nifty 50 Index Fund",
    ] {
        assert!(is_domestic_equity_name(name.as_bytes()), "{name}");
    }
    assert!(!is_equity_for_asset(
        AssetKind::MutualFund,
        b"Alpha Liquid Cash Fund"
    ));
    assert!(is_equity_for_asset(AssetKind::Stock, b"Anything"));
    assert!(!is_equity_for_asset(AssetKind::Sgb, b"Anything"));

    assert!(is_elss_name(b"Mirae Asset ELSS Tax Saver Fund"));
    assert!(is_elss_name(b"some tax plan"));
    assert!(!is_elss_name(b"HDFC Top 100 Fund"));

    assert!(AssetKind::Sgb.is_alternative() && AssetKind::Sgb.is_gold());
    assert!(AssetKind::Stock.is_equity());
    assert!(!AssetKind::MutualFund.is_alternative());
}

#[test]
fn cas_transaction_type_ordering() {
    let cases = [
        ("SIP Reversal", CasTxType::Reversal),
        ("REVERSAL OF PURCHASE", CasTxType::Reversal),
        ("STAMP DUTY CHARGED", CasTxType::StampDuty),
        ("Dividend Reinvestment", CasTxType::DividendReinvest),
        ("Purchase Reinvest", CasTxType::DividendReinvest),
        ("DIVIDEND REINVESTMENT", CasTxType::DividendReinvest),
        ("SWP", CasTxType::Swp),
        ("SYSTEMATIC WITHDRAWAL PLAN", CasTxType::Swp),
        ("STP In", CasTxType::StpIn),
        ("STP IN FROM SCHEME", CasTxType::StpIn),
        ("STP Out", CasTxType::StpOut),
        ("STP OUT TO SCHEME", CasTxType::StpOut),
        ("SWITCH IN FROM OTHER", CasTxType::SwitchIn),
        ("SWITCH OUT TO OTHER", CasTxType::SwitchOut),
        ("IDCW PAYOUT", CasTxType::DividendPayout),
        ("Bonus Allotment", CasTxType::Bonus),
        ("BONUS ISSUE ALLOTMENT", CasTxType::Bonus),
        ("SIP REGISTRATION INSTALLMENT", CasTxType::Sip),
        ("REDEMPTION PROCEEDS", CasTxType::Redemption),
        ("PURCHASE OF UNITS", CasTxType::Purchase),
        ("BUY TRANSACTION", CasTxType::Purchase),
        ("NFO ALLOTMENT", CasTxType::Purchase),
        ("ALLOTMENT UNITS", CasTxType::Purchase),
        ("UNRECOGNIZED TRANSACTION", CasTxType::Other),
    ];
    for (raw, expected) in cases {
        assert_eq!(normalize_cas_tx_type(raw.as_bytes()), expected, "{raw}");
    }
    assert_eq!(CasTxType::Reversal.as_str(), "REVERSAL");
    assert_eq!(CasTxType::Purchase.as_str(), "PURCHASE");
    assert_eq!(CasTxType::Other.as_str(), "OTHER");
}

#[test]
fn insight_and_profile_decision_predicates() {
    assert!(has_single_stock_concentration(15.0));
    assert!(!has_single_stock_concentration(9.999));
    assert!(has_scheme_proliferation(18));
    assert!(!has_scheme_proliferation(15));
    assert!(has_regular_plan_drag(true, true));
    assert!(!has_regular_plan_drag(true, false));

    let ids = ["profile-primary", "profile-child", "profile-other"];
    let owners = ["user-main", "user-main", "user-other"];
    assert_eq!(
        find_owned_profile_index(&ids, &owners, "profile-child", "user-main"),
        Some(1)
    );
    assert_eq!(
        find_owned_profile_index(&ids, &owners, "profile-other", "user-main"),
        None
    );
    assert!(profile_owned_by(
        "profile-child",
        "user-main",
        "profile-child",
        "user-main"
    ));
    assert!(!profile_owned_by(
        "profile-child",
        "user-main",
        "profile-child",
        "user-other"
    ));
}
