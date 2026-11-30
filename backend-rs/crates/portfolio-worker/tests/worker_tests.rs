#![allow(
    missing_docs,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::assert_is_empty,
    clippy::undocumented_unsafe_blocks
)]

//! Hermetic integration tests for portfolio-worker.
//!
//! Validates:
//! 1. CAS statement upload job processing (PENDING -> PROCESSING -> COMPLETED, DB entities created, temp file cleaned up).
//! 2. CAS upload job failure handling (missing file -> FAILED with descriptive error message).
//! 3. CAS upload job malformed JSON handling (guaranteed temp file cleanup on failure).
//! 4. NAV refresh job processing (valid AMFI code, date resolution, and invalid code validation).
//! 5. Portfolio historical valuation timeline recalculation.
//! 6. In-memory queue operations and FIFO ordering.
//! 7. Wire serialization parity (camelCase formatting for BullMQ interoperability).
//! 8. BullMQ Redis queue key generation conventions.

use std::io::Write;
use std::path::Path;
use std::str::FromStr;

use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use chrono::{NaiveDate, Utc};
use portfolio_db::InMemoryDatabase;
use portfolio_db::entities::UploadJobStatus;
use portfolio_db::repositories::{PortfolioRepository, TransactionRepository};
use portfolio_worker::WorkerError;
use portfolio_worker::jobs::{
    HistoryRefreshJobData, NavRefreshJobData, ProcessPdfUploadJobData, normalize_tx_type,
    parse_cas_date, process_history_refresh_job, process_history_refresh_job_with_pool,
    process_nav_refresh_job, process_nav_refresh_job_with_pool, process_pdf_job,
    process_pdf_job_with_pool, validate_file_path,
};
use portfolio_worker::queue::{InMemoryJobQueue, JobQueue, RedisBullQueue};
use rust_decimal::Decimal;
use serde_json::json;
use tempfile::NamedTempFile;
use uuid::Uuid;

static TEST_ENV_MUTEX: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).expect("valid decimal string")
}

#[tokio::test]
async fn test_cas_upload_job_processing_success() {
    let db = InMemoryDatabase::new();
    let queue = InMemoryJobQueue::<ProcessPdfUploadJobData>::new();

    // 1. Setup synthetic user (privacy compliant)
    let user = db.create_user("aarav.sharma@example.com", "hashed_secret");
    let job_id = Uuid::new_v4();

    // 2. Create synthetic CAS JSON file with multi-PAN schemes
    let mut temp_file = NamedTempFile::new().expect("Failed to create temp file");

    let cas_json = r#"{
        "investor_info": {
            "name": "Aarav Sharma",
            "pan": "ABCDE1234F",
            "email": "aarav.sharma@example.com"
        },
        "folios": [
            {
                "folio": "12345/NIPPON",
                "amc": "Nippon India Mutual Fund",
                "pan": "ABCDE1234F",
                "schemes": [
                    {
                        "scheme": "Nippon India Small Cap Fund Direct Growth",
                        "isin": "INF204K01UN4",
                        "amfi": "119551",
                        "pan": "ABCDE1234F",
                        "close": 150.0,
                        "valuation": { "nav": 120.0, "cost": 15500.0 },
                        "transactions": [
                            {
                                "date": "2023-01-15",
                                "type": "PURCHASE",
                                "units": 100.0,
                                "amount": 10000.0,
                                "nav": 100.0,
                                "balance": 100.0
                            },
                            {
                                "date": "2023-02-15",
                                "type": "PURCHASE_SIP",
                                "units": 50.0,
                                "amount": 5500.0,
                                "nav": 110.0,
                                "balance": 150.0
                            }
                        ]
                    }
                ]
            },
            {
                "folio": "67890/HDFC",
                "amc": "HDFC Mutual Fund",
                "pan": "ALPAC1001A",
                "schemes": [
                    {
                        "scheme": "HDFC Top 100 Fund Direct Plan Growth",
                        "isin": "INF179K01BE2",
                        "amfi": "100033",
                        "pan": "ALPAC1001A",
                        "close": 200.0,
                        "valuation": { "nav": 100.0, "cost": 20000.0 },
                        "transactions": [
                            {
                                "date": "2023-03-01",
                                "type": "PURCHASE",
                                "units": 200.0,
                                "amount": 20000.0,
                                "nav": 100.0,
                                "balance": 200.0
                            }
                        ]
                    }
                ]
            }
        ]
    }"#;

    temp_file
        .write_all(cas_json.as_bytes())
        .expect("Failed to write CAS JSON");
    // Persist file path so it stays on disk until worker unlinks it
    let (_file, path_buf) = temp_file.keep().expect("Failed to persist temp file");
    let file_path = path_buf.to_str().expect("valid path").to_string();

    // 3. Register initial UploadJob in DB
    let initial_job = db.create_upload_job(job_id, user.id, &file_path);
    assert_eq!(initial_job.status, UploadJobStatus::Pending);
    assert!(initial_job.started_at.is_none());
    assert!(initial_job.completed_at.is_none());

    // 4. Enqueue job
    let job_data = ProcessPdfUploadJobData::new(user.id, &file_path, job_id);
    let enqueued_id = queue.enqueue(job_data.clone()).await.expect("enqueue job");
    assert!(!enqueued_id.is_empty());

    // 5. Dequeue and process job
    let dequeued = queue
        .dequeue()
        .await
        .expect("dequeue job")
        .expect("job exists");
    assert_eq!(dequeued.job_id, job_id);

    process_pdf_job(&dequeued, &db)
        .await
        .expect("Process CAS job should succeed");

    // 6. Verify UploadJob transitions: COMPLETED with timestamps
    let finished_job = db
        .get_upload_job(job_id)
        .expect("UploadJob must exist in DB");
    assert_eq!(finished_job.status, UploadJobStatus::Completed);
    assert!(finished_job.started_at.is_some(), "started_at must be set");
    assert!(
        finished_job.completed_at.is_some(),
        "completed_at must be set"
    );
    assert!(finished_job.message.is_none(), "no error message expected");

    // 7. Verify temporary file was cleaned up by the worker
    assert!(
        !Path::new(&file_path).exists(),
        "Worker must clean up temporary uploaded file after completion"
    );

    // 8. Verify Multi-PAN Isolation & Ingested Entities
    // Self profile (ABCDE1234F)
    let profile_self = db
        .find_profile_by_pan(user.id, "ABCDE1234F")
        .expect("Self profile must exist");
    assert_eq!(profile_self.pan, "ABCDE1234F");

    let port_self = db
        .find_portfolio_by_profile(user.id, profile_self.id)
        .expect("Self portfolio must exist");

    let asset1 = db
        .find_asset_by_isin("INF204K01UN4")
        .expect("Nippon asset must exist");
    assert_eq!(asset1.amfi_code.as_deref(), Some("119551"));

    let folio1 = db
        .find_folio(port_self.id, asset1.id, "12345/NIPPON")
        .expect("Folio 1 must exist");
    let txs1 = db.list_by_folio(folio1.id).await.expect("folio 1 txs");
    assert_eq!(txs1.len(), 2);
    assert_eq!(txs1[0].tx_type, "PURCHASE");
    assert_eq!(txs1[0].units, dec("100.0"));
    assert_eq!(txs1[1].tx_type, "SIP");
    assert_eq!(txs1[1].units, dec("50.0"));

    // Family Member profile (ALPAC1001A)
    let profile_member = db
        .find_profile_by_pan(user.id, "ALPAC1001A")
        .expect("Family member profile must exist");
    assert_eq!(profile_member.pan, "ALPAC1001A");

    let port_member = db
        .find_portfolio_by_profile(user.id, profile_member.id)
        .expect("Family portfolio must exist");
    assert_ne!(port_self.id, port_member.id);

    let asset2 = db
        .find_asset_by_isin("INF179K01BE2")
        .expect("HDFC asset must exist");
    let folio2 = db
        .find_folio(port_member.id, asset2.id, "67890/HDFC")
        .expect("Folio 2 must exist");
    let txs2 = db.list_by_folio(folio2.id).await.expect("folio 2 txs");
    assert_eq!(txs2.len(), 1);
    assert_eq!(txs2[0].units, dec("200.0"));

    // 9. Verify Chained History Refresh: Both touched portfolios must have historical valuations
    let valuations_self = db.list_historical_valuations(port_self.id);
    assert!(
        !valuations_self.is_empty(),
        "Self portfolio must have historical valuation timeline calculated"
    );
    let valuations_member = db.list_historical_valuations(port_member.id);
    assert!(
        !valuations_member.is_empty(),
        "Family member portfolio must have historical valuation timeline calculated"
    );
}

