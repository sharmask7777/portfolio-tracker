//! Stateful Portfolio Session & Planning CLI commands.
//!
//! Follows the CLI-Anything state management pattern:
//! - Stateful session file tracking
//! - Atomic crash-safe file writes
//! - Auto-save after one-shot mutations
//! - `--dry-run` flag support to preview mutations safely
//! - Undo / Redo history stack

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::security::{atomic_write_file, validate_safe_input_path};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionTransaction {
    pub id: String,
    pub date: String,
    pub tx_type: String, // "BUY" or "SELL"
    pub scheme: String,
    pub units: String,
    pub nav: String,
    pub amount: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionState {
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    pub transactions: Vec<SessionTransaction>,
    pub undo_stack: Vec<Vec<SessionTransaction>>,
    pub redo_stack: Vec<Vec<SessionTransaction>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SessionHolding {
    pub scheme: String,
    pub total_units: String,
    pub invested_amount: String,
    pub avg_nav: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SessionStatusOutput {
    pub name: String,
    pub total_transactions: usize,
    pub holdings: Vec<SessionHolding>,
    pub can_undo: bool,
    pub can_redo: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MutationResult {
    pub action: String,
    pub status: String,
    pub dry_run: bool,
    pub updated_transactions_count: usize,
    pub scheme: Option<String>,
    pub units: Option<String>,
    pub message: String,
}

fn load_session(path: &Path) -> Result<SessionState, Box<dyn std::error::Error>> {
    let safe_path = validate_safe_input_path(path)?;
    let content = fs::read_to_string(safe_path)?;
    let state: SessionState = serde_json::from_str(&content)?;
    Ok(state)
}

fn save_session(path: &Path, state: &SessionState) -> Result<(), Box<dyn std::error::Error>> {
    let bytes = serde_json::to_vec_pretty(state)?;
    atomic_write_file(path, &bytes)?;
    Ok(())
}

pub fn handle_session_new(
    name: &str,
    out_path: &Path,
    json: bool,
) -> Result<i32, Box<dyn std::error::Error>> {
    let now = chrono::Utc::now().to_rfc3339();
    let state = SessionState {
        name: name.to_string(),
        created_at: now.clone(),
        updated_at: now,
        transactions: Vec::new(),
        undo_stack: Vec::new(),
        redo_stack: Vec::new(),
    };

    save_session(out_path, &state)?;

    if json {
        let res = serde_json::json!({
            "status": "SESSION_CREATED",
            "name": name,
            "path": out_path.display().to_string(),
        });
        println!("{}", serde_json::to_string_pretty(&res)?);
    } else {
        println!(
            "Created new portfolio planning session '{}' at {}",
            name,
            out_path.display()
        );
    }

    Ok(0)
}

pub fn handle_session_buy(
    session_path: &Path,
    scheme: &str,
    units_str: &str,
    nav_str: &str,
    date: &str,
    dry_run: bool,
    json: bool,
) -> Result<i32, Box<dyn std::error::Error>> {
    let mut state = load_session(session_path)?;

    let units = Decimal::from_str(units_str)?;
    let nav = Decimal::from_str(nav_str)?;
    let amount = (units * nav).round_dp(2);

    let new_tx = SessionTransaction {
        id: format!("tx_{}", state.transactions.len() + 1),
        date: date.to_string(),
        tx_type: "BUY".to_string(),
        scheme: scheme.to_string(),
        units: units.to_string(),
        nav: nav.to_string(),
        amount: amount.to_string(),
    };

    if !dry_run {
        state.undo_stack.push(state.transactions.clone());
        state.redo_stack.clear();
        state.transactions.push(new_tx);
        state.updated_at = chrono::Utc::now().to_rfc3339();
        save_session(session_path, &state)?;
    }

    let result = MutationResult {
        action: "BUY".to_string(),
        status: if dry_run {
            "SIMULATION_SUCCESS"
        } else {
            "APPLIED_AND_SAVED"
        }
        .to_string(),
        dry_run,
        updated_transactions_count: if dry_run {
            state.transactions.len() + 1
        } else {
            state.transactions.len()
        },
        scheme: Some(scheme.to_string()),
        units: Some(units.to_string()),
        message: format!("Purchased {units} units of {scheme} at ₹{nav} (₹{amount})"),
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        println!("=== Portfolio Session Mutation [{}] ===", result.action);
        println!("Scheme: {}", scheme);
        println!("Units: {}", units);
        println!("Amount: ₹{}", amount);
        println!("Status: {}", result.status);
    }

    Ok(0)
}

pub fn handle_session_sell(
    session_path: &Path,
    scheme: &str,
    units_str: &str,
    nav_str: &str,
    date: &str,
    dry_run: bool,
    json: bool,
) -> Result<i32, Box<dyn std::error::Error>> {
    let mut state = load_session(session_path)?;

    let units = Decimal::from_str(units_str)?;
    let nav = Decimal::from_str(nav_str)?;
    let amount = (units * nav).round_dp(2);

    let new_tx = SessionTransaction {
        id: format!("tx_{}", state.transactions.len() + 1),
        date: date.to_string(),
        tx_type: "SELL".to_string(),
        scheme: scheme.to_string(),
        units: units.to_string(),
        nav: nav.to_string(),
        amount: amount.to_string(),
    };

    if !dry_run {
        state.undo_stack.push(state.transactions.clone());
        state.redo_stack.clear();
        state.transactions.push(new_tx);
        state.updated_at = chrono::Utc::now().to_rfc3339();
        save_session(session_path, &state)?;
    }

    let result = MutationResult {
        action: "SELL".to_string(),
        status: if dry_run {
            "SIMULATION_SUCCESS"
        } else {
            "APPLIED_AND_SAVED"
        }
        .to_string(),
        dry_run,
        updated_transactions_count: if dry_run {
            state.transactions.len() + 1
        } else {
            state.transactions.len()
        },
        scheme: Some(scheme.to_string()),
        units: Some(units.to_string()),
        message: format!("Redeemed {units} units of {scheme} at ₹{nav} (₹{amount})"),
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        println!("=== Portfolio Session Mutation [{}] ===", result.action);
        println!("Scheme: {}", scheme);
        println!("Units: {}", units);
        println!("Amount: ₹{}", amount);
        println!("Status: {}", result.status);
    }

    Ok(0)
}

pub fn handle_session_status(
    session_path: &Path,
    json: bool,
) -> Result<i32, Box<dyn std::error::Error>> {
    let state = load_session(session_path)?;

    // Aggregate holdings
    let mut holding_map: HashMap<String, (Decimal, Decimal)> = HashMap::new(); // scheme -> (units, invested)

    for tx in &state.transactions {
        let u = Decimal::from_str(&tx.units).unwrap_or_default();
        let a = Decimal::from_str(&tx.amount).unwrap_or_default();
        let entry = holding_map
            .entry(tx.scheme.clone())
            .or_insert((Decimal::ZERO, Decimal::ZERO));

        if tx.tx_type == "BUY" {
            entry.0 += u;
            entry.1 += a;
        } else if tx.tx_type == "SELL" {
            entry.0 -= u;
            entry.1 -= a;
        }
    }

    let mut holdings = Vec::new();
    for (scheme, (units, invested)) in holding_map {
        let avg_nav = if units > Decimal::ZERO {
            (invested / units).round_dp(4).to_string()
        } else {
            "0.0000".to_string()
        };

        holdings.push(SessionHolding {
            scheme,
            total_units: units.to_string(),
            invested_amount: invested.to_string(),
            avg_nav,
        });
    }

    let output = SessionStatusOutput {
        name: state.name,
        total_transactions: state.transactions.len(),
        holdings,
        can_undo: !state.undo_stack.is_empty(),
        can_redo: !state.redo_stack.is_empty(),
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!("=== Portfolio Planning Session: {} ===", output.name);
        println!("Total Transactions: {}", output.total_transactions);
        println!(
            "Can Undo: {} | Can Redo: {}",
            output.can_undo, output.can_redo
        );
        println!("Current Holdings:");
        for h in &output.holdings {
            println!(
                "  - {}: {} units (Invested ₹{}, Avg NAV ₹{})",
                h.scheme, h.total_units, h.invested_amount, h.avg_nav
            );
        }
    }

    Ok(0)
}

pub fn handle_session_undo(
    session_path: &Path,
    dry_run: bool,
    json: bool,
) -> Result<i32, Box<dyn std::error::Error>> {
    let mut state = load_session(session_path)?;

    if let Some(prev) = state.undo_stack.pop() {
        if !dry_run {
            state.redo_stack.push(state.transactions.clone());
            state.transactions = prev;
            state.updated_at = chrono::Utc::now().to_rfc3339();
            save_session(session_path, &state)?;
        }

        let res = MutationResult {
            action: "UNDO".to_string(),
            status: if dry_run {
                "SIMULATION_SUCCESS"
            } else {
                "UNDO_APPLIED_AND_SAVED"
            }
            .to_string(),
            dry_run,
            updated_transactions_count: state.transactions.len(),
            scheme: None,
            units: None,
            message: "Reverted to previous state".to_string(),
        };

        if json {
            println!("{}", serde_json::to_string_pretty(&res)?);
        } else {
            println!(
                "Undid last mutation. Active transactions: {}",
                res.updated_transactions_count
            );
        }
        Ok(0)
    } else {
        if json {
            let res = serde_json::json!({ "error": "Nothing to undo" });
            println!("{}", serde_json::to_string_pretty(&res)?);
        } else {
            println!("Nothing to undo.");
        }
        Ok(1)
    }
}

pub fn handle_session_redo(
    session_path: &Path,
    dry_run: bool,
    json: bool,
) -> Result<i32, Box<dyn std::error::Error>> {
    let mut state = load_session(session_path)?;

    if let Some(next) = state.redo_stack.pop() {
        if !dry_run {
            state.undo_stack.push(state.transactions.clone());
            state.transactions = next;
            state.updated_at = chrono::Utc::now().to_rfc3339();
            save_session(session_path, &state)?;
        }

        let res = MutationResult {
            action: "REDO".to_string(),
            status: if dry_run {
                "SIMULATION_SUCCESS"
            } else {
                "REDO_APPLIED_AND_SAVED"
            }
            .to_string(),
            dry_run,
            updated_transactions_count: state.transactions.len(),
            scheme: None,
            units: None,
            message: "Restored future state".to_string(),
        };

        if json {
            println!("{}", serde_json::to_string_pretty(&res)?);
        } else {
            println!(
                "Redid mutation. Active transactions: {}",
                res.updated_transactions_count
            );
        }
        Ok(0)
    } else {
        if json {
            let res = serde_json::json!({ "error": "Nothing to redo" });
            println!("{}", serde_json::to_string_pretty(&res)?);
        } else {
            println!("Nothing to redo.");
        }
        Ok(1)
    }
}
