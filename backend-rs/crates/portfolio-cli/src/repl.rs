//! Interactive REPL Shell for Portfolio CLI.
//!
//! Provides an interactive terminal environment for agents and developers
//! to explore tax computations, portfolio metrics, stock overlap, and session planning.

use std::io::{self, BufRead, Write};

pub fn run_repl() -> Result<i32, Box<dyn std::error::Error>> {
    println!("=======================================================");
    println!(
        "  Portfolio Tracker - Interactive Agent REPL (v{})",
        env!("CARGO_PKG_VERSION")
    );
    println!("  Type 'help' for command summary, or 'exit' to quit.");
    println!("=======================================================");

    let stdin = io::stdin();
    let mut handle = stdin.lock();
    let mut json_mode = false;

    loop {
        print!("portfolio{} > ", if json_mode { " [json]" } else { "" });
        io::stdout().flush()?;

        let mut line = String::new();
        if handle.read_line(&mut line)? == 0 {
            break; // EOF
        }

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        match parts.as_slice() {
            ["exit" | "quit" | "q"] => {
                println!("Exiting Portfolio CLI REPL. Goodbye!");
                break;
            }
            ["help"] => {
                println!("Available commands:");
                println!("  tax compute [--golden-vector <id>] [--fy <year>]");
                println!("  tax audit");
                println!("  calc xirr --flows <json_string>");
                println!("  calc metrics --invested <n> --current <n> [--days <d>]");
                println!("  cas normalize --desc <string>");
                println!("  mock list");
                println!("  gate all");
                println!("  json on | json off");
                println!("  exit | quit");
            }
            ["json", "on"] => {
                json_mode = true;
                println!("JSON output mode enabled.");
            }
            ["json", "off"] => {
                json_mode = false;
                println!("Formatted text output mode enabled.");
            }
            ["tax", "audit"] => {
                let _ = crate::tax::handle_audit_vectors(None, json_mode);
            }
            ["mock", "list"] => {
                let _ = crate::mock::handle_mock_list(json_mode);
            }
            ["gate", "all"] => {
                let _ = crate::gate::handle_gate_all(json_mode);
            }
            ["cas", "normalize", desc @ ..] => {
                let raw_desc = desc.join(" ");
                let _ = crate::cas::handle_cas_normalize(&raw_desc, json_mode);
            }
            _ => {
                println!("Unrecognized command: '{trimmed}'. Type 'help' for available commands.");
            }
        }
    }

    Ok(0)
}