#[tokio::test]
async fn test_cas_upload_job_failure_missing_file() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("neha.patel@example.com", "pwd");
    let job_id = Uuid::new_v4();
    let missing_path = "/tmp/non_existent_cas_upload_statement_9999.json";

    // Register job in DB
    db.create_upload_job(job_id, user.id, missing_path);

    let job_data = ProcessPdfUploadJobData::new(user.id, missing_path, job_id);

    // Process job with non-existent file
    let result = process_pdf_job(&job_data, &db).await;

    // Verify error returned is FileNotFound
    assert!(matches!(result, Err(WorkerError::FileNotFound(_))));

    // Verify UploadJob status in DB is FAILED with error message
    let failed_job = db.get_upload_job(job_id).expect("Job must exist");
    assert_eq!(failed_job.status, UploadJobStatus::Failed);
    assert!(failed_job.started_at.is_some());
    assert!(failed_job.completed_at.is_some());
    assert!(
        failed_job
            .message
            .as_deref()
            .unwrap_or("")
            .contains("File not found at path"),
        "Message should report missing file"
    );
}

#[tokio::test]
async fn test_cas_upload_job_failure_malformed_json_cleans_up_file() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("investor.malformed@example.com", "pwd");
    let job_id = Uuid::new_v4();

    // Create a temp file with invalid JSON
    let mut temp_file = NamedTempFile::new().expect("temp file");
    temp_file
        .write_all(b"{ invalid_json_syntax: true,")
        .expect("write");
    let (_file, path_buf) = temp_file.keep().expect("keep");
    let file_path = path_buf.to_str().expect("path").to_string();

    db.create_upload_job(job_id, user.id, &file_path);
    let job_data = ProcessPdfUploadJobData::new(user.id, &file_path, job_id);

    let result = process_pdf_job(&job_data, &db).await;
    assert!(matches!(result, Err(WorkerError::ParseError(_))));

    // Verify status is FAILED
    let job = db.get_upload_job(job_id).expect("job");
    assert_eq!(job.status, UploadJobStatus::Failed);

    // Verify temporary file is cleaned up even on parse error
    assert!(
        !Path::new(&file_path).exists(),
        "Temporary file must be cleaned up even if parsing fails"
    );
}

#[tokio::test]
async fn test_nav_refresh_job_processing() {
    let db = InMemoryDatabase::new();

    // 1. Valid AMFI code with explicit date and NAV
    let test_date = NaiveDate::from_ymd_opt(2024, 6, 15).unwrap();
    let job_data = NavRefreshJobData::new("122639")
        .with_date(test_date)
        .with_nav(dec("145.7500"));

    let record = process_nav_refresh_job(&job_data, &db)
        .await
        .expect("NAV refresh should succeed");
    assert_eq!(record.amfi_code, "122639");
    assert_eq!(record.date, test_date);
    assert_eq!(record.nav, dec("145.7500"));

    // Verify stored in DB
    let found = db.get_nav("122639", test_date).expect("nav found in db");
    assert_eq!(found.nav, dec("145.7500"));

    // 2. Refresh with default date and default NAV (offline fallback)
    if std::env::var("MFAPI_BASE_URL").is_err() {
        portfolio_worker::jobs::nav_refresh::set_mfapi_base_url_override(Some(
            "http://127.0.0.1:1".to_string(),
        ));
    }
    let job_default = NavRefreshJobData::new("120716");
    let err_default = process_nav_refresh_job(&job_default, &db).await;
    assert!(
        err_default.is_err(),
        "Should fail rather than fabricating 100.00 NAV"
    );
    assert!(db.list_navs("120716").is_empty());

    // 3. Validation: Non-numeric AMFI code must fail
    let invalid_job = NavRefreshJobData::new("AMFI_INVALID_ABC");
    let err_invalid = process_nav_refresh_job(&invalid_job, &db).await;
    assert!(matches!(err_invalid, Err(WorkerError::InvalidAmfiCode(_))));

    // 4. Validation: Empty AMFI code must fail
    let empty_job = NavRefreshJobData::new("   ");
    let err_empty = process_nav_refresh_job(&empty_job, &db).await;
    assert!(matches!(err_empty, Err(WorkerError::InvalidAmfiCode(_))));
}

