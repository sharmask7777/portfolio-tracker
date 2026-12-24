//! CLI entry point for `formal-logic-gate`.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, ValueEnum};
use formal_logic_gate::{DEFAULT_EXCLUDED_GENERATED, scan_workspace};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OutputFormat {
    Json,
}

#[derive(Debug, Parser)]
#[command(
    name = "formal-logic-gate",
    about = "AST normalizer and SHA-256 fingerprinter for pure-domain Rust logic"
)]
struct Cli {
    /// Repository root directory containing `backend-rs/`.
    #[arg(long, default_value = ".")]
    root: PathBuf,

    /// Output format written to stdout.
    #[arg(long, value_enum, default_value_t = OutputFormat::Json)]
    output: OutputFormat,

    /// Relative paths of generated files to exclude (defaults to built-in generated list).
    #[arg(long = "exclude")]
    exclude: Vec<String>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let excluded: Vec<String> = if cli.exclude.is_empty() {
        DEFAULT_EXCLUDED_GENERATED
            .iter()
            .map(|path| (*path).to_string())
            .collect()
    } else {
        cli.exclude
    };

    let report = match scan_workspace(&cli.root, &excluded) {
        Ok(report) => report,
        Err(err) => {
            eprintln!("formal-logic-gate error: {err}");
            return ExitCode::FAILURE;
        }
    };

    let rendered = match cli.output {
        OutputFormat::Json => match serde_json::to_string_pretty(&report) {
            Ok(json) => json,
            Err(err) => {
                eprintln!("formal-logic-gate error: failed to serialize report: {err}");
                return ExitCode::FAILURE;
            }
        },
    };
    println!("{rendered}");
    ExitCode::SUCCESS
}
