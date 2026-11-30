#![allow(missing_docs, clippy::unwrap_used, clippy::pedantic)]

use std::fs;
use std::path::PathBuf;

use portfolio_cli::{calc, cas, gate, mock, security, session, tax, xray};

fn temp_test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "portfolio_cli_test_{}_{}",
        name,
        std::process::id()
    ));
    if !dir.exists() {
        fs::create_dir_all(&dir).unwrap();
    }
    dir
}

#[test]
fn test_calc_xirr_and_metrics() {
    let flows =
        r#"[{"date":"2023-01-01","amount":"-10000"},{"date":"2024-01-01","amount":"11200"}]"#;
    let res = calc::handle_calc_xirr(flows, None, true).unwrap();
    assert_eq!(res, 0);

    let res_text = calc::handle_calc_xirr(flows, Some("2024-01-01"), false).unwrap();
    assert_eq!(res_text, 0);

    let res_metrics = calc::handle_calc_metrics("10000", "12500", Some(365), true).unwrap();
    assert_eq!(res_metrics, 0);

    let res_metrics_no_days = calc::handle_calc_metrics("10000", "12500", None, false).unwrap();
    assert_eq!(res_metrics_no_days, 0);
}

#[test]
fn test_tax_compute_harvest_and_audit_vectors() {
    let res =
        tax::handle_tax_compute(None, Some("gf_01_sale_gt_fmv_gt_cost"), "2024-25", true).unwrap();
    assert_eq!(res, 0);

    let res_text =
        tax::handle_tax_compute(None, Some("gf_02_fmv_gt_sale_gt_cost"), "2024-25", false).unwrap();
    assert_eq!(res_text, 0);

    let res_harvest = tax::handle_tax_harvest("125000", None, true).unwrap();
    assert_eq!(res_harvest, 0);

    let res_harvest_text = tax::handle_tax_harvest("125000", None, false).unwrap();
    assert_eq!(res_harvest_text, 0);

    let res_vectors = tax::handle_audit_vectors(None, true).unwrap();
    assert_eq!(res_vectors, 0);

    let res_vectors_text = tax::handle_audit_vectors(None, false).unwrap();
    assert_eq!(res_vectors_text, 0);

    let dir = temp_test_dir("tax_lots");
    let lots_file = dir.join("lots.json");
    fs::write(
        &lots_file,
        r#"[{"id":"t1","date":"2023-01-01","scheme_name":"Test Fund","folio_number":"123","isin":"INF123456789","tx_type":"PURCHASE","units":"100","nav":"10","amount":"1000","balance":"100","stamp_duty":"0","asset_type":"MutualFund"}]"#,
    )
    .unwrap();
    let res_lots = tax::handle_tax_compute(Some(&lots_file), None, "2024-25", true).unwrap();
    assert_eq!(res_lots, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_xray_overlap_and_allocation() {
    let dir = temp_test_dir("xray");
    let fund_a = dir.join("fund_a.json");
    let fund_b = dir.join("fund_b.json");
    let portfolio = dir.join("portfolio.json");

    fs::write(
        &fund_a,
        r#"[{"name":"HDFC Bank","weight":"10.5"},{"name":"TCS","weight":"8.0"}]"#,
    )
    .unwrap();
    fs::write(
        &fund_b,
        r#"[{"name":"HDFC Bank","weight":"6.5"},{"name":"Infosys","weight":"9.0"}]"#,
    )
    .unwrap();
    fs::write(
        &portfolio,
        r#"{"equity":"60000","debt":"30000","cash":"10000","alternatives":"0"}"#,
    )
    .unwrap();

    assert_eq!(
        xray::handle_xray_overlap(&fund_a, &fund_b, true).unwrap(),
        0
    );
    assert_eq!(
        xray::handle_xray_overlap(&fund_a, &fund_b, false).unwrap(),
        0
    );

    assert_eq!(xray::handle_xray_allocation(&portfolio, true).unwrap(), 0);
    assert_eq!(xray::handle_xray_allocation(&portfolio, false).unwrap(), 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cas_normalize_anonymize_validate() {
    assert_eq!(
        cas::handle_cas_normalize("Purchase - SIP", true).unwrap(),
        0
    );
    assert_eq!(cas::handle_cas_normalize("Redemption", false).unwrap(), 0);

    let dir = temp_test_dir("cas");
    let input = dir.join("raw_cas.json");
    let output = dir.join("anon_cas.json");

    fs::write(
        &input,
        r#"[{"pan":"ABCDE1234F","investor_name":"Aarav Sharma","folio":"123456/78","units":"10.5"}]"#,
    )
    .unwrap();

    assert_eq!(cas::handle_cas_anonymize(&input, &output, true).unwrap(), 0);
    assert_eq!(
        cas::handle_cas_anonymize(&input, &output, false).unwrap(),
        0
    );
    assert!(output.exists());

    assert_eq!(cas::handle_cas_validate(&input, true).unwrap(), 0);
    assert_eq!(cas::handle_cas_validate(&input, false).unwrap(), 0);

    let invalid = dir.join("invalid_cas.json");
    fs::write(&invalid, r#"[{"units":"-5.0"}]"#).unwrap();
    assert_eq!(cas::handle_cas_validate(&invalid, true).unwrap(), 1);

    // Test full CAS statement validation with PAN resolution
    let full_statement = dir.join("full_statement.json");
    fs::write(
        &full_statement,
        r#"{
            "investor_info": { "name": "Aarav Sharma" },
            "folios": [{
                "folio": "12345",
                "PAN": "ABCDE1234F",
                "schemes": [{
                    "scheme": "Parag Parikh Flexi Cap",
                    "transactions": [{ "date": "2024-01-01", "type": "PURCHASE", "units": 10.0 }]
                }]
            }]
        }"#,
    )
    .unwrap();
    assert_eq!(cas::handle_cas_validate(&full_statement, true).unwrap(), 0);
    assert_eq!(cas::handle_cas_validate(&full_statement, false).unwrap(), 0);

    // Test handle_cas_parse on JSON
    assert_eq!(
        cas::handle_cas_parse(&full_statement, None, true).unwrap(),
        0
    );
    assert_eq!(
        cas::handle_cas_parse(&full_statement, None, false).unwrap(),
        0
    );

    // Test handle_cas_validate and parse with investor_info PAN and file_type
    let with_investor_pan = dir.join("investor_pan.json");
    fs::write(
        &with_investor_pan,
        r#"{
            "investor_info": { "name": "Aarav Sharma", "PAN": "ABCDE1234F" },
            "file_type": "CAMS",
            "folios": [{
                "folio": "12345",
                "schemes": [{
                    "scheme": "Parag Parikh Flexi Cap",
                    "transactions": [{ "date": "2024-01-01", "type": "PURCHASE", "units": 10.0 }]
                }]
            }]
        }"#,
    )
    .unwrap();
    assert_eq!(
        cas::handle_cas_validate(&with_investor_pan, true).unwrap(),
        0
    );
    assert_eq!(
        cas::handle_cas_parse(&with_investor_pan, None, true).unwrap(),
        0
    );

    // Test statement without any PAN (breached invariant)
    let no_pan = dir.join("no_pan.json");
    fs::write(
        &no_pan,
        r#"{
            "investor_info": { "name": "Aarav Sharma" },
            "folios": [{
                "folio": "12345",
                "schemes": [{
                    "scheme": "Parag Parikh Flexi Cap",
                    "transactions": [{ "date": "2024-01-01", "type": "PURCHASE", "units": 10.0 }]
                }]
            }]
        }"#,
    )
    .unwrap();
    assert_eq!(cas::handle_cas_validate(&no_pan, true).unwrap(), 1);

    // Test handle_cas_parse on dummy non-JSON file (triggers python branch error handling)
    let dummy_pdf = dir.join("dummy.pdf");
    fs::write(&dummy_pdf, b"not a real pdf").unwrap();
    assert!(cas::handle_cas_parse(&dummy_pdf, Some("pwd"), false).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_mock_list_export_verify() {
    assert_eq!(mock::handle_mock_list(true).unwrap(), 0);
    assert_eq!(mock::handle_mock_list(false).unwrap(), 0);

    let dir = temp_test_dir("mock");
    let out = dir.join("scenario_1.json");
    assert_eq!(mock::handle_mock_export(1, &out, true).unwrap(), 0);
    assert!(out.exists());

    assert_eq!(mock::handle_mock_verify(Some(1), true).unwrap(), 0);
    assert_eq!(mock::handle_mock_verify(None, false).unwrap(), 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_session_lifecycle() {
    let dir = temp_test_dir("session");
    let session_file = dir.join("session.json");

    assert_eq!(
        session::handle_session_new("Test Plan", &session_file, true).unwrap(),
        0
    );
    assert!(session_file.exists());

    assert_eq!(
        session::handle_session_buy(
            &session_file,
            "Parag Parikh Flexi Cap",
            "100",
            "50.0",
            "2024-01-15",
            false,
            true
        )
        .unwrap(),
        0
    );
    assert_eq!(
        session::handle_session_buy(
            &session_file,
            "Parag Parikh Flexi Cap",
            "10",
            "50.0",
            "2024-01-16",
            true,
            false
        )
        .unwrap(),
        0
    );
    assert_eq!(
        session::handle_session_sell(
            &session_file,
            "Parag Parikh Flexi Cap",
            "20",
            "60.0",
            "2024-06-15",
            false,
            true
        )
        .unwrap(),
        0
    );
    assert_eq!(
        session::handle_session_sell(
            &session_file,
            "Parag Parikh Flexi Cap",
            "5",
            "60.0",
            "2024-06-16",
            true,
            false
        )
        .unwrap(),
        0
    );
    assert_eq!(
        session::handle_session_status(&session_file, true).unwrap(),
        0
    );
    assert_eq!(
        session::handle_session_status(&session_file, false).unwrap(),
        0
    );

    assert_eq!(
        session::handle_session_undo(&session_file, false, true).unwrap(),
        0
    );
    assert_eq!(
        session::handle_session_redo(&session_file, false, true).unwrap(),
        0
    );
    assert_eq!(
        session::handle_session_undo(&session_file, true, false).unwrap(),
        0
    );
    assert_eq!(
        session::handle_session_redo(&session_file, true, false).unwrap(),
        1
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_gates() {
    assert_eq!(gate::handle_gate_parity(true).unwrap(), 0);
    assert_eq!(gate::handle_gate_parity(false).unwrap(), 0);
    assert_eq!(gate::handle_gate_pii(true).unwrap(), 0);
    assert_eq!(gate::handle_gate_pii(false).unwrap(), 0);
    assert_eq!(gate::handle_gate_view_boundaries(true).unwrap(), 0);
    assert_eq!(gate::handle_gate_view_boundaries(false).unwrap(), 0);
    assert_eq!(gate::handle_gate_all(true).unwrap(), 0);
    assert_eq!(gate::handle_gate_all(false).unwrap(), 0);
}

#[test]
fn test_security_helpers() {
    let dir = temp_test_dir("security");
    let test_file = dir.join("safe.txt");
    security::atomic_write_file(&test_file, b"hello world").unwrap();
    assert_eq!(fs::read_to_string(&test_file).unwrap(), "hello world");

    let validated = security::validate_safe_input_path(&test_file).unwrap();
    assert!(validated.exists());

    let bad_out = PathBuf::from("bad\0path.txt");
    assert!(security::validate_safe_output_path(&bad_out).is_err());

    let _ = fs::remove_dir_all(&dir);
}