#[tokio::test]
async fn test_process_nav_refresh_job_with_mfapi_payload() {
    let _env_guard = TEST_ENV_MUTEX.lock().await;
    let mock_app = Router::new().route(
        "/mf/{scheme_code}/latest",
        get(
            |axum::extract::Path(scheme_code): axum::extract::Path<String>| async move {
                if scheme_code == "122639" {
                    Json(json!({
                        "status": "SUCCESS",
                        "meta": {
                            "scheme_code": 122639,
                            "scheme_name": "Parag Parikh Flexi Cap Fund"
                        },
                        "data": [
                            {
                                "date": "24-10-2026",
                                "nav": "89.4520"
                            }
                        ]
                    }))
                    .into_response()
                } else {
                    axum::http::StatusCode::NOT_FOUND.into_response()
                }
            },
        ),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let port = listener.local_addr().unwrap().port();
    let base_url = format!("http://127.0.0.1:{port}");

    tokio::spawn(async move {
        axum::serve(listener, mock_app).await.ok();
    });

    portfolio_worker::jobs::nav_refresh::set_mfapi_base_url_override(Some(base_url.clone()));

    let db = InMemoryDatabase::new();
    let job_data = NavRefreshJobData::new("122639");

    let record = process_nav_refresh_job(&job_data, &db)
        .await
        .expect("NAV refresh should succeed");

    assert_eq!(record.amfi_code, "122639");
    let expected_date = NaiveDate::from_ymd_opt(2026, 10, 24).unwrap();
    assert_eq!(record.date, expected_date);
    assert_eq!(record.nav, dec("89.4520"));

    let stored = db
        .get_nav("122639", expected_date)
        .expect("nav stored in db");
    assert_eq!(stored.nav, dec("89.4520"));

    // Also test process_nav_refresh_job_with_pool with None pool
    let rec_pool = process_nav_refresh_job_with_pool(&job_data, &db, None)
        .await
        .expect("process_nav_refresh_job_with_pool should succeed");
    assert_eq!(rec_pool.amfi_code, "122639");
    assert_eq!(rec_pool.nav, dec("89.4520"));
}

#[tokio::test]
async fn test_process_nav_refresh_job_fallback_when_http_fails() {
    let _env_guard = TEST_ENV_MUTEX.lock().await;
    // Point to non-responsive or 404 endpoint
    let mock_app = Router::new().route(
        "/mf/{scheme_code}/latest",
        get(|| async { axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response() }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let port = listener.local_addr().unwrap().port();
    let base_url = format!("http://127.0.0.1:{port}");

    tokio::spawn(async move {
        axum::serve(listener, mock_app).await.ok();
    });

    portfolio_worker::jobs::nav_refresh::set_mfapi_base_url_override(Some(base_url.clone()));

    let db = InMemoryDatabase::new();
    let job_data = NavRefreshJobData::new("118989");

    // Must fail without fabricating synthetic 100.00 NAV
    let res = process_nav_refresh_job(&job_data, &db).await;
    assert!(
        res.is_err(),
        "Should fail instead of writing synthetic 100.00 NAV"
    );
    assert!(db.list_navs("118989").is_empty());
}

#[tokio::test]
async fn test_history_refresh_job_processing() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("valuation.user@example.com", "pwd");

    let portfolio = db
        .create_portfolio(user.id, "Wealth Accumulator", None)
        .await
        .expect("portfolio");

    let asset = db.create_asset(
        "MUTUAL_FUND",
        "UTI Nifty 50 Index Fund",
        Some("INF789FB1X41"),
        Some("120716"),
        None,
        None,
    );

    let folio = db
        .create_folio(portfolio.id, asset.id, "FOLIO-VAL-1", None, None)
        .expect("folio");

    // Checkpoint 1: 2023-01-10: Buy 100 units @ 100 = 10,000
    db.create_transaction(
        folio.id,
        NaiveDate::from_ymd_opt(2023, 1, 10).unwrap(),
        "PURCHASE",
        dec("10000.00"),
        dec("100.0000"),
        dec("100.0000"),
        dec("100.0000"),
        Some("TX-V1"),
    )
    .await
    .expect("tx1");

    // Checkpoint 2: 2023-06-15: Buy 50 units @ 120 = 6,000 (total units: 150, total cost: 16000)
    db.create_transaction(
        folio.id,
        NaiveDate::from_ymd_opt(2023, 6, 15).unwrap(),
        "PURCHASE_SIP",
        dec("6000.00"),
        dec("50.0000"),
        dec("120.0000"),
        dec("150.0000"),
        Some("TX-V2"),
    )
    .await
    .expect("tx2");

    // Process history refresh job
    let job_data = HistoryRefreshJobData::new(portfolio.id);
    let records = process_history_refresh_job(&job_data, &db)
        .await
        .expect("history refresh should succeed");

    assert!(records.len() >= 2, "Should have at least 2 checkpoints");

    // Verify Checkpoint 1 (Transaction on 2023-01-10)
    let cp1 = records
        .iter()
        .find(|r| r.date == NaiveDate::from_ymd_opt(2023, 1, 10).unwrap())
        .expect("checkpoint 1 on 2023-01-10");
    assert_eq!(cp1.cost, dec("10000.00"));
    assert_eq!(cp1.value, dec("10000.000000"));

    // Verify intermediate granular checkpoints exist (e.g. month-end Jan 31, Fridays)
    let jan_31 = records
        .iter()
        .find(|r| r.date == NaiveDate::from_ymd_opt(2023, 1, 31).unwrap())
        .expect("month-end checkpoint on 2023-01-31");
    assert_eq!(jan_31.cost, dec("10000.00"));

    // Verify Checkpoint 2 (Transaction on 2023-06-15)
    let cp2 = records
        .iter()
        .find(|r| r.date == NaiveDate::from_ymd_opt(2023, 6, 15).unwrap())
        .expect("checkpoint 2 on 2023-06-15");
    assert_eq!(cp2.cost, dec("16000.00"));
    // 150 units * 120 NAV = 18,000
    assert_eq!(cp2.value, dec("18000.000000"));

    // Verify non-existent portfolio returns error
    let bad_portfolio_id = Uuid::new_v4();
    let bad_job = HistoryRefreshJobData::new(bad_portfolio_id);
    let bad_res = process_history_refresh_job(&bad_job, &db).await;
    assert!(matches!(bad_res, Err(WorkerError::PortfolioNotFound(_))));
}

#[tokio::test]
async fn test_history_refresh_job_marks_today_to_live_market_nav() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("market.user@example.com", "hash");
    let portfolio = db
        .create_portfolio(user.id, "Market NAV Test Portfolio", None)
        .await
        .unwrap();

    let amfi_code = "119001";
    let asset = db.create_asset(
        "MUTUAL_FUND",
        "Market Alpha Equity Fund",
        Some("INF109K01MK1"),
        Some(amfi_code),
        None,
        None,
    );

    let folio = db
        .create_folio(portfolio.id, asset.id, "FOLIO-MK-1", None, None)
        .expect("folio");

    let t0 = Utc::now().date_naive() - chrono::Duration::days(45);
    let today = Utc::now().date_naive();

    // Purchase 100 units @ 100 on t0
    db.create_transaction(
        folio.id,
        t0,
        "PURCHASE",
        dec("10000.00"),
        dec("100.0000"),
        dec("100.0000"),
        dec("100.0000"),
        Some("TX-MK1"),
    )
    .await
    .expect("tx1");

    // Live AMFI market NAV today is 250 (appreciated by 150%)
    db.store_nav(amfi_code, today, dec("250.00"));

    let job_data = HistoryRefreshJobData::new(portfolio.id);
    let records = process_history_refresh_job(&job_data, &db)
        .await
        .expect("history refresh should succeed");

    assert!(records.len() >= 2);
    let today_rec = records.last().expect("today checkpoint");
    assert_eq!(today_rec.date, today);
    assert_eq!(today_rec.cost, dec("10000.00"));
    // Marked to market: 100 units * 250.00 NAV = 25,000.00 (not historical 10,000!)
    assert_eq!(today_rec.value, dec("25000.000000"));
}

#[tokio::test]
async fn test_in_memory_job_queue_operations() {
    let queue = InMemoryJobQueue::<NavRefreshJobData>::new();
    assert!(queue.is_empty().await);
    assert_eq!(queue.len().await, 0);

    let job1 = NavRefreshJobData::new("120716");
    let job2 = NavRefreshJobData::new("122639");

    let id1 = queue.enqueue(job1.clone()).await.expect("enqueue 1");
    let id2 = queue.enqueue(job2.clone()).await.expect("enqueue 2");

    assert!(!id1.is_empty());
    assert!(!id2.is_empty());
    assert_ne!(id1, id2);
    assert_eq!(queue.len().await, 2);

    // Verify FIFO ordering
    let dequeued1 = queue.dequeue().await.expect("dequeue 1").expect("some");
    assert_eq!(dequeued1.amfi_code, "120716");

    let dequeued2 = queue.dequeue().await.expect("dequeue 2").expect("some");
    assert_eq!(dequeued2.amfi_code, "122639");

    // Queue empty now
    let dequeued3 = queue.dequeue().await.expect("dequeue 3");
    assert!(dequeued3.is_none());
    assert!(queue.is_empty().await);

    // Test clear
    queue
        .enqueue(NavRefreshJobData::new("100001"))
        .await
        .unwrap();
    assert_eq!(queue.len().await, 1);
    queue.clear().await;
    assert!(queue.is_empty().await);
}

#[test]
fn test_job_models_serialization_wire_parity() {
    let user_id = Uuid::new_v4();
    let job_id = Uuid::new_v4();

    // 1. ProcessPdfUploadJobData: camelCase wire parity with BullMQ
    let pdf_job = ProcessPdfUploadJobData::new(user_id, "/tmp/test.pdf", job_id)
        .with_password("statement_pwd");
    let json = serde_json::to_string(&pdf_job).expect("serialize pdf job");
    assert!(json.contains("\"userId\""));
    assert!(json.contains("\"filePath\""));
    assert!(json.contains("\"password\""));
    assert!(json.contains("\"jobId\""));

    let deserialized: ProcessPdfUploadJobData =
        serde_json::from_str(&json).expect("deserialize pdf job");
    assert_eq!(deserialized, pdf_job);

    // 2. NavRefreshJobData
    let date = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
    let nav_job = NavRefreshJobData::new("122639")
        .with_date(date)
        .with_nav(dec("150.00"));
    let nav_json = serde_json::to_string(&nav_job).expect("serialize nav job");
    assert!(nav_json.contains("\"amfiCode\""));
    assert!(nav_json.contains("\"asOfDate\""));
    assert!(nav_json.contains("\"nav\""));

    let deserialized_nav: NavRefreshJobData =
        serde_json::from_str(&nav_json).expect("deserialize nav job");
    assert_eq!(deserialized_nav, nav_job);

    // 3. HistoryRefreshJobData
    let port_id = Uuid::new_v4();
    let hist_job = HistoryRefreshJobData::new(port_id);
    let hist_json = serde_json::to_string(&hist_job).expect("serialize hist job");
    assert!(hist_json.contains("\"portfolioId\""));

    let deserialized_hist: HistoryRefreshJobData =
        serde_json::from_str(&hist_json).expect("deserialize hist job");
    assert_eq!(deserialized_hist, hist_job);
}

#[test]
fn test_redis_bull_queue_key_generation() {
    let client = redis::Client::open("redis://127.0.0.1:6379").expect("valid client");
    let queue = RedisBullQueue::new(client, "pdfUploadQueue");

    assert_eq!(queue.queue_name(), "pdfUploadQueue");
    assert_eq!(queue.wait_key(), "bull:pdfUploadQueue:wait");
    assert_eq!(queue.id_key(), "bull:pdfUploadQueue:id");
    assert_eq!(queue.job_key("101"), "bull:pdfUploadQueue:101");
}

#[tokio::test]
async fn test_multi_asset_portfolio_valuation_independent() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("multi.asset@example.com", "pwd");

    let portfolio = db
        .create_portfolio(user.id, "Multi Asset Balanced", None)
        .await
        .expect("portfolio");

    // Asset A: Large Cap equity fund (NAV ~100)
    let asset_a = db.create_asset(
        "MUTUAL_FUND",
        "Nifty 50 Index Fund",
        Some("INF789FB1X41"),
        Some("120716"),
        None,
        None,
    );
    let folio_a = db
        .create_folio(portfolio.id, asset_a.id, "FOLIO-A", None, None)
        .expect("folio a");

    // Asset B: Liquid / Overnight fund (NAV ~10)
    let asset_b = db.create_asset(
        "MUTUAL_FUND",
        "Liquid Cash Fund",
        Some("INF200K01VA1"),
        Some("119551"),
        None,
        None,
    );
    let folio_b = db
        .create_folio(portfolio.id, asset_b.id, "FOLIO-B", None, None)
        .expect("folio b");

    let date1 = NaiveDate::from_ymd_opt(2023, 1, 15).unwrap();

    // Folio A: Buy 100 units @ 100 NAV = 10,000 cost, 10,000 value
    db.create_transaction(
        folio_a.id,
        date1,
        "PURCHASE",
        dec("10000.00"),
        dec("100.0000"),
        dec("100.0000"),
        dec("100.0000"),
        Some("TX-A1"),
    )
    .await
    .expect("tx a1");

    // Folio B: Buy 1,000 units @ 10 NAV = 10,000 cost, 10,000 value
    db.create_transaction(
        folio_b.id,
        date1,
        "PURCHASE",
        dec("10000.00"),
        dec("1000.0000"),
        dec("10.0000"),
        dec("1000.0000"),
        Some("TX-B1"),
    )
    .await
    .expect("tx b1");

    let job_data = HistoryRefreshJobData::new(portfolio.id);
    let records = process_history_refresh_job(&job_data, &db)
        .await
        .expect("multi asset history refresh should succeed");

    assert!(!records.is_empty());
    let checkpoint = &records[0];
    assert_eq!(checkpoint.date, date1);
    // Verified: Value must be (100 * 100) + (1000 * 10) = 10,000 + 10,000 = 20,000
    // NOT lumped into 1,100 * 10 = 11,000
    assert_eq!(checkpoint.value, dec("20000.00"));
    assert_eq!(checkpoint.cost, dec("20000.00"));

    // Checkpoint 2: Folio A sells 50 units (partial redemption) @ 120 NAV on 2023-04-01
    // Remaining in Folio A: 50 units @ 120 NAV = 6,000 value, 5,000 cost basis (FIFO)
    // Folio B remains: 1,000 units @ 10 NAV = 10,000 value, 10,000 cost basis
    // Total value = 6,000 + 10,000 = 16,000; Total cost = 5,000 + 10,000 = 15,000
    let date2 = NaiveDate::from_ymd_opt(2023, 4, 1).unwrap();
    db.create_transaction(
        folio_a.id,
        date2,
        "REDEMPTION",
        dec("6000.00"),
        dec("50.0000"),
        dec("120.0000"),
        dec("50.0000"),
        Some("TX-A2-SELL"),
    )
    .await
    .expect("tx a2 sell");

    let records2 = process_history_refresh_job(&job_data, &db)
        .await
        .expect("refresh after redemption");

    let cp2 = records2
        .iter()
        .find(|r| r.date == date2)
        .expect("date2 record");
    assert_eq!(cp2.value, dec("16000.00"));
    assert_eq!(cp2.cost, dec("15000.00"));
}

