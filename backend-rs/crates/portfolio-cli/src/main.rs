//! Portfolio CLI - Agent-native, deterministic financial and tax calculations.
//!
//! Provides CLI subcommands and REPL for:
//! - Statutory Capital Gains Tax (Section 112A, Budget 2024, grandfathering, harvesting)
//! - Portfolio Performance & Return Analytics (XIRR, CAGR, absolute returns)
//! - Portfolio X-Ray & Multi-Fund Overlap analysis
//! - CAS Statement parsing, validation, and PII anonymization
//! - Synthetic mock portfolio scenarios and invariant tests
//! - Stateful investment planning sessions with atomic file writes and undo/redo
//! - Consolidated repository quality gatekeeper

#![forbid(unsafe_code)]
#![allow(missing_docs)]
#![allow(clippy::pedantic)]

use portfolio_cli::{calc, cas, gate, mock, repl, session, tax, xray};

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(
    name = "portfolio-cli",
    author,
    version,
    about = "Agent-native CLI for deterministic portfolio calculations, statutory tax, and invariants"
)]
struct Cli {
    #[arg(
        long,
        global = true,
        help = "Output response formatted as machine-readable JSON"
    )]
    json: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Tax calculations, Budget 2024 compliance, and grandfathering
    Tax {
        #[command(subcommand)]
        sub: TaxSubcommand,
    },
    /// Returns, XIRR root-finding, and metrics
    Calc {
        #[command(subcommand)]
        sub: CalcSubcommand,
    },
    /// Portfolio X-Ray, stock overlap, and asset allocation
    Xray {
        #[command(subcommand)]
        sub: XraySubcommand,
    },
    /// CAS statement parsing, validation, and PII anonymization
    Cas {
        #[command(subcommand)]
        sub: CasSubcommand,
    },
    /// Synthetic mock portfolio scenarios and invariant tests
    Mock {
        #[command(subcommand)]
        sub: MockSubcommand,
    },
    /// Stateful portfolio planning session with undo/redo and atomic locking
    Session {
        #[command(subcommand)]
        sub: SessionSubcommand,
    },
    /// Consolidated invariant gates and quality checks
    Gate {
        #[command(subcommand)]
        sub: GateSubcommand,
    },
    /// Interactive REPL mode
    Repl,
}

#[derive(Subcommand, Debug)]
enum TaxSubcommand {
    /// Compute capital gains tax liabilities and Schedule CG Table F accruals
    Compute {
        #[arg(long, help = "Path to JSON file containing realized gain lots")]
        lots: Option<PathBuf>,
        #[arg(long, help = "Golden vector ID to test from golden_tax_vectors.json")]
        golden_vector: Option<String>,
        #[arg(
            long,
            default_value = "2024-25",
            help = "Financial Year (e.g. 2024-25)"
        )]
        fy: String,
    },
    /// Section 112A tax-loss and tax harvesting recommendations
    Harvest {
        #[arg(
            long,
            default_value = "125000",
            help = "Section 112A annual exemption limit in INR"
        )]
        threshold: String,
        #[arg(long, help = "Path to holdings JSON")]
        holdings: Option<PathBuf>,
    },
    /// Audit all golden tax vectors against CBDT statutory rules
    AuditVectors {
        #[arg(
            long,
            help = "Path to golden_tax_vectors.json (uses embedded copy if omitted)"
        )]
        file: Option<PathBuf>,
    },
}

#[derive(Subcommand, Debug)]
enum CalcSubcommand {
    /// Calculate exact cash flow XIRR down to 10^-6 precision
    Xirr {
        #[arg(long, help = "Path to cashflows JSON or raw JSON string")]
        flows: String,
        #[arg(long, help = "As-of date in YYYY-MM-DD format")]
        as_of: Option<String>,
    },
    /// Compute absolute returns and CAGR
    Metrics {
        #[arg(long, help = "Invested principal amount in INR")]
        invested: String,
        #[arg(long, help = "Current portfolio market value in INR")]
        current: String,
        #[arg(long, help = "Duration in days")]
        days: Option<i64>,
    },
}

