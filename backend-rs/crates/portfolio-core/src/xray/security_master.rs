//! Authoritative Security Master and market capitalization classification engine.
//!
//! Provides static reference data for listed Indian and global equities based on
//! SEBI / AMFI market capitalization guidelines:
//! - **Large Cap**: 1st to 100th company by market capitalization.
//! - **Mid Cap**: 101st to 250th company by market capitalization.
//! - **Small Cap**: 251st company onwards.
//! - **Other**: Unclassified, unlisted, or foreign securities outside covered indices.

use portfolio_exact::xray::{CatalogCandidates, resolve_catalog_entry};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Market capitalization categorization tier according to SEBI / AMFI guidelines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename_all = "lowercase")]
pub enum MarketCapTier {
    /// 1st to 100th company by market capitalization.
    Large,
    /// 101st to 250th company by market capitalization.
    Mid,
    /// 251st company onwards.
    Small,
    /// Unclassified, unlisted, overseas, or micro-cap equities.
    Other,
}

impl MarketCapTier {
    /// Returns the lowercase string identifier for the market cap tier.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Large => "large",
            Self::Mid => "mid",
            Self::Small => "small",
            Self::Other => "other",
        }
    }
}

/// Metadata record for an equity security.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityMetadata {
    /// International Securities Identification Number.
    pub isin: &'static str,
    /// Exchange ticker symbol (NSE / BSE / NASDAQ / NYSE).
    pub symbol: &'static str,
    /// Canonical company name.
    pub name: &'static str,
    /// GICS-aligned economic sector.
    pub sector: &'static str,
    /// Market capitalization classification tier.
    pub tier: MarketCapTier,
    /// Market capitalization rank (1-100 Large, 101-250 Mid, 251+ Small).
    pub rank: Option<u32>,
}

/// Curated reference list of prominent equities according to SEBI/AMFI and major benchmark indices.
///
/// Generated from `backend-rs/formal/data/sebi_top_equities.json` by
/// `scripts/formal/generate_formal_cases.py`.
pub use crate::xray::generated_catalog::SEBI_TOP_EQUITIES;

/// Normalizes a stock name or symbol for fuzzy matching.
///
/// Strips non-alphanumeric characters, converts to lowercase, and removes
/// corporate noise terms like "limited", "ltd", "corp", "inc".
/// Normalizes an equity identifier/name for matching.
pub fn normalize_identifier(s: &str) -> String {
    let lower = s.to_lowercase();
    let cleaned: String = lower
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();

    cleaned
        .split_whitespace()
        .filter(|w| {
            !matches!(
                *w,
                "ltd" | "limited" | "inc" | "corp" | "corporation" | "co" | "the" | "india"
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Resolves a security's economic sector and market capitalization tier
/// from the authoritative static Security Master catalog.
///
/// Priority order:
/// 1. Match by exact ISIN.
/// 2. Match by exact Ticker Symbol (case-insensitive).
/// 3. Match by canonical company name or normalized name tokens.
/// 4. Fallback: Returns `(None, MarketCapTier::Other)` if unmapped.
#[must_use]
pub fn resolve_security_classification(
    isin: Option<&str>,
    symbol: Option<&str>,
    name: &str,
) -> (Option<&'static str>, MarketCapTier) {
    // 1. ISIN match
    let isin_index = isin
        .map(str::trim)
        .filter(|trimmed| !trimmed.is_empty())
        .and_then(|trimmed| {
            SEBI_TOP_EQUITIES
                .iter()
                .position(|meta| meta.isin.eq_ignore_ascii_case(trimmed))
        });

    // 2. Symbol match
    let symbol_index = if isin_index.is_some() {
        None
    } else {
        symbol
            .map(str::trim)
            .filter(|trimmed| !trimmed.is_empty())
            .and_then(|trimmed| {
                SEBI_TOP_EQUITIES
                    .iter()
                    .position(|meta| meta.symbol.eq_ignore_ascii_case(trimmed))
            })
    };

    let mut exact_name_index = None;
    let mut normalized_name_index = None;
    let mut symbol_word_index = None;
    let mut name_token_index = None;

    // 3. Name match passes
    if isin_index.is_none() && symbol_index.is_none() {
        let trimmed_name = name.trim();
        if !trimmed_name.is_empty() {
            exact_name_index = SEBI_TOP_EQUITIES
                .iter()
                .position(|meta| meta.name.eq_ignore_ascii_case(trimmed_name));

            if exact_name_index.is_none() {
                let norm_input = normalize_identifier(trimmed_name);
                if !norm_input.is_empty() {
                    let input_words: Vec<&str> = norm_input.split_whitespace().collect();

                    // First pass: exact normalized full-name match.
                    normalized_name_index = SEBI_TOP_EQUITIES.iter().position(|meta| {
                        let norm_meta = normalize_identifier(meta.name);
                        !norm_meta.is_empty() && norm_input == norm_meta
                    });

                    if normalized_name_index.is_none() {
                        // Second pass: symbol word match. Require length >= 3 for
                        // word-level match, or exact full-string match for short symbols.
                        symbol_word_index = SEBI_TOP_EQUITIES.iter().position(|meta| {
                            (meta.symbol.len() >= 3
                                && input_words
                                    .iter()
                                    .any(|word| word.eq_ignore_ascii_case(meta.symbol)))
                                || (meta.symbol.len() < 3
                                    && norm_input.eq_ignore_ascii_case(meta.symbol))
                        });
                    }

                    if normalized_name_index.is_none() && symbol_word_index.is_none() {
                        // Third pass: canonical name token match.
                        name_token_index = SEBI_TOP_EQUITIES.iter().position(|meta| {
                            let norm_meta = normalize_identifier(meta.name);
                            let meta_words: Vec<&str> = norm_meta.split_whitespace().collect();
                            (meta_words.len() >= 2
                                && meta_words.iter().all(|word| input_words.contains(word)))
                                || (meta_words.len() == 1
                                    && meta_words[0].len() >= 4
                                    && input_words.contains(&meta_words[0]))
                        });
                    }
                }
            }
        }
    }

    let selected = resolve_catalog_entry(CatalogCandidates {
        isin: isin_index,
        symbol: symbol_index,
        exact_name: exact_name_index,
        normalized_name: normalized_name_index,
        symbol_word: symbol_word_index,
        name_token: name_token_index,
    });
    match selected.and_then(|index| SEBI_TOP_EQUITIES.get(index)) {
        Some(meta) => (Some(meta.sector), meta.tier),
        None => (None, MarketCapTier::Other),
    }
}

/// Convenience function returning the market cap tier for a stock.
#[must_use]
pub fn classify_stock_market_cap(
    isin: Option<&str>,
    symbol: Option<&str>,
    name: &str,
) -> MarketCapTier {
    let (_, tier) = resolve_security_classification(isin, symbol, name);
    tier
}

/// Convenience function returning the economic sector for a stock.
#[must_use]
pub fn classify_stock_sector(isin: Option<&str>, symbol: Option<&str>, name: &str) -> &'static str {
    let (sector, _) = resolve_security_classification(isin, symbol, name);
    sector.unwrap_or("Other")
}