#[tokio::test]
async fn test_path_sandboxing_and_safe_cleanup() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("security.sandbox@example.com", "pwd");

    // 1. Path traversal with .. must be rejected with ValidationError without touching filesystem
    let traversal_job_id = Uuid::new_v4();
    let traversal_path = "uploads/../../etc/passwd";
    db.create_upload_job(traversal_job_id, user.id, traversal_path);
    let job_data1 = ProcessPdfUploadJobData::new(user.id, traversal_path, traversal_job_id);
    let res1 = process_pdf_job(&job_data1, &db).await;
    assert!(matches!(res1, Err(WorkerError::ValidationError(_))));
    let failed_job1 = db.get_upload_job(traversal_job_id).unwrap();
    assert_eq!(failed_job1.status, UploadJobStatus::Failed);

    // 2. Disallowed directory outside uploads/ or temp dir must be rejected with ValidationError
    let disallowed_job_id = Uuid::new_v4();
    let disallowed_path = "/etc/hosts";
    db.create_upload_job(disallowed_job_id, user.id, disallowed_path);
    let job_data2 = ProcessPdfUploadJobData::new(user.id, disallowed_path, disallowed_job_id);
    let res2 = process_pdf_job(&job_data2, &db).await;
    assert!(matches!(res2, Err(WorkerError::ValidationError(_))));
    let failed_job2 = db.get_upload_job(disallowed_job_id).unwrap();
    assert_eq!(failed_job2.status, UploadJobStatus::Failed);

    // 3. validate_file_path unit assertions
    assert!(validate_file_path("/tmp/test.pdf").is_ok());
    assert!(validate_file_path("uploads/statement.pdf").is_ok());
    assert!(validate_file_path("./uploads/statement.pdf").is_ok());
    assert!(validate_file_path("/tmp/../etc/passwd").is_err());
    assert!(validate_file_path("uploads/../../etc/shadow").is_err());
    assert!(validate_file_path("/etc/shadow").is_err());
}

#[test]
fn test_date_parsing_and_tx_type_normalization() {
    // 1. DD/MM/YYYY date format
    let parsed_slash = parse_cas_date("15/01/2024").expect("valid DD/MM/YYYY");
    assert_eq!(parsed_slash, NaiveDate::from_ymd_opt(2024, 1, 15).unwrap());

    // Existing formats
    let parsed_iso = parse_cas_date("2024-01-15").expect("valid ISO");
    assert_eq!(parsed_iso, NaiveDate::from_ymd_opt(2024, 1, 15).unwrap());

    let parsed_dash = parse_cas_date("15-Jan-2024").expect("valid DD-Mon-YYYY");
    assert_eq!(parsed_dash, NaiveDate::from_ymd_opt(2024, 1, 15).unwrap());

    // 2. Transaction type priority: SWITCH_IN before PURCHASE, SWITCH_OUT before REDEMPTION
    assert_eq!(normalize_tx_type("SWITCH IN - PURCHASE"), "SWITCH_IN");
    assert_eq!(normalize_tx_type("SWITCH IN"), "SWITCH_IN");
    assert_eq!(normalize_tx_type("SWITCH_IN"), "SWITCH_IN");
    assert_eq!(normalize_tx_type("PURCHASE"), "PURCHASE");
    assert_eq!(normalize_tx_type("BUY"), "PURCHASE");

    assert_eq!(normalize_tx_type("SWITCH OUT - REDEMPTION"), "SWITCH_OUT");
    assert_eq!(normalize_tx_type("SWITCH OUT"), "SWITCH_OUT");
    assert_eq!(normalize_tx_type("SWITCH_OUT"), "SWITCH_OUT");
    assert_eq!(normalize_tx_type("REDEMPTION"), "REDEMPTION");
    assert_eq!(normalize_tx_type("SELL"), "REDEMPTION");
}

#[tokio::test]
async fn test_cas_upload_job_dummy_pdf_failure_and_cleanup() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("pdf.failure@example.com", "secret");
    let job_id = Uuid::new_v4();

    // Create a temporary file with %PDF header but invalid/empty CAS contents
    let mut temp_file = NamedTempFile::new().expect("create temp file");
    temp_file
        .write_all(b"%PDF-1.4 dummy corrupt content")
        .expect("write dummy pdf");
    let temp_path = temp_file.path().to_path_buf();

    db.create_upload_job(job_id, user.id, &temp_path.to_string_lossy());

    let job_data =
        ProcessPdfUploadJobData::new(user.id, temp_path.to_string_lossy().to_string(), job_id);
    let result = process_pdf_job(&job_data, &db).await;

    // Should fail with ParseError because dummy content cannot be parsed
    assert!(result.is_err());
    let failed_job = db.get_upload_job(job_id).expect("job exists");
    assert_eq!(failed_job.status, UploadJobStatus::Failed);
    assert!(failed_job.message.is_some());

    // Verify temp file is cleanly removed
    assert!(!temp_path.exists());
}

#[tokio::test]
async fn test_history_refresh_with_pool_fallback_none() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("hr_pool@example.com", "secret");
    let portfolio = db
        .create_portfolio(user.id, "History Refresh Pool Test", None)
        .await
        .unwrap();

    let job_data = HistoryRefreshJobData::new(portfolio.id);
    let records = process_history_refresh_job_with_pool(&job_data, &db, None)
        .await
        .expect("history refresh with pool=None should succeed");

    assert!(!records.is_empty());
}

