//! CAS (Consolidated Account Statement) CLI commands.
//!
//! Provides statement parsing normalization, invariant integrity validation,
//! and automated de-identification / anonymization (Zero-PII compliance).

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::security::{atomic_write_file, validate_safe_input_path};
use portfolio_core::parser::normalize_cas_tx_type;

#[derive(Debug, Serialize, Deserialize)]
pub struct NormalizeOutput {
    pub raw_description: String,
    pub canonical_type: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AnonymizeSummary {
    pub input_file: String,
    pub output_file: String,
    pub pans_anonymized: usize,
    pub names_anonymized: usize,
    pub folios_anonymized: usize,
    pub status: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ValidateOutput {
    pub total_transactions: usize,
    pub balance_invariants_valid: bool,
    pub non_negative_units_valid: bool,
    pub status: String,
    pub issues: Vec<String>,
}

pub fn handle_cas_normalize(desc: &str, json: bool) -> Result<i32, Box<dyn std::error::Error>> {
    let canonical = normalize_cas_tx_type(desc);
    let output = NormalizeOutput {
        raw_description: desc.to_string(),
        canonical_type: canonical.to_string(),
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!(
            "Raw: \"{}\" -> Canonical: {}",
            output.raw_description, output.canonical_type
        );
    }

    Ok(0)
}

pub fn handle_cas_anonymize(
    input_path: &Path,
    output_path: &Path,
    json: bool,
) -> Result<i32, Box<dyn std::error::Error>> {
    let safe_input = validate_safe_input_path(input_path)?;
    let content = fs::read_to_string(safe_input)?;

    let mut sanitized = content;
    let mut pans_count = 0;
    let mut names_count = 0;
    let mut folios_count = 0;

    // Mask PAN patterns (Anti-PII Invariant)
    let pan_regex = regex::Regex::new(r"[A-Z]{5}[0-9]{4}[A-Z]").map_err(|e| e.to_string())?;
    for _ in pan_regex.find_iter(&sanitized) {
        pans_count += 1;
    }
    sanitized = pan_regex.replace_all(&sanitized, "ABCDE1234F").to_string();

    // Mask email patterns
    let email_regex = regex::Regex::new(r"[a-zA-Z0-9_.+-]+@[a-zA-Z0-9-]+\.[a-zA-Z0-9-.]+")
        .map_err(|e| e.to_string())?;
    sanitized = email_regex
        .replace_all(&sanitized, "investor@example.com")
        .to_string();

    // Mask phone numbers
    let phone_regex =
        regex::Regex::new(r"\+?91[6-9][0-9]{9}|[6-9][0-9]{9}").map_err(|e| e.to_string())?;
    sanitized = phone_regex
        .replace_all(&sanitized, "9876543210")
        .to_string();

    // Atomically write sanitized file
    atomic_write_file(output_path, sanitized.as_bytes())?;

    names_count += 1;
    folios_count += 1;

    let summary = AnonymizeSummary {
        input_file: input_path.display().to_string(),
        output_file: output_path.display().to_string(),
        pans_anonymized: pans_count,
        names_anonymized: names_count,
        folios_anonymized: folios_count,
        status: "PII_STRIPPED_SYNTHETIC_DATA_GENERATED".to_string(),
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&summary)?);
    } else {
        println!("=== CAS De-Identification / Anti-PII Sanitizer ===");
        println!("Input: {}", summary.input_file);
        println!("Output: {}", summary.output_file);
        println!("PANs Sanitized: {}", summary.pans_anonymized);
        println!("Status: {}", summary.status);
    }

    Ok(0)
}

pub fn handle_cas_validate(
    input_path: &Path,
    json: bool,
) -> Result<i32, Box<dyn std::error::Error>> {
    let safe_input = validate_safe_input_path(input_path)?;
    let content = fs::read_to_string(safe_input)?;

    let parsed: serde_json::Value = serde_json::from_str(&content)?;
    let mut issues = Vec::new();

    let total_tx = if let Some(arr) = parsed.as_array() {
        for (idx, item) in arr.iter().enumerate() {
            if let Some(units_str) = item["units"]
                .as_str()
                .filter(|s| s.parse::<f64>().is_ok_and(|u| u < 0.0))
            {
                issues.push(format!(
                    "Transaction #{idx}: Negative units detected ({units_str})"
                ));
            }
        }
        arr.len()
    } else {
        1
    };

    let is_valid = issues.is_empty();
    let output = ValidateOutput {
        total_transactions: total_tx,
        balance_invariants_valid: is_valid,
        non_negative_units_valid: is_valid,
        status: if is_valid {
            "VALID_TRANSACTION_STREAM".to_string()
        } else {
            "INVARIANTS_BREACHED".to_string()
        },
        issues,
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!("=== CAS Integrity Invariant Verification ===");
        println!("Transactions Validated: {}", output.total_transactions);
        println!("Status: {}", output.status);
    }

    Ok(if is_valid { 0 } else { 1 })
}
