//! Portfolio X-Ray and Overlap CLI commands.
//!
//! Evaluates mutual fund stock overlap, look-through concentration,
//! and asset allocation breakdown.

use std::fs;
use std::path::Path;
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use portfolio_core::xray::allocation::AssetAllocationBreakdown;
use portfolio_core::xray::overlap::{FundHolding, calculate_fund_overlap};

use crate::security::validate_safe_input_path;

#[derive(Debug, Serialize, Deserialize)]
pub struct HoldingInput {
    pub name: String,
    pub weight: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct OverlapOutput {
    pub overlap_percentage: String,
    pub fund_a_holdings_count: usize,
    pub fund_b_holdings_count: usize,
    pub common_holdings_count: usize,
    pub common_holdings: Vec<CommonHoldingOutput>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CommonHoldingOutput {
    pub stock: String,
    pub weight_fund_a: String,
    pub weight_fund_b: String,
    pub min_weight: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AllocationOutput {
    pub equity_pct: String,
    pub debt_pct: String,
    pub cash_pct: String,
    pub alternatives_pct: String,
    pub total_pct: String,
}

pub fn handle_xray_overlap(
    fund_a_path: &Path,
    fund_b_path: &Path,
    json: bool,
) -> Result<i32, Box<dyn std::error::Error>> {
    let safe_a = validate_safe_input_path(fund_a_path)?;
    let safe_b = validate_safe_input_path(fund_b_path)?;

    let raw_a: Vec<HoldingInput> = serde_json::from_str(&fs::read_to_string(safe_a)?)?;
    let raw_b: Vec<HoldingInput> = serde_json::from_str(&fs::read_to_string(safe_b)?)?;

    let holdings_a: Vec<FundHolding> = raw_a
        .into_iter()
        .map(|h| FundHolding::new(h.name, Decimal::from_str(&h.weight).unwrap_or_default()))
        .collect();

    let holdings_b: Vec<FundHolding> = raw_b
        .into_iter()
        .map(|h| FundHolding::new(h.name, Decimal::from_str(&h.weight).unwrap_or_default()))
        .collect();

    let result = calculate_fund_overlap("Fund A", &holdings_a, "Fund B", &holdings_b);
    let overlap_pct = (result.overlap_percentage * Decimal::from(100)).round_dp(2);

    let common_outputs = result
        .common_stocks
        .into_iter()
        .map(|c| CommonHoldingOutput {
            stock: c.name,
            weight_fund_a: format!("{}%", (c.weight_a * Decimal::from(100)).round_dp(2)),
            weight_fund_b: format!("{}%", (c.weight_b * Decimal::from(100)).round_dp(2)),
            min_weight: format!(
                "{}%",
                (c.weight_a.min(c.weight_b) * Decimal::from(100)).round_dp(2)
            ),
        })
        .collect::<Vec<_>>();

    let output = OverlapOutput {
        overlap_percentage: format!("{overlap_pct}%"),
        fund_a_holdings_count: holdings_a.len(),
        fund_b_holdings_count: holdings_b.len(),
        common_holdings_count: common_outputs.len(),
        common_holdings: common_outputs,
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!("=== Mutual Fund Overlap Analysis ===");
        println!("Overlap Score: {}", output.overlap_percentage);
        println!("Fund A Holdings: {}", output.fund_a_holdings_count);
        println!("Fund B Holdings: {}", output.fund_b_holdings_count);
        println!("Common Companies: {}", output.common_holdings_count);
    }

    Ok(0)
}

pub fn handle_xray_allocation(
    portfolio_path: &Path,
    json: bool,
) -> Result<i32, Box<dyn std::error::Error>> {
    let safe_path = validate_safe_input_path(portfolio_path)?;
    let content = fs::read_to_string(safe_path)?;

    #[derive(Deserialize)]
    struct RawAllocation {
        equity: String,
        debt: String,
        cash: String,
        alternatives: Option<String>,
    }

    let raw: RawAllocation = serde_json::from_str(&content)?;
    let alloc = AssetAllocationBreakdown::new(
        Decimal::from_str(&raw.equity)?,
        Decimal::from_str(&raw.debt)?,
        Decimal::from_str(&raw.cash)?,
        Decimal::from_str(raw.alternatives.as_deref().unwrap_or("0"))?,
    )
    .normalize();

    let output = AllocationOutput {
        equity_pct: format!("{}%", (alloc.equity * Decimal::from(100)).round_dp(2)),
        debt_pct: format!("{}%", (alloc.debt * Decimal::from(100)).round_dp(2)),
        cash_pct: format!("{}%", (alloc.cash * Decimal::from(100)).round_dp(2)),
        alternatives_pct: format!("{}%", (alloc.alternatives * Decimal::from(100)).round_dp(2)),
        total_pct: format!("{}%", (alloc.total() * Decimal::from(100)).round_dp(2)),
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!("=== Normalized Asset Allocation ===");
        println!("Equity: {}", output.equity_pct);
        println!("Debt: {}", output.debt_pct);
        println!("Cash/Liquid: {}", output.cash_pct);
        println!("Alternatives: {}", output.alternatives_pct);
        println!("Total: {}", output.total_pct);
    }

    Ok(0)
}