#[tokio::test]
async fn test_cas_upload_job_with_pool_fallback_none() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("cas_pool@example.com", "secret");
    let job_id = Uuid::new_v4();

    let cas_json = json!({
        "investor_info": {
            "name": "Arjun Mehta",
            "pan": "ABCDE1234F"
        },
        "folios": [
            {
                "folio": "FOLIO-POOL-1",
                "amc": "HDFC Mutual Fund",
                "pan": "ABCDE1234F",
                "schemes": [
                    {
                        "scheme": "HDFC Mid-Cap Opportunities Fund",
                        "isin": "INF179K01123",
                        "amfi": "100123",
                        "transactions": [
                            {
                                "date": "15-Jan-2024",
                                "description": "Purchase",
                                "amount": 10000.0,
                                "units": 100.0,
                                "nav": 100.0,
                                "balance": 100.0,
                                "type": "PURCHASE"
                            }
                        ]
                    }
                ]
            }
        ]
    });

    let mut temp_file = NamedTempFile::new().expect("create temp file");
    temp_file
        .write_all(cas_json.to_string().as_bytes())
        .expect("write test cas json");
    let temp_path = temp_file.path().to_path_buf();

    db.create_upload_job(job_id, user.id, &temp_path.to_string_lossy());
    let job_data =
        ProcessPdfUploadJobData::new(user.id, temp_path.to_string_lossy().to_string(), job_id);

    let result = process_pdf_job_with_pool(&job_data, &db, None).await;
    assert!(result.is_ok());

    let job = db.get_upload_job(job_id).expect("job exists");
    assert_eq!(job.status, UploadJobStatus::Completed);
}

#[tokio::test]
async fn test_cas_upload_deduplication_and_sub_account_normalization() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("synthetic.investor@example.com", "pwd");

    // 1. First upload: CAS JSON with folio "15161515 / 16"
    let cas_json_1 = serde_json::json!({
        "investor_info": { "name": "Synthetic Investor", "pan": "ABCDE1234F" },
        "folios": [{
            "folio": "15161515 / 16",
            "amc": "Kotak Mutual Fund",
            "pan": "ABCDE1234F",
            "schemes": [{
                "scheme": "Kotak Infrastructure Fund",
                "isin": "INF178L01AL9",
                "amfi": "133801",
                "transactions": [
                    { "date": "2024-01-15", "type": "PURCHASE", "amount": 10000.0, "units": 100.0, "nav": 100.0, "balance": 100.0 },
                    { "date": "2024-02-15", "type": "PURCHASE_SIP", "amount": 5000.0, "units": 50.0, "nav": 100.0, "balance": 150.0 }
                ]
            }]
        }]
    });

    let mut temp_file_1 = NamedTempFile::new().expect("create temp file");
    temp_file_1
        .write_all(cas_json_1.to_string().as_bytes())
        .expect("write test cas json");
    let temp_path_1 = temp_file_1.path().to_path_buf();

    let job_id_1 = Uuid::new_v4();
    db.create_upload_job(job_id_1, user.id, &temp_path_1.to_string_lossy());
    let job_data_1 =
        ProcessPdfUploadJobData::new(user.id, temp_path_1.to_string_lossy().to_string(), job_id_1);

    let res1 = process_pdf_job_with_pool(&job_data_1, &db, None).await;
    assert!(res1.is_ok());

    let profile = db
        .find_profile_by_pan(user.id, "ABCDE1234F")
        .expect("profile exists");
    let portfolio = db
        .find_portfolio_by_profile(user.id, profile.id)
        .expect("portfolio exists");
    let folios_after_1 = db.list_folios_by_portfolio(portfolio.id);
    assert_eq!(folios_after_1.len(), 1, "Must have exactly 1 folio created");
    let txs_1 = db.list_by_folio(folios_after_1[0].id).await.unwrap();
    assert_eq!(txs_1.len(), 2, "Must have exactly 2 transactions");

    // 2. Second upload: CAS JSON with folio "15161515" (stripped check digit), identical transactions,
    // plus a new transaction, a stamp duty line, and a 0-unit note
    let cas_json_2 = serde_json::json!({
        "investor_info": { "name": "Synthetic Investor", "pan": "ABCDE1234F" },
        "folios": [{
            "folio": "15161515",
            "amc": "Kotak Mutual Fund",
            "pan": "ABCDE1234F",
            "schemes": [{
                "scheme": "Kotak Infrastructure Fund",
                "isin": "INF178L01AL9",
                "amfi": "133801",
                "transactions": [
                    { "date": "2024-01-15", "type": "PURCHASE", "amount": 10000.0, "units": 100.0, "nav": 100.0, "balance": 100.0 },
                    { "date": "2024-02-15", "type": "PURCHASE_SIP", "amount": 5000.0, "units": 50.0, "nav": 100.0, "balance": 150.0 },
                    { "date": "2024-03-15", "type": "PURCHASE_SIP", "amount": 5000.0, "units": 45.0, "nav": 111.11, "balance": 195.0 },
                    { "date": "2024-03-15", "type": "Stamp Duty Tax", "amount": 0.25, "units": 0.0, "nav": 0.0, "balance": 0.0 },
                    { "date": "2024-03-16", "type": "Remarks", "amount": 0.0, "units": 0.0, "nav": 0.0, "balance": 0.0 }
                ]
            }]
        }]
    });

    let mut temp_file_2 = NamedTempFile::new().expect("create temp file");
    temp_file_2
        .write_all(cas_json_2.to_string().as_bytes())
        .expect("write test cas json");
    let temp_path_2 = temp_file_2.path().to_path_buf();

    let job_id_2 = Uuid::new_v4();
    db.create_upload_job(job_id_2, user.id, &temp_path_2.to_string_lossy());
    let job_data_2 =
        ProcessPdfUploadJobData::new(user.id, temp_path_2.to_string_lossy().to_string(), job_id_2);

    let res2 = process_pdf_job_with_pool(&job_data_2, &db, None).await;
    assert!(res2.is_ok());

    // Verify sub-account normalization: Still exactly 1 folio, NOT 2 folios!
    let folios_after_2 = db.list_folios_by_portfolio(portfolio.id);
    assert_eq!(
        folios_after_2.len(),
        1,
        "Must reuse existing folio despite sub-account check-digit difference"
    );

    // Verify deduplication: 2 original + 1 new SIP + 1 stamp duty = 4 transactions (the 0-unit 0-amount remark was skipped)
    let txs_2 = db.list_by_folio(folios_after_2[0].id).await.unwrap();
    assert_eq!(
        txs_2.len(),
        4,
        "Must not duplicate identical transactions and must filter out 0-unit 0-amount notes"
    );

    // Verify stamp duty normalization: tx_type is STAMP_DUTY_TAX, not PURCHASE
    let stamp_tx = txs_2
        .iter()
        .find(|t| t.amount == rust_decimal::Decimal::new(25, 2))
        .expect("stamp duty tx exists");
    assert_eq!(stamp_tx.tx_type, "STAMP_DUTY");

    // Verify deduplication resilience against sign discrepancies (negative vs positive amounts/units)
    let has_dup = db.has_duplicate_transaction(
        folios_after_2[0].id,
        chrono::NaiveDate::from_ymd_opt(2024, 1, 15).unwrap(),
        "PURCHASE",
        rust_decimal::Decimal::from_str("-10000.0").unwrap(),
        rust_decimal::Decimal::from_str("-100.0").unwrap(),
    );
    assert!(
        has_dup,
        "Deduplication check must match magnitude regardless of sign discrepancies"
    );

    // Verify portfolio-core get_latest_units on this ledger returns 195 units (stamp duty balance 0 does not wipe it out)
    let core_txs: Vec<_> = txs_2
        .iter()
        .map(|t| t.to_core_transaction().unwrap())
        .collect();
    let units = portfolio_core::holdings::get_latest_units(&core_txs);
    assert_eq!(
        units.to_decimal(),
        rust_decimal::Decimal::from_str("195.0").unwrap()
    );
}

