//! Performance and Returns Calculation CLI commands.
//!
//! Provides high-precision XIRR root-finding ($10^{-6}$ tolerance),
//! absolute return, and CAGR calculations.

use std::fs;
use std::path::Path;
use std::str::FromStr;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use portfolio_core::performance::metrics::{calculate_absolute_return, calculate_cagr};
use portfolio_core::performance::xirr::{CashFlow, calculate_xirr};
use portfolio_core::types::Money;

use crate::security::validate_safe_input_path;

#[derive(Debug, Serialize, Deserialize)]
pub struct FlowInput {
    pub date: String,
    pub amount: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct XirrOutput {
    pub xirr_decimal: String,
    pub xirr_percentage: String,
    pub flows_count: usize,
    pub convergence: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MetricsOutput {
    pub invested: String,
    pub current: String,
    pub absolute_return_pct: String,
    pub cagr_pct: Option<String>,
    pub duration_days: Option<i64>,
}

pub fn handle_calc_xirr(
    flows_arg: &str,
    _as_of: Option<&str>,
    json: bool,
) -> Result<i32, Box<dyn std::error::Error>> {
    let content = if Path::new(flows_arg).exists() {
        let safe_path = validate_safe_input_path(Path::new(flows_arg))?;
        fs::read_to_string(safe_path)?
    } else {
        flows_arg.to_string()
    };

    let raw_flows: Vec<FlowInput> = serde_json::from_str(&content)?;
    let mut flows: Vec<CashFlow> = Vec::with_capacity(raw_flows.len());

    for rf in &raw_flows {
        let date = NaiveDate::from_str(&rf.date)?;
        let amount = Decimal::from_str(&rf.amount)?;
        flows.push(CashFlow::new(date, amount));
    }

    match calculate_xirr(&flows) {
        Ok(rate) => {
            let pct = (rate * Decimal::from(100)).round_dp(4);
            let output = XirrOutput {
                xirr_decimal: rate.to_string(),
                xirr_percentage: format!("{pct}%"),
                flows_count: flows.len(),
                convergence: "CONVERGED_WITHIN_TOLERANCE".to_string(),
            };

            if json {
                println!("{}", serde_json::to_string_pretty(&output)?);
            } else {
                println!("=== XIRR Root-Finding Telemetry ===");
                println!("Annualized XIRR: {}", output.xirr_percentage);
                println!("Precision (Decimal): {}", output.xirr_decimal);
                println!("Cash Flows Analyzed: {}", output.flows_count);
                println!("Solver Status: {}", output.convergence);
            }
            Ok(0)
        }
        Err(err) => {
            eprintln!("XIRR calculation error: {err}");
            Ok(1)
        }
    }
}

pub fn handle_calc_metrics(
    invested_str: &str,
    current_str: &str,
    days_opt: Option<i64>,
    json: bool,
) -> Result<i32, Box<dyn std::error::Error>> {
    let invested_dec = Decimal::from_str(invested_str)?;
    let current_dec = Decimal::from_str(current_str)?;

    let invested = Money::new(invested_dec);
    let current = Money::new(current_dec);

    let abs_return = calculate_absolute_return(invested, current);
    let abs_pct = (abs_return * Decimal::from(100)).round_dp(2);

    let cagr_str = if let Some(days) = days_opt {
        let start_date = NaiveDate::from_ymd_opt(2023, 1, 1).unwrap_or_default();
        let end_date = start_date + chrono::Duration::days(days);
        calculate_cagr(invested, current, start_date, end_date)
            .ok()
            .map(|c| format!("{}%", (c * Decimal::from(100)).round_dp(2)))
    } else {
        None
    };

    let output = MetricsOutput {
        invested: invested.to_string(),
        current: current.to_string(),
        absolute_return_pct: format!("{abs_pct}%"),
        cagr_pct: cagr_str,
        duration_days: days_opt,
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!("=== Portfolio Performance Metrics ===");
        println!("Invested Capital: ₹{}", output.invested);
        println!("Current Valuation: ₹{}", output.current);
        println!("Absolute Return: {}", output.absolute_return_pct);
        if let Some(cagr) = &output.cagr_pct {
            println!("CAGR: {}", cagr);
        }
    }

    Ok(0)
}