#[derive(Subcommand, Debug)]
enum XraySubcommand {
    /// Compute stock overlap matrix between two funds
    Overlap {
        #[arg(long, help = "Path to Fund A holdings JSON")]
        fund_a: PathBuf,
        #[arg(long, help = "Path to Fund B holdings JSON")]
        fund_b: PathBuf,
    },
    /// Compute normalized asset allocation
    Allocation {
        #[arg(long, help = "Path to portfolio allocation JSON")]
        portfolio: PathBuf,
    },
}

#[derive(Subcommand, Debug)]
enum CasSubcommand {
    /// Normalize raw CAS transaction string to canonical uppercase type
    Normalize {
        #[arg(long, help = "Raw CAS transaction description text")]
        desc: String,
    },
    /// De-identify and strip PII from CAS JSON (Anti-PII mandate)
    Anonymize {
        #[arg(long, help = "Path to source CAS JSON file")]
        input: PathBuf,
        #[arg(long, help = "Path to write anonymized JSON file")]
        output: PathBuf,
    },
    /// Validate transaction units and balance integrity invariants
    Validate {
        #[arg(long, help = "Path to CAS transactions JSON")]
        input: PathBuf,
    },
    /// Parse and validate CAS statement file (PDF or JSON) with investor PAN resolution
    Parse {
        #[arg(long, help = "Path to CAS statement PDF or JSON")]
        file: PathBuf,
        #[arg(long, help = "Password for protected PDF")]
        password: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum MockSubcommand {
    /// List all 10 canonical synthetic portfolios
    List,
    /// Export a synthetic scenario to JSON
    Export {
        #[arg(long, help = "Scenario ID (1 to 10)")]
        scenario: u32,
        #[arg(long, help = "Output JSON path")]
        output: PathBuf,
    },
    /// Verify invariant assertions on synthetic mock scenarios
    Verify {
        #[arg(long, help = "Scenario ID or all if omitted")]
        scenario: Option<u32>,
    },
}

#[derive(Subcommand, Debug)]
enum SessionSubcommand {
    /// Create a new portfolio planning session
    New {
        #[arg(long, help = "Session name")]
        name: String,
        #[arg(long, help = "Session state file path")]
        out: PathBuf,
    },
    /// Add purchase transaction (auto-saves unless --dry-run)
    Buy {
        #[arg(long, help = "Session state file")]
        session: PathBuf,
        #[arg(long, help = "Scheme name or ISIN")]
        scheme: String,
        #[arg(long, help = "Units purchased")]
        units: String,
        #[arg(long, help = "Purchase NAV")]
        nav: String,
        #[arg(long, help = "Transaction date YYYY-MM-DD")]
        date: String,
        #[arg(long, help = "Dry-run without saving changes")]
        dry_run: bool,
    },
    /// Add redemption transaction (auto-saves unless --dry-run)
    Sell {
        #[arg(long, help = "Session state file")]
        session: PathBuf,
        #[arg(long, help = "Scheme name or ISIN")]
        scheme: String,
        #[arg(long, help = "Units redeemed")]
        units: String,
        #[arg(long, help = "Redemption NAV")]
        nav: String,
        #[arg(long, help = "Transaction date YYYY-MM-DD")]
        date: String,
        #[arg(long, help = "Dry-run without saving changes")]
        dry_run: bool,
    },
    /// View current session holdings and state
    Status {
        #[arg(long, help = "Session state file")]
        session: PathBuf,
    },
    /// Undo the last transaction mutation (auto-saves unless --dry-run)
    Undo {
        #[arg(long, help = "Session state file")]
        session: PathBuf,
        #[arg(long, help = "Dry-run without saving changes")]
        dry_run: bool,
    },
    /// Redo the last undone mutation (auto-saves unless --dry-run)
    Redo {
        #[arg(long, help = "Session state file")]
        session: PathBuf,
        #[arg(long, help = "Dry-run without saving changes")]
        dry_run: bool,
    },
}

#[derive(Subcommand, Debug)]
enum GateSubcommand {
    /// Run all invariant gates and certification checks
    All,
    /// Run differential parity test harness
    Parity,
    /// Verify zero real data / Anti-PII compliance
    Pii,
    /// Verify view layers contain zero business logic
    ViewBoundaries,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;

    let res: Result<i32, Box<dyn std::error::Error>> = match cli.command {
        Commands::Tax { sub } => match sub {
            TaxSubcommand::Compute {
                lots,
                golden_vector,
                fy,
            } => tax::handle_tax_compute(lots.as_deref(), golden_vector.as_deref(), &fy, json),
            TaxSubcommand::Harvest {
                threshold,
                holdings,
            } => tax::handle_tax_harvest(&threshold, holdings.as_deref(), json),
            TaxSubcommand::AuditVectors { file } => {
                tax::handle_audit_vectors(file.as_deref(), json)
            }
        },
        Commands::Calc { sub } => match sub {
            CalcSubcommand::Xirr { flows, as_of } => {
                calc::handle_calc_xirr(&flows, as_of.as_deref(), json)
            }
            CalcSubcommand::Metrics {
                invested,
                current,
                days,
            } => calc::handle_calc_metrics(&invested, &current, days, json),
        },
        Commands::Xray { sub } => match sub {
            XraySubcommand::Overlap { fund_a, fund_b } => {
                xray::handle_xray_overlap(&fund_a, &fund_b, json)
            }
            XraySubcommand::Allocation { portfolio } => {
                xray::handle_xray_allocation(&portfolio, json)
            }
        },
        Commands::Cas { sub } => match sub {
            CasSubcommand::Normalize { desc } => cas::handle_cas_normalize(&desc, json),
            CasSubcommand::Anonymize { input, output } => {
                cas::handle_cas_anonymize(&input, &output, json)
            }
            CasSubcommand::Validate { input } => cas::handle_cas_validate(&input, json),
            CasSubcommand::Parse { file, password } => {
                cas::handle_cas_parse(&file, password.as_deref(), json)
            }
        },
        Commands::Mock { sub } => match sub {
            MockSubcommand::List => mock::handle_mock_list(json),
            MockSubcommand::Export { scenario, output } => {
                mock::handle_mock_export(scenario, &output, json)
            }
            MockSubcommand::Verify { scenario } => mock::handle_mock_verify(scenario, json),
        },
        Commands::Session { sub } => match sub {
            SessionSubcommand::New { name, out } => session::handle_session_new(&name, &out, json),
            SessionSubcommand::Buy {
                session,
                scheme,
                units,
                nav,
                date,
                dry_run,
            } => session::handle_session_buy(&session, &scheme, &units, &nav, &date, dry_run, json),
            SessionSubcommand::Sell {
                session,
                scheme,
                units,
                nav,
                date,
                dry_run,
            } => {
                session::handle_session_sell(&session, &scheme, &units, &nav, &date, dry_run, json)
            }
            SessionSubcommand::Status { session } => session::handle_session_status(&session, json),
            SessionSubcommand::Undo { session, dry_run } => {
                session::handle_session_undo(&session, dry_run, json)
            }
            SessionSubcommand::Redo { session, dry_run } => {
                session::handle_session_redo(&session, dry_run, json)
            }
        },
        Commands::Gate { sub } => match sub {
            GateSubcommand::All => gate::handle_gate_all(json),
            GateSubcommand::Parity => gate::handle_gate_parity(json),
            GateSubcommand::Pii => gate::handle_gate_pii(json),
            GateSubcommand::ViewBoundaries => gate::handle_gate_view_boundaries(json),
        },
        Commands::Repl => repl::run_repl(),
    };

    match res {
        Ok(0) => ExitCode::SUCCESS,
        Ok(code) => {
            if !json {
                eprintln!("Command exited with status code: {code}");
            }
            ExitCode::from(code as u8)
        }
        Err(err) => {
            eprintln!("Error executing command: {err}");
            ExitCode::FAILURE
        }
    }
}