#[tokio::test]
async fn test_cas_upload_clears_prior_manual_close_and_reconciles() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("reconcile.investor@example.com", "pwd");

    // 1. Initial CAS upload with 100 units
    let cas_json = serde_json::json!({
        "investor_info": { "name": "Reconcile Investor", "pan": "CQJPS2143F" },
        "folios": [{
            "folio": "FOLIO-RECONCILE-1",
            "amc": "Tata Mutual Fund",
            "pan": "CQJPS2143F",
            "schemes": [{
                "scheme": "Tata ELSS Fund",
                "isin": "INF277K01I52",
                "amfi": "132757",
                "transactions": [
                    { "date": "2024-01-15", "type": "PURCHASE", "amount": 10000.0, "units": 100.0, "nav": 100.0, "balance": 100.0 }
                ]
            }]
        }]
    });

    let mut temp_file = NamedTempFile::new().expect("create temp file");
    temp_file
        .write_all(cas_json.to_string().as_bytes())
        .expect("write test cas json");
    let temp_path = temp_file.path().to_path_buf();

    let job_id = Uuid::new_v4();
    db.create_upload_job(job_id, user.id, &temp_path.to_string_lossy());
    let job_data =
        ProcessPdfUploadJobData::new(user.id, temp_path.to_string_lossy().to_string(), job_id);

    let res = process_pdf_job_with_pool(&job_data, &db, None).await;
    assert!(res.is_ok());

    let profile = db
        .find_profile_by_pan(user.id, "CQJPS2143F")
        .expect("profile exists");
    let portfolio = db
        .find_portfolio_by_profile(user.id, profile.id)
        .expect("portfolio exists");
    let folio = &db.list_folios_by_portfolio(portfolio.id)[0];

    // 2. Simulate manual close of folio (inserts MANUAL_CLOSE redemption)
    let _ = db
        .create_transaction(
            folio.id,
            chrono::NaiveDate::from_ymd_opt(2024, 6, 1).unwrap(),
            "REDEMPTION",
            rust_decimal::Decimal::new(-10000, 0),
            rust_decimal::Decimal::new(-100, 0),
            rust_decimal::Decimal::new(100, 0),
            rust_decimal::Decimal::ZERO,
            Some(&format!("MANUAL_CLOSE-{}-12345", folio.id)),
        )
        .await;

    // Verify folio is closed
    let txs_closed = db.list_by_folio(folio.id).await.unwrap();
    let core_closed: Vec<_> = txs_closed
        .iter()
        .map(|t| t.to_core_transaction().unwrap())
        .collect();
    assert_eq!(
        portfolio_core::holdings::get_latest_units(&core_closed),
        portfolio_core::types::Units::ZERO
    );

    // 3. User uploads fresh CAS statement confirming position is still active
    let mut temp_file_reupload = NamedTempFile::new().expect("create temp file");
    temp_file_reupload
        .write_all(cas_json.to_string().as_bytes())
        .expect("write test cas json");
    let temp_path_reupload = temp_file_reupload.path().to_path_buf();

    let job_id_reupload = Uuid::new_v4();
    db.create_upload_job(
        job_id_reupload,
        user.id,
        &temp_path_reupload.to_string_lossy(),
    );
    let job_data_reupload = ProcessPdfUploadJobData::new(
        user.id,
        temp_path_reupload.to_string_lossy().to_string(),
        job_id_reupload,
    );

    let res_reupload = process_pdf_job_with_pool(&job_data_reupload, &db, None).await;
    assert!(res_reupload.is_ok());

    // Verify reconciliation: MANUAL_CLOSE was removed and position restored to 100 units
    let txs_reconciled = db.list_by_folio(folio.id).await.unwrap();
    let core_reconciled: Vec<_> = txs_reconciled
        .iter()
        .map(|t| t.to_core_transaction().unwrap())
        .collect();
    assert_eq!(
        portfolio_core::holdings::get_latest_units(&core_reconciled).to_decimal(),
        rust_decimal::Decimal::new(100, 0)
    );
}

#[tokio::test]
async fn test_cas_upload_purges_and_reconstructs_history() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("history_purge_test@example.com", "pwd");

    // 1. First upload with 1 transaction
    let cas_json_1 = serde_json::json!({
        "investor_info": { "name": "History Investor", "pan": "ABCDE1234F" },
        "folios": [{
            "folio": "HIST-1",
            "amc": "DSP Mutual Fund",
            "pan": "ABCDE1234F",
            "schemes": [{
                "scheme": "DSP Small Cap Fund",
                "isin": "INF740K01022",
                "amfi": "103196",
                "transactions": [
                    { "date": "2024-01-15", "type": "PURCHASE", "amount": 10000.0, "units": 100.0, "nav": 100.0, "balance": 100.0 }
                ]
            }]
        }]
    });

    let mut temp_file_1 = NamedTempFile::new().expect("create temp file");
    temp_file_1
        .write_all(cas_json_1.to_string().as_bytes())
        .expect("write test cas json");
    let temp_path_1 = temp_file_1.path().to_path_buf();

    let job_id_1 = Uuid::new_v4();
    db.create_upload_job(job_id_1, user.id, &temp_path_1.to_string_lossy());
    let job_data_1 =
        ProcessPdfUploadJobData::new(user.id, temp_path_1.to_string_lossy().to_string(), job_id_1);

    let res1 = process_pdf_job_with_pool(&job_data_1, &db, None).await;
    assert!(res1.is_ok());

    let profile = db
        .find_profile_by_pan(user.id, "ABCDE1234F")
        .expect("profile exists");
    let portfolio = db
        .find_portfolio_by_profile(user.id, profile.id)
        .expect("portfolio exists");

    let history_1 = db.list_historical_valuations(portfolio.id);
    assert!(
        !history_1.is_empty(),
        "History checkpoints must be generated on first upload"
    );

    // 2. Second upload: add a second transaction
    let cas_json_2 = serde_json::json!({
        "investor_info": { "name": "History Investor", "pan": "ABCDE1234F" },
        "folios": [{
            "folio": "HIST-1",
            "amc": "DSP Mutual Fund",
            "pan": "ABCDE1234F",
            "schemes": [{
                "scheme": "DSP Small Cap Fund",
                "isin": "INF740K01022",
                "amfi": "103196",
                "transactions": [
                    { "date": "2024-01-15", "type": "PURCHASE", "amount": 10000.0, "units": 100.0, "nav": 100.0, "balance": 100.0 },
                    { "date": "2024-02-15", "type": "PURCHASE_SIP", "amount": 5000.0, "units": 50.0, "nav": 100.0, "balance": 150.0 }
                ]
            }]
        }]
    });

    let mut temp_file_2 = NamedTempFile::new().expect("create temp file");
    temp_file_2
        .write_all(cas_json_2.to_string().as_bytes())
        .expect("write test cas json");
    let temp_path_2 = temp_file_2.path().to_path_buf();

    let job_id_2 = Uuid::new_v4();
    db.create_upload_job(job_id_2, user.id, &temp_path_2.to_string_lossy());
    let job_data_2 =
        ProcessPdfUploadJobData::new(user.id, temp_path_2.to_string_lossy().to_string(), job_id_2);

    let res2 = process_pdf_job_with_pool(&job_data_2, &db, None).await;
    assert!(res2.is_ok());

    let history_2 = db.list_historical_valuations(portfolio.id);
    // On second upload, history was purged and reconstructed from the full statement.
    // Checkpoints: 2024-01-15, 2024-02-15, and today's valuation point.
    assert!(
        history_2
            .iter()
            .any(|h| h.date == chrono::NaiveDate::from_ymd_opt(2024, 2, 15).unwrap()),
        "Must contain reconstructed valuation point for 2024-02-15"
    );
    assert_eq!(
        history_2
            .iter()
            .filter(|h| h.date == chrono::NaiveDate::from_ymd_opt(2024, 1, 15).unwrap())
            .count(),
        1,
        "Must not accumulate duplicate history checkpoints for 2024-01-15"
    );
}

#[tokio::test]
async fn test_cas_upload_cleans_legacy_duplicates_and_restores_accurate_xirr() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("xirr_repair_test@example.com", "pwd");

    // 1. Initial authoritative CAS statement:
    // Purchase: 2021-01-01: ₹1,00,000, 1000 units @ NAV 100, balance 1000
    // Partial Redemption: 2023-01-01: ₹60,000, 500 units @ NAV 120, balance 500
    let cas_json = serde_json::json!({
        "investor_info": { "name": "Arjun Mehta", "pan": "ABCDE1234F" },
        "folios": [{
            "folio": "FOLIO-XIRR-1",
            "amc": "Parag Parikh Mutual Fund",
            "pan": "ABCDE1234F",
            "schemes": [{
                "scheme": "Parag Parikh Flexi Cap Fund",
                "isin": "INF879O01018",
                "amfi": "122639",
                "transactions": [
                    { "date": "2021-01-01", "type": "PURCHASE", "amount": 100000.0, "units": 1000.0, "nav": 100.0, "balance": 1000.0 },
                    { "date": "2023-01-01", "type": "REDEMPTION", "amount": 60000.0, "units": 500.0, "nav": 120.0, "balance": 500.0 }
                ]
            }]
        }]
    });

    let mut temp_file_1 = NamedTempFile::new().expect("create temp file");
    temp_file_1
        .write_all(cas_json.to_string().as_bytes())
        .expect("write test cas json");
    let temp_path_1 = temp_file_1.path().to_path_buf();

    let job_id_1 = Uuid::new_v4();
    db.create_upload_job(job_id_1, user.id, &temp_path_1.to_string_lossy());
    let job_data_1 =
        ProcessPdfUploadJobData::new(user.id, temp_path_1.to_string_lossy().to_string(), job_id_1);

    let res1 = process_pdf_job_with_pool(&job_data_1, &db, None).await;
    assert!(res1.is_ok());

    let profile = db
        .find_profile_by_pan(user.id, "ABCDE1234F")
        .expect("profile exists");
    let portfolio = db
        .find_portfolio_by_profile(user.id, profile.id)
        .expect("portfolio exists");
    let folios = db.list_folios_by_portfolio(portfolio.id);
    assert_eq!(folios.len(), 1);
    let folio = &folios[0];

    // 2. Simulate dirty NAS state: an external/legacy process inserted a duplicate redemption record
    // with different externalId (e.g. from negative-amount format before b5b7bba)
    let dirty_ext_id = format!(
        "{}-{}-legacy-duplicate-redemption",
        portfolio.id, folio.number
    );
    db.create_transaction(
        folio.id,
        NaiveDate::from_ymd_opt(2023, 1, 1).unwrap(),
        "REDEMPTION",
        dec("60000.0"),
        dec("500.0"),
        dec("120.0"),
        dec("500.0"),
        Some(&dirty_ext_id),
    )
    .await
    .expect("create duplicate tx");

    let dirty_txs = db.list_by_folio(folio.id).await.unwrap();
    assert_eq!(
        dirty_txs.len(),
        3,
        "Database is now in corrupted state with 3 transactions (1 purchase, 2 duplicate redemptions)"
    );

    // Compute metrics on dirty state to verify XIRR is distorted
    let dirty_core: Vec<_> = dirty_txs
        .iter()
        .map(|t| t.to_core_transaction().unwrap())
        .collect();
    let as_of_date = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
    let perf_options =
        portfolio_core::performance::PerformanceOptions::new().with_as_of_date(as_of_date);
    let dirty_metrics = portfolio_core::performance::get_metrics(
        &dirty_core,
        portfolio_core::types::Nav::new(dec("150.0")),
        Some(perf_options.clone()),
    );
    let dirty_xirr = dirty_metrics.xirr.expect("xirr computed");
    // Duplicate redemption inflates XIRR significantly above 25%
    assert!(
        dirty_xirr > dec("0.25"),
        "Dirty ledger with duplicate redemption artificially inflates XIRR: {dirty_xirr}"
    );

    // 3. User re-uploads the authoritative CAS statement on the dirty NAS database without manual purging.
    let mut temp_file_2 = NamedTempFile::new().expect("create temp file");
    temp_file_2
        .write_all(cas_json.to_string().as_bytes())
        .expect("write test cas json");
    let temp_path_2 = temp_file_2.path().to_path_buf();

    let job_id_2 = Uuid::new_v4();
    db.create_upload_job(job_id_2, user.id, &temp_path_2.to_string_lossy());
    let job_data_2 =
        ProcessPdfUploadJobData::new(user.id, temp_path_2.to_string_lossy().to_string(), job_id_2);

    let res2 = process_pdf_job_with_pool(&job_data_2, &db, None).await;
    assert!(res2.is_ok(), "CAS upload processing must succeed");

    // 4. Assert clean-slate reconstruction: the touched folio transactions were purged and reconstructed.
    let clean_txs = db.list_by_folio(folio.id).await.unwrap();
    assert_eq!(
        clean_txs.len(),
        2,
        "Re-uploading CAS must clean-slate reconstruct the folio ledger, purging the duplicate redemption"
    );

    let clean_core: Vec<_> = clean_txs
        .iter()
        .map(|t| t.to_core_transaction().unwrap())
        .collect();
    let clean_units = portfolio_core::holdings::get_latest_units(&clean_core);
    assert_eq!(
        clean_units.to_decimal(),
        dec("500.0"),
        "Remaining units must accurately be 500"
    );

    let clean_metrics = portfolio_core::performance::get_metrics(
        &clean_core,
        portfolio_core::types::Nav::new(dec("150.0")),
        Some(perf_options),
    );
    let clean_xirr = clean_metrics.xirr.expect("clean xirr computed");
    // With 100k outflow at 2021-01-01, 60k inflow at 2023-01-01, 75k terminal at 2024-01-01:
    // Net gain is 35k on 100k over 3 years => annualized return is ~11.5%
    assert!(
        clean_xirr > dec("0.10") && clean_xirr < dec("0.13"),
        "Clean ledger must produce accurate ~11.5% XIRR without distortion, actual: {clean_xirr}"
    );
}

#[tokio::test]
async fn test_cas_upload_preserves_legitimate_same_day_sips_with_distinct_balances() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("same_day_sip@example.com", "pwd");

    // An investor has two legitimate ₹5,000 SIPs executed on the exact same date with advancing running balances
    let cas_json = serde_json::json!({
        "investor_info": { "name": "Priya Nair", "pan": "ABCDE1234F" },
        "folios": [{
            "folio": "SIP-SAME-DAY",
            "amc": "HDFC Mutual Fund",
            "pan": "ABCDE1234F",
            "schemes": [{
                "scheme": "HDFC Top 100 Fund",
                "isin": "INF179K01BE2",
                "amfi": "100033",
                "transactions": [
                    { "date": "2024-03-01", "type": "PURCHASE_SIP", "amount": 5000.0, "units": 50.0, "nav": 100.0, "balance": 50.0 },
                    { "date": "2024-03-01", "type": "PURCHASE_SIP", "amount": 5000.0, "units": 50.0, "nav": 100.0, "balance": 100.0 }
                ]
            }]
        }]
    });

    let mut temp_file = NamedTempFile::new().expect("create temp file");
    temp_file
        .write_all(cas_json.to_string().as_bytes())
        .expect("write test cas json");
    let temp_path = temp_file.path().to_path_buf();

    let job_id = Uuid::new_v4();
    db.create_upload_job(job_id, user.id, &temp_path.to_string_lossy());
    let job_data =
        ProcessPdfUploadJobData::new(user.id, temp_path.to_string_lossy().to_string(), job_id);

    let res = process_pdf_job_with_pool(&job_data, &db, None).await;
    assert!(res.is_ok(), "CAS upload must succeed");

    let profile = db
        .find_profile_by_pan(user.id, "ABCDE1234F")
        .expect("profile exists");
    let portfolio = db
        .find_portfolio_by_profile(user.id, profile.id)
        .expect("portfolio exists");
    let folios = db.list_folios_by_portfolio(portfolio.id);
    assert_eq!(folios.len(), 1);

    let txs = db.list_by_folio(folios[0].id).await.unwrap();
    assert_eq!(
        txs.len(),
        2,
        "Both legitimate same-day SIPs with distinct balances must be preserved"
    );

    let core_txs: Vec<_> = txs
        .iter()
        .map(|t| t.to_core_transaction().unwrap())
        .collect();
    let units = portfolio_core::holdings::get_latest_units(&core_txs);
    assert_eq!(
        units.to_decimal(),
        dec("100.0"),
        "Total active units from both SIPs must be 100"
    );
}

#[test]
fn test_cas_tx_type_normalization_edge_cases() {
    use portfolio_core::parser::normalize_cas_tx_type;
    assert_eq!(normalize_cas_tx_type("SIP REVERSAL"), "REVERSAL");
    assert_eq!(normalize_cas_tx_type("SWP"), "SWP");
    assert_eq!(normalize_cas_tx_type("STP IN"), "STP_IN");
    assert_eq!(normalize_cas_tx_type("STP"), "OTHER");
    assert_eq!(normalize_cas_tx_type("BONUS"), "BONUS");
    assert_eq!(
        normalize_cas_tx_type("Purchase - Reinvest"),
        "DIVIDEND_REINVEST"
    );
}

#[test]
fn test_validate_file_path_rejects_etc_uploads_traversal() {
    let err = validate_file_path("/etc/uploads/passwd").unwrap_err();
    assert!(
        matches!(err, WorkerError::ValidationError(_)),
        "Expected ValidationError for /etc/uploads/passwd, got {err:?}"
    );
}

#[tokio::test]
async fn test_cas_upload_idempotent_across_folio_format_perturbations() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("idempotency_test@example.com", "pwd");

    // Upload 1: CAMS format with '/ 0' check digit and spaces
    let cas_json_1 = serde_json::json!({
        "investor_info": { "name": "Aarav Sharma", "pan": "ALPAC1001A" },
        "folios": [{
            "folio": "577329058171 / 0",
            "amc": "UTI Mutual Fund",
            "pan": "ALPAC1001A",
            "schemes": [{
                "scheme": "UTI Nifty 50 Index Fund Direct Growth",
                "isin": "INF789FB1X41",
                "transactions": [
                    { "date": "2024-01-15", "type": "PURCHASE", "amount": 10000.0, "units": 100.0, "nav": 100.0, "balance": 100.0 }
                ]
            }]
        }]
    });

    let mut temp_file_1 = NamedTempFile::new().expect("create temp file");
    temp_file_1
        .write_all(cas_json_1.to_string().as_bytes())
        .expect("write test cas json");
    let temp_path_1 = temp_file_1.path().to_path_buf();

    let job_id_1 = Uuid::new_v4();
    db.create_upload_job(job_id_1, user.id, &temp_path_1.to_string_lossy());
    let job_data_1 =
        ProcessPdfUploadJobData::new(user.id, temp_path_1.to_string_lossy().to_string(), job_id_1);

    let res1 = process_pdf_job_with_pool(&job_data_1, &db, None).await;
    assert!(res1.is_ok(), "First upload must succeed");

    let profile = db
        .find_profile_by_pan(user.id, "ALPAC1001A")
        .expect("profile exists");
    let portfolio = db
        .find_portfolio_by_profile(user.id, profile.id)
        .expect("portfolio exists");
    let folios_1 = db.list_folios_by_portfolio(portfolio.id);
    assert_eq!(
        folios_1.len(),
        1,
        "Exactly 1 folio must exist after upload 1"
    );

    // Upload 2: Same fund, but folio format is KFintech/MFCentral style ("577329058171" without / 0)
    // with 1 incremental SIP transaction
    let cas_json_2 = serde_json::json!({
        "investor_info": { "name": "Aarav Sharma", "pan": "ALPAC1001A" },
        "folios": [{
            "folio": "577329058171",
            "amc": "UTI Mutual Fund",
            "pan": "ALPAC1001A",
            "schemes": [{
                "scheme": "UTI Nifty 50 Index Fund Direct Growth",
                "isin": "INF789FB1X41",
                "transactions": [
                    { "date": "2024-01-15", "type": "PURCHASE", "amount": 10000.0, "units": 100.0, "nav": 100.0, "balance": 100.0 },
                    { "date": "2024-02-15", "type": "PURCHASE_SIP", "amount": 5000.0, "units": 50.0, "nav": 100.0, "balance": 150.0 }
                ]
            }]
        }]
    });

    let mut temp_file_2 = NamedTempFile::new().expect("create temp file");
    temp_file_2
        .write_all(cas_json_2.to_string().as_bytes())
        .expect("write test cas json");
    let temp_path_2 = temp_file_2.path().to_path_buf();

    let job_id_2 = Uuid::new_v4();
    db.create_upload_job(job_id_2, user.id, &temp_path_2.to_string_lossy());
    let job_data_2 =
        ProcessPdfUploadJobData::new(user.id, temp_path_2.to_string_lossy().to_string(), job_id_2);

    let res2 = process_pdf_job_with_pool(&job_data_2, &db, None).await;
    assert!(res2.is_ok(), "Second upload must succeed");

    let folios_2 = db.list_folios_by_portfolio(portfolio.id);
    assert_eq!(
        folios_2.len(),
        1,
        "Exactly 1 folio must exist after re-upload - NO duplicate folio must be created"
    );

    let txs = db.list_by_folio(folios_2[0].id).await.unwrap();
    assert_eq!(
        txs.len(),
        2,
        "Total transactions must be 2 (original purchase + new SIP), no duplicates"
    );

    let core_txs: Vec<_> = txs
        .iter()
        .map(|t| t.to_core_transaction().unwrap())
        .collect();
    let units = portfolio_core::holdings::get_latest_units(&core_txs);
    assert_eq!(
        units.to_decimal(),
        dec("150.0"),
        "Total active units must equal 150.0 after incremental upload"
    );
}

#[tokio::test]
async fn test_cas_upload_succeeds_when_pan_in_folios_not_investor_info() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("aarav.pan@example.com", "hashed_secret");
    let job_id = Uuid::new_v4();

    let mut temp_file = NamedTempFile::new().expect("Failed to create temp file");

    // Standard real-world statement (e.g. KFintech/CAMS) where investor_info only has name/email/address/mobile,
    // and PAN is present on the folios:
    let cas_json = r#"{
        "investor_info": {
            "name": "Aarav Sharma",
            "email": "aarav.sharma@example.com",
            "address": "123 Main St",
            "mobile": "9876543210"
        },
        "folios": [
            {
                "folio": "91049704502",
                "amc": "Axis Mutual Fund",
                "PAN": "ABCDE1234F",
                "schemes": [
                    {
                        "scheme": "Axis Focused Fund Direct Growth",
                        "isin": "INF209K01165",
                        "close": 100.0,
                        "valuation": { "nav": 50.0, "cost": 5000.0 },
                        "transactions": [
                            {
                                "date": "2024-01-15",
                                "type": "PURCHASE",
                                "units": 100.0,
                                "amount": 5000.0,
                                "nav": 50.0,
                                "balance": 100.0
                            }
                        ]
                    }
                ]
            }
        ]
    }"#;

    temp_file
        .write_all(cas_json.as_bytes())
        .expect("write test cas json");
    let temp_path = temp_file.path().to_path_buf();

    db.create_upload_job(job_id, user.id, &temp_path.to_string_lossy());
    let job_data =
        ProcessPdfUploadJobData::new(user.id, temp_path.to_string_lossy().to_string(), job_id);

    let res = process_pdf_job_with_pool(&job_data, &db, None).await;
    assert!(
        res.is_ok(),
        "Upload must succeed by resolving investor PAN from folios"
    );

    let profile = db
        .find_profile_by_pan(user.id, "ABCDE1234F")
        .expect("Managed profile for ABCDE1234F must be created");
    assert_eq!(profile.pan, "ABCDE1234F");
}

#[tokio::test]
async fn test_cas_upload_succeeds_when_pan_only_in_schemes() {
    let db = InMemoryDatabase::new();
    let user = db.create_user("aarav.schemepan@example.com", "hashed_secret");
    let job_id = Uuid::new_v4();

    let mut temp_file = NamedTempFile::new().expect("Failed to create temp file");

    let cas_json = r#"{
        "investor_info": {
            "name": "Aarav Sharma"
        },
        "folios": [
            {
                "folio": "91049704502",
                "amc": "Axis Mutual Fund",
                "schemes": [
                    {
                        "scheme": "Axis Focused Fund Direct Growth",
                        "isin": "INF209K01165",
                        "pan": "ABCDE1234F",
                        "transactions": [
                            {
                                "date": "2024-01-15",
                                "type": "PURCHASE",
                                "units": 100.0,
                                "amount": 5000.0,
                                "nav": 50.0,
                                "balance": 100.0
                            }
                        ]
                    }
                ]
            }
        ]
    }"#;

    temp_file
        .write_all(cas_json.as_bytes())
        .expect("write test cas json");
    let temp_path = temp_file.path().to_path_buf();

    db.create_upload_job(job_id, user.id, &temp_path.to_string_lossy());
    let job_data =
        ProcessPdfUploadJobData::new(user.id, temp_path.to_string_lossy().to_string(), job_id);

    let res = process_pdf_job_with_pool(&job_data, &db, None).await;
    assert!(
        res.is_ok(),
        "Upload must succeed by resolving investor PAN from schemes"
    );

    let profile = db
        .find_profile_by_pan(user.id, "ABCDE1234F")
        .expect("Managed profile for ABCDE1234F must be created");
    assert_eq!(profile.pan, "ABCDE1234F");
}
