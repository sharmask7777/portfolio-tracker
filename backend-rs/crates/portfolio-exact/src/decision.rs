//! Allocation-free pure decision kernels extracted from production wrappers.
//!
//! These predicates avoid `String` allocation, decimal arithmetic, and I/O so
//! that Kani can verify concrete classification, parser, insight, and profile
//! isolation scenarios without pulling formatting or decimal code into
//! the harness. Production wrappers delegate ASCII inputs to these kernels and
//! retain their legacy Unicode-aware behaviour for non-ASCII inputs.

/// Asset class mirrored from `portfolio_core::types::AssetType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetKind {
    /// Mutual fund units tracked by folio.
    MutualFund,
    /// Direct listed stock equity shares.
    Stock,
    /// Fixed deposits with banking or corporate institutions.
    FixedDeposit,
    /// Employees' Provident Fund (EPF).
    Epf,
    /// Public Provident Fund (PPF).
    Ppf,
    /// Sovereign Gold Bonds (SGB) issued by RBI.
    Sgb,
    /// Physical gold or digital vaulted gold holdings.
    PhysicalGold,
}

impl AssetKind {
    /// Returns `true` for direct listed equity shares.
    #[must_use]
    pub const fn is_equity(self) -> bool {
        matches!(self, Self::Stock)
    }

    /// Returns `true` for alternative asset classes (debt/provident funds/gold).
    #[must_use]
    pub const fn is_alternative(self) -> bool {
        matches!(self, Self::Epf | Self::Ppf | Self::Sgb | Self::PhysicalGold)
    }

    /// Returns `true` for precious-metal gold assets (SGB or physical gold).
    #[must_use]
    pub const fn is_gold(self) -> bool {
        matches!(self, Self::Sgb | Self::PhysicalGold)
    }
}

fn eq_ignore_at(text: &[u8], offset: usize, expected: u8) -> bool {
    match text.get(offset) {
        Some(&byte) => byte.eq_ignore_ascii_case(&expected),
        None => false,
    }
}

fn has_debt(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'd')
        && eq_ignore_at(text, 1, b'e')
        && eq_ignore_at(text, 2, b'b')
        && eq_ignore_at(text, 3, b't')
}

fn has_bond(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'b')
        && eq_ignore_at(text, 1, b'o')
        && eq_ignore_at(text, 2, b'n')
        && eq_ignore_at(text, 3, b'd')
}

fn has_liquid(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'l')
        && eq_ignore_at(text, 1, b'i')
        && eq_ignore_at(text, 2, b'q')
        && eq_ignore_at(text, 3, b'u')
        && eq_ignore_at(text, 4, b'i')
        && eq_ignore_at(text, 5, b'd')
}

fn has_gilt(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'g')
        && eq_ignore_at(text, 1, b'i')
        && eq_ignore_at(text, 2, b'l')
        && eq_ignore_at(text, 3, b't')
}

fn has_money_market(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'm')
        && eq_ignore_at(text, 1, b'o')
        && eq_ignore_at(text, 2, b'n')
        && eq_ignore_at(text, 3, b'e')
        && eq_ignore_at(text, 4, b'y')
        && eq_ignore_at(text, 5, b' ')
        && eq_ignore_at(text, 6, b'm')
        && eq_ignore_at(text, 7, b'a')
        && eq_ignore_at(text, 8, b'r')
        && eq_ignore_at(text, 9, b'k')
        && eq_ignore_at(text, 10, b'e')
        && eq_ignore_at(text, 11, b't')
}

fn has_overnight(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'o')
        && eq_ignore_at(text, 1, b'v')
        && eq_ignore_at(text, 2, b'e')
        && eq_ignore_at(text, 3, b'r')
        && eq_ignore_at(text, 4, b'n')
        && eq_ignore_at(text, 5, b'i')
        && eq_ignore_at(text, 6, b'g')
        && eq_ignore_at(text, 7, b'h')
        && eq_ignore_at(text, 8, b't')
}

fn has_floating_rate(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'f')
        && eq_ignore_at(text, 1, b'l')
        && eq_ignore_at(text, 2, b'o')
        && eq_ignore_at(text, 3, b'a')
        && eq_ignore_at(text, 4, b't')
        && eq_ignore_at(text, 5, b'i')
        && eq_ignore_at(text, 6, b'n')
        && eq_ignore_at(text, 7, b'g')
        && eq_ignore_at(text, 8, b' ')
        && eq_ignore_at(text, 9, b'r')
        && eq_ignore_at(text, 10, b'a')
        && eq_ignore_at(text, 11, b't')
        && eq_ignore_at(text, 12, b'e')
}

fn has_banking_amp_psu(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'b')
        && eq_ignore_at(text, 1, b'a')
        && eq_ignore_at(text, 2, b'n')
        && eq_ignore_at(text, 3, b'k')
        && eq_ignore_at(text, 4, b'i')
        && eq_ignore_at(text, 5, b'n')
        && eq_ignore_at(text, 6, b'g')
        && eq_ignore_at(text, 7, b' ')
        && eq_ignore_at(text, 8, b'&')
        && eq_ignore_at(text, 9, b' ')
        && eq_ignore_at(text, 10, b'p')
        && eq_ignore_at(text, 11, b's')
        && eq_ignore_at(text, 12, b'u')
}

fn has_banking_and_psu(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'b')
        && eq_ignore_at(text, 1, b'a')
        && eq_ignore_at(text, 2, b'n')
        && eq_ignore_at(text, 3, b'k')
        && eq_ignore_at(text, 4, b'i')
        && eq_ignore_at(text, 5, b'n')
        && eq_ignore_at(text, 6, b'g')
        && eq_ignore_at(text, 7, b' ')
        && eq_ignore_at(text, 8, b'a')
        && eq_ignore_at(text, 9, b'n')
        && eq_ignore_at(text, 10, b'd')
        && eq_ignore_at(text, 11, b' ')
        && eq_ignore_at(text, 12, b'p')
        && eq_ignore_at(text, 13, b's')
        && eq_ignore_at(text, 14, b'u')
}

fn has_dynamic_bond(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'd')
        && eq_ignore_at(text, 1, b'y')
        && eq_ignore_at(text, 2, b'n')
        && eq_ignore_at(text, 3, b'a')
        && eq_ignore_at(text, 4, b'm')
        && eq_ignore_at(text, 5, b'i')
        && eq_ignore_at(text, 6, b'c')
        && eq_ignore_at(text, 7, b' ')
        && eq_ignore_at(text, 8, b'b')
        && eq_ignore_at(text, 9, b'o')
        && eq_ignore_at(text, 10, b'n')
        && eq_ignore_at(text, 11, b'd')
}

fn has_credit_risk(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'c')
        && eq_ignore_at(text, 1, b'r')
        && eq_ignore_at(text, 2, b'e')
        && eq_ignore_at(text, 3, b'd')
        && eq_ignore_at(text, 4, b'i')
        && eq_ignore_at(text, 5, b't')
        && eq_ignore_at(text, 6, b' ')
        && eq_ignore_at(text, 7, b'r')
        && eq_ignore_at(text, 8, b'i')
        && eq_ignore_at(text, 9, b's')
        && eq_ignore_at(text, 10, b'k')
}

fn has_conservative(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'c')
        && eq_ignore_at(text, 1, b'o')
        && eq_ignore_at(text, 2, b'n')
        && eq_ignore_at(text, 3, b's')
        && eq_ignore_at(text, 4, b'e')
        && eq_ignore_at(text, 5, b'r')
        && eq_ignore_at(text, 6, b'v')
        && eq_ignore_at(text, 7, b'a')
        && eq_ignore_at(text, 8, b't')
        && eq_ignore_at(text, 9, b'i')
        && eq_ignore_at(text, 10, b'v')
        && eq_ignore_at(text, 11, b'e')
}

fn has_income(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'i')
        && eq_ignore_at(text, 1, b'n')
        && eq_ignore_at(text, 2, b'c')
        && eq_ignore_at(text, 3, b'o')
        && eq_ignore_at(text, 4, b'm')
        && eq_ignore_at(text, 5, b'e')
}

fn has_duration(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'd')
        && eq_ignore_at(text, 1, b'u')
        && eq_ignore_at(text, 2, b'r')
        && eq_ignore_at(text, 3, b'a')
        && eq_ignore_at(text, 4, b't')
        && eq_ignore_at(text, 5, b'i')
        && eq_ignore_at(text, 6, b'o')
        && eq_ignore_at(text, 7, b'n')
}

fn has_treasury(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b't')
        && eq_ignore_at(text, 1, b'r')
        && eq_ignore_at(text, 2, b'e')
        && eq_ignore_at(text, 3, b'a')
        && eq_ignore_at(text, 4, b's')
        && eq_ignore_at(text, 5, b'u')
        && eq_ignore_at(text, 6, b'r')
        && eq_ignore_at(text, 7, b'y')
}

fn has_multi_asset(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'm')
        && eq_ignore_at(text, 1, b'u')
        && eq_ignore_at(text, 2, b'l')
        && eq_ignore_at(text, 3, b't')
        && eq_ignore_at(text, 4, b'i')
        && eq_ignore_at(text, 5, b' ')
        && eq_ignore_at(text, 6, b'a')
        && eq_ignore_at(text, 7, b's')
        && eq_ignore_at(text, 8, b's')
        && eq_ignore_at(text, 9, b'e')
        && eq_ignore_at(text, 10, b't')
}

fn has_dynamic_asset(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'd')
        && eq_ignore_at(text, 1, b'y')
        && eq_ignore_at(text, 2, b'n')
        && eq_ignore_at(text, 3, b'a')
        && eq_ignore_at(text, 4, b'm')
        && eq_ignore_at(text, 5, b'i')
        && eq_ignore_at(text, 6, b'c')
        && eq_ignore_at(text, 7, b' ')
        && eq_ignore_at(text, 8, b'a')
        && eq_ignore_at(text, 9, b's')
        && eq_ignore_at(text, 10, b's')
        && eq_ignore_at(text, 11, b'e')
        && eq_ignore_at(text, 12, b't')
}

fn has_equity_savings(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'e')
        && eq_ignore_at(text, 1, b'q')
        && eq_ignore_at(text, 2, b'u')
        && eq_ignore_at(text, 3, b'i')
        && eq_ignore_at(text, 4, b't')
        && eq_ignore_at(text, 5, b'y')
        && eq_ignore_at(text, 6, b' ')
        && eq_ignore_at(text, 7, b's')
        && eq_ignore_at(text, 8, b'a')
        && eq_ignore_at(text, 9, b'v')
        && eq_ignore_at(text, 10, b'i')
        && eq_ignore_at(text, 11, b'n')
        && eq_ignore_at(text, 12, b'g')
        && eq_ignore_at(text, 13, b's')
}

fn has_gold(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'g')
        && eq_ignore_at(text, 1, b'o')
        && eq_ignore_at(text, 2, b'l')
        && eq_ignore_at(text, 3, b'd')
}

fn has_silver(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b'i')
        && eq_ignore_at(text, 2, b'l')
        && eq_ignore_at(text, 3, b'v')
        && eq_ignore_at(text, 4, b'e')
        && eq_ignore_at(text, 5, b'r')
}

fn has_commodity(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'c')
        && eq_ignore_at(text, 1, b'o')
        && eq_ignore_at(text, 2, b'm')
        && eq_ignore_at(text, 3, b'm')
        && eq_ignore_at(text, 4, b'o')
        && eq_ignore_at(text, 5, b'd')
        && eq_ignore_at(text, 6, b'i')
        && eq_ignore_at(text, 7, b't')
        && eq_ignore_at(text, 8, b'y')
}

fn has_fof(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'f') && eq_ignore_at(text, 1, b'o') && eq_ignore_at(text, 2, b'f')
}

fn has_fund_of_fund(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'f')
        && eq_ignore_at(text, 1, b'u')
        && eq_ignore_at(text, 2, b'n')
        && eq_ignore_at(text, 3, b'd')
        && eq_ignore_at(text, 4, b' ')
        && eq_ignore_at(text, 5, b'o')
        && eq_ignore_at(text, 6, b'f')
        && eq_ignore_at(text, 7, b' ')
        && eq_ignore_at(text, 8, b'f')
        && eq_ignore_at(text, 9, b'u')
        && eq_ignore_at(text, 10, b'n')
        && eq_ignore_at(text, 11, b'd')
}

fn has_fund_of_funds(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'f')
        && eq_ignore_at(text, 1, b'u')
        && eq_ignore_at(text, 2, b'n')
        && eq_ignore_at(text, 3, b'd')
        && eq_ignore_at(text, 4, b' ')
        && eq_ignore_at(text, 5, b'o')
        && eq_ignore_at(text, 6, b'f')
        && eq_ignore_at(text, 7, b' ')
        && eq_ignore_at(text, 8, b'f')
        && eq_ignore_at(text, 9, b'u')
        && eq_ignore_at(text, 10, b'n')
        && eq_ignore_at(text, 11, b'd')
        && eq_ignore_at(text, 12, b's')
}

fn has_international(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'i')
        && eq_ignore_at(text, 1, b'n')
        && eq_ignore_at(text, 2, b't')
        && eq_ignore_at(text, 3, b'e')
        && eq_ignore_at(text, 4, b'r')
        && eq_ignore_at(text, 5, b'n')
        && eq_ignore_at(text, 6, b'a')
        && eq_ignore_at(text, 7, b't')
        && eq_ignore_at(text, 8, b'i')
        && eq_ignore_at(text, 9, b'o')
        && eq_ignore_at(text, 10, b'n')
        && eq_ignore_at(text, 11, b'a')
        && eq_ignore_at(text, 12, b'l')
}

fn has_overseas(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'o')
        && eq_ignore_at(text, 1, b'v')
        && eq_ignore_at(text, 2, b'e')
        && eq_ignore_at(text, 3, b'r')
        && eq_ignore_at(text, 4, b's')
        && eq_ignore_at(text, 5, b'e')
        && eq_ignore_at(text, 6, b'a')
        && eq_ignore_at(text, 7, b's')
}

fn has_global(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'g')
        && eq_ignore_at(text, 1, b'l')
        && eq_ignore_at(text, 2, b'o')
        && eq_ignore_at(text, 3, b'b')
        && eq_ignore_at(text, 4, b'a')
        && eq_ignore_at(text, 5, b'l')
}

fn has_greater_china(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'g')
        && eq_ignore_at(text, 1, b'r')
        && eq_ignore_at(text, 2, b'e')
        && eq_ignore_at(text, 3, b'a')
        && eq_ignore_at(text, 4, b't')
        && eq_ignore_at(text, 5, b'e')
        && eq_ignore_at(text, 6, b'r')
        && eq_ignore_at(text, 7, b' ')
        && eq_ignore_at(text, 8, b'c')
        && eq_ignore_at(text, 9, b'h')
        && eq_ignore_at(text, 10, b'i')
        && eq_ignore_at(text, 11, b'n')
        && eq_ignore_at(text, 12, b'a')
}

fn has_emerging_markets(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'e')
        && eq_ignore_at(text, 1, b'm')
        && eq_ignore_at(text, 2, b'e')
        && eq_ignore_at(text, 3, b'r')
        && eq_ignore_at(text, 4, b'g')
        && eq_ignore_at(text, 5, b'i')
        && eq_ignore_at(text, 6, b'n')
        && eq_ignore_at(text, 7, b'g')
        && eq_ignore_at(text, 8, b' ')
        && eq_ignore_at(text, 9, b'm')
        && eq_ignore_at(text, 10, b'a')
        && eq_ignore_at(text, 11, b'r')
        && eq_ignore_at(text, 12, b'k')
        && eq_ignore_at(text, 13, b'e')
        && eq_ignore_at(text, 14, b't')
        && eq_ignore_at(text, 15, b's')
}

fn has_fang_plus(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'f')
        && eq_ignore_at(text, 1, b'a')
        && eq_ignore_at(text, 2, b'n')
        && eq_ignore_at(text, 3, b'g')
        && eq_ignore_at(text, 4, b'+')
}

fn has_hang_seng(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'h')
        && eq_ignore_at(text, 1, b'a')
        && eq_ignore_at(text, 2, b'n')
        && eq_ignore_at(text, 3, b'g')
        && eq_ignore_at(text, 4, b' ')
        && eq_ignore_at(text, 5, b's')
        && eq_ignore_at(text, 6, b'e')
        && eq_ignore_at(text, 7, b'n')
        && eq_ignore_at(text, 8, b'g')
}

fn has_nasdaq(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'n')
        && eq_ignore_at(text, 1, b'a')
        && eq_ignore_at(text, 2, b's')
        && eq_ignore_at(text, 3, b'd')
        && eq_ignore_at(text, 4, b'a')
        && eq_ignore_at(text, 5, b'q')
}

fn has_s_amp_p_500(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b'&')
        && eq_ignore_at(text, 2, b'p')
        && eq_ignore_at(text, 3, b' ')
        && eq_ignore_at(text, 4, b'5')
        && eq_ignore_at(text, 5, b'0')
        && eq_ignore_at(text, 6, b'0')
}

fn has_us_equity(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'u')
        && eq_ignore_at(text, 1, b's')
        && eq_ignore_at(text, 2, b' ')
        && eq_ignore_at(text, 3, b'e')
        && eq_ignore_at(text, 4, b'q')
        && eq_ignore_at(text, 5, b'u')
        && eq_ignore_at(text, 6, b'i')
        && eq_ignore_at(text, 7, b't')
        && eq_ignore_at(text, 8, b'y')
}

/// Matches a non-domestic-equity keyword starting at the first byte using
/// constant-offset comparisons gated by the first letter.
fn domestic_keyword_at(text: &[u8]) -> bool {
    let Some(&first) = text.first() else {
        return false;
    };
    match first.to_ascii_lowercase() {
        b'b' => has_bond(text) || has_banking_amp_psu(text) || has_banking_and_psu(text),
        b'c' => has_credit_risk(text) || has_conservative(text) || has_commodity(text),
        b'd' => {
            has_debt(text)
                || has_dynamic_bond(text)
                || has_duration(text)
                || has_dynamic_asset(text)
        }
        b'e' => has_equity_savings(text) || has_emerging_markets(text),
        b'f' => {
            has_floating_rate(text)
                || has_fof(text)
                || has_fund_of_fund(text)
                || has_fund_of_funds(text)
                || has_fang_plus(text)
        }
        b'g' => has_gilt(text) || has_gold(text) || has_global(text) || has_greater_china(text),
        b'h' => has_hang_seng(text),
        b'i' => has_income(text) || has_international(text),
        b'l' => has_liquid(text),
        b'm' => has_money_market(text) || has_multi_asset(text),
        b'n' => has_nasdaq(text),
        b'o' => has_overnight(text) || has_overseas(text),
        b's' => has_silver(text) || has_s_amp_p_500(text),
        b't' => has_treasury(text),
        b'u' => has_us_equity(text),
        _ => false,
    }
}

/// Returns `true` when any non-domestic-equity keyword occurs in `text`.
fn contains_domestic_keyword(text: &[u8]) -> bool {
    let mut index = 0;
    while index < text.len() {
        if domestic_keyword_at(&text[index..]) {
            return true;
        }
        index += 1;
    }
    false
}

fn is_ascii_trim_byte(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

fn trim_ascii(bytes: &[u8]) -> &[u8] {
    let mut start = 0;
    while start < bytes.len() && is_ascii_trim_byte(bytes[start]) {
        start += 1;
    }
    let mut end = bytes.len();
    while end > start && is_ascii_trim_byte(bytes[end - 1]) {
        end -= 1;
    }
    &bytes[start..end]
}

fn contains_ascii_ignore_case(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.len() > haystack.len() {
        return false;
    }
    let last_start = haystack.len() - needle.len();
    let mut start = 0;
    while start <= last_start {
        let mut offset = 0;
        while offset < needle.len()
            && haystack[start + offset].eq_ignore_ascii_case(&needle[offset])
        {
            offset += 1;
        }
        if offset == needle.len() {
            return true;
        }
        start += 1;
    }
    false
}

fn contains_any_ignore_case(haystack: &[u8], needles: &[&[u8]]) -> bool {
    let mut index = 0;
    while index < needles.len() {
        if contains_ascii_ignore_case(haystack, needles[index]) {
            return true;
        }
        index += 1;
    }
    false
}

/// Returns `true` when an ASCII mutual fund name qualifies as a domestic
/// equity-oriented scheme under Section 112A / 111A.
///
/// Mirrors `portfolio_core::classification::is_domestic_equity_scheme` for
/// ASCII inputs after trimming whitespace.
#[must_use]
pub fn is_domestic_equity_name(name_bytes: &[u8]) -> bool {
    let trimmed = trim_ascii(name_bytes);
    domestic_equity_from_keyword_presence(contains_domestic_keyword(trimmed))
}

/// Pure decision projection from a generator-resolved keyword-presence bit.
#[must_use]
pub const fn domestic_equity_from_keyword_presence(has_non_domestic_keyword: bool) -> bool {
    !has_non_domestic_keyword
}

/// Returns `true` when an ASCII asset name is an ELSS tax-saver scheme.
#[must_use]
pub fn is_elss_name(name_bytes: &[u8]) -> bool {
    contains_any_ignore_case(name_bytes, &[b"elss", b"tax saver", b"tax plan"])
}

/// Returns `true` when an asset kind/name pair is classified as equity for
/// Indian capital-gains taxation.
#[must_use]
pub fn is_equity_for_asset(kind: AssetKind, name_bytes: &[u8]) -> bool {
    match kind {
        AssetKind::Stock => true,
        AssetKind::MutualFund => is_domestic_equity_name(name_bytes),
        _ => false,
    }
}

/// Canonical CAS transaction type identifiers mirrored from
/// `portfolio_core::parser::normalize_cas_tx_type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CasTxType {
    /// Reversal or cancelled transaction.
    Reversal,
    /// Statutory stamp duty or STT charge.
    StampDuty,
    /// Systematic withdrawal plan redemption.
    Swp,
    /// Systematic transfer plan inflow.
    StpIn,
    /// Systematic transfer plan outflow.
    StpOut,
    /// Switch-in from another scheme.
    SwitchIn,
    /// Switch-out to another scheme.
    SwitchOut,
    /// Dividend reinvestment.
    DividendReinvest,
    /// Dividend or IDCW payout.
    DividendPayout,
    /// Bonus or allotment units.
    Bonus,
    /// Systematic investment plan installment.
    Sip,
    /// Redemption or sale.
    Redemption,
    /// Purchase, buy, NFO, or allotment.
    Purchase,
    /// Unrecognized transaction description.
    Other,
}

impl CasTxType {
    /// Returns the canonical uppercase transaction-type string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reversal => "REVERSAL",
            Self::StampDuty => "STAMP_DUTY",
            Self::Swp => "SWP",
            Self::StpIn => "STP_IN",
            Self::StpOut => "STP_OUT",
            Self::SwitchIn => "SWITCH_IN",
            Self::SwitchOut => "SWITCH_OUT",
            Self::DividendReinvest => "DIVIDEND_REINVEST",
            Self::DividendPayout => "DIVIDEND_PAYOUT",
            Self::Bonus => "BONUS",
            Self::Sip => "SIP",
            Self::Redemption => "REDEMPTION",
            Self::Purchase => "PURCHASE",
            Self::Other => "OTHER",
        }
    }
}

fn has_parser_reversal(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'r')
        && eq_ignore_at(text, 1, b'e')
        && eq_ignore_at(text, 2, b'v')
        && eq_ignore_at(text, 3, b'e')
        && eq_ignore_at(text, 4, b'r')
        && eq_ignore_at(text, 5, b's')
        && eq_ignore_at(text, 6, b'a')
        && eq_ignore_at(text, 7, b'l')
}

fn has_parser_reversed(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'r')
        && eq_ignore_at(text, 1, b'e')
        && eq_ignore_at(text, 2, b'v')
        && eq_ignore_at(text, 3, b'e')
        && eq_ignore_at(text, 4, b'r')
        && eq_ignore_at(text, 5, b's')
        && eq_ignore_at(text, 6, b'e')
        && eq_ignore_at(text, 7, b'd')
}

fn has_parser_stamp_duty(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b't')
        && eq_ignore_at(text, 2, b'a')
        && eq_ignore_at(text, 3, b'm')
        && eq_ignore_at(text, 4, b'p')
        && eq_ignore_at(text, 5, b' ')
        && eq_ignore_at(text, 6, b'd')
        && eq_ignore_at(text, 7, b'u')
        && eq_ignore_at(text, 8, b't')
        && eq_ignore_at(text, 9, b'y')
}

fn has_parser_stt(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's') && eq_ignore_at(text, 1, b't') && eq_ignore_at(text, 2, b't')
}

fn has_parser_swp(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's') && eq_ignore_at(text, 1, b'w') && eq_ignore_at(text, 2, b'p')
}

fn has_parser_systematic_withdrawal(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b'y')
        && eq_ignore_at(text, 2, b's')
        && eq_ignore_at(text, 3, b't')
        && eq_ignore_at(text, 4, b'e')
        && eq_ignore_at(text, 5, b'm')
        && eq_ignore_at(text, 6, b'a')
        && eq_ignore_at(text, 7, b't')
        && eq_ignore_at(text, 8, b'i')
        && eq_ignore_at(text, 9, b'c')
        && eq_ignore_at(text, 10, b' ')
        && eq_ignore_at(text, 11, b'w')
        && eq_ignore_at(text, 12, b'i')
        && eq_ignore_at(text, 13, b't')
        && eq_ignore_at(text, 14, b'h')
        && eq_ignore_at(text, 15, b'd')
        && eq_ignore_at(text, 16, b'r')
        && eq_ignore_at(text, 17, b'a')
        && eq_ignore_at(text, 18, b'w')
        && eq_ignore_at(text, 19, b'a')
        && eq_ignore_at(text, 20, b'l')
}

fn has_parser_stp_in_space(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b't')
        && eq_ignore_at(text, 2, b'p')
        && eq_ignore_at(text, 3, b' ')
        && eq_ignore_at(text, 4, b'i')
        && eq_ignore_at(text, 5, b'n')
}

fn has_parser_stp_in_hyphen(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b't')
        && eq_ignore_at(text, 2, b'p')
        && eq_ignore_at(text, 3, b'-')
        && eq_ignore_at(text, 4, b'i')
        && eq_ignore_at(text, 5, b'n')
}

fn has_parser_stp_in_underscore(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b't')
        && eq_ignore_at(text, 2, b'p')
        && eq_ignore_at(text, 3, b'_')
        && eq_ignore_at(text, 4, b'i')
        && eq_ignore_at(text, 5, b'n')
}

fn has_parser_stp_out_space(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b't')
        && eq_ignore_at(text, 2, b'p')
        && eq_ignore_at(text, 3, b' ')
        && eq_ignore_at(text, 4, b'o')
        && eq_ignore_at(text, 5, b'u')
        && eq_ignore_at(text, 6, b't')
}

fn has_parser_stp_out_hyphen(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b't')
        && eq_ignore_at(text, 2, b'p')
        && eq_ignore_at(text, 3, b'-')
        && eq_ignore_at(text, 4, b'o')
        && eq_ignore_at(text, 5, b'u')
        && eq_ignore_at(text, 6, b't')
}

fn has_parser_stp_out_underscore(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b't')
        && eq_ignore_at(text, 2, b'p')
        && eq_ignore_at(text, 3, b'_')
        && eq_ignore_at(text, 4, b'o')
        && eq_ignore_at(text, 5, b'u')
        && eq_ignore_at(text, 6, b't')
}

fn has_parser_switch_in_space(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b'w')
        && eq_ignore_at(text, 2, b'i')
        && eq_ignore_at(text, 3, b't')
        && eq_ignore_at(text, 4, b'c')
        && eq_ignore_at(text, 5, b'h')
        && eq_ignore_at(text, 6, b' ')
        && eq_ignore_at(text, 7, b'i')
        && eq_ignore_at(text, 8, b'n')
}

fn has_parser_switch_in_hyphen(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b'w')
        && eq_ignore_at(text, 2, b'i')
        && eq_ignore_at(text, 3, b't')
        && eq_ignore_at(text, 4, b'c')
        && eq_ignore_at(text, 5, b'h')
        && eq_ignore_at(text, 6, b'-')
        && eq_ignore_at(text, 7, b'i')
        && eq_ignore_at(text, 8, b'n')
}

fn has_parser_switch_in_underscore(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b'w')
        && eq_ignore_at(text, 2, b'i')
        && eq_ignore_at(text, 3, b't')
        && eq_ignore_at(text, 4, b'c')
        && eq_ignore_at(text, 5, b'h')
        && eq_ignore_at(text, 6, b'_')
        && eq_ignore_at(text, 7, b'i')
        && eq_ignore_at(text, 8, b'n')
}

fn has_parser_switch_out_space(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b'w')
        && eq_ignore_at(text, 2, b'i')
        && eq_ignore_at(text, 3, b't')
        && eq_ignore_at(text, 4, b'c')
        && eq_ignore_at(text, 5, b'h')
        && eq_ignore_at(text, 6, b' ')
        && eq_ignore_at(text, 7, b'o')
        && eq_ignore_at(text, 8, b'u')
        && eq_ignore_at(text, 9, b't')
}

fn has_parser_switch_out_hyphen(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b'w')
        && eq_ignore_at(text, 2, b'i')
        && eq_ignore_at(text, 3, b't')
        && eq_ignore_at(text, 4, b'c')
        && eq_ignore_at(text, 5, b'h')
        && eq_ignore_at(text, 6, b'-')
        && eq_ignore_at(text, 7, b'o')
        && eq_ignore_at(text, 8, b'u')
        && eq_ignore_at(text, 9, b't')
}

fn has_parser_switch_out_underscore(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b'w')
        && eq_ignore_at(text, 2, b'i')
        && eq_ignore_at(text, 3, b't')
        && eq_ignore_at(text, 4, b'c')
        && eq_ignore_at(text, 5, b'h')
        && eq_ignore_at(text, 6, b'_')
        && eq_ignore_at(text, 7, b'o')
        && eq_ignore_at(text, 8, b'u')
        && eq_ignore_at(text, 9, b't')
}

fn has_parser_reinvest(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'r')
        && eq_ignore_at(text, 1, b'e')
        && eq_ignore_at(text, 2, b'i')
        && eq_ignore_at(text, 3, b'n')
        && eq_ignore_at(text, 4, b'v')
        && eq_ignore_at(text, 5, b'e')
        && eq_ignore_at(text, 6, b's')
        && eq_ignore_at(text, 7, b't')
}

fn has_parser_dividend(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'd')
        && eq_ignore_at(text, 1, b'i')
        && eq_ignore_at(text, 2, b'v')
        && eq_ignore_at(text, 3, b'i')
        && eq_ignore_at(text, 4, b'd')
        && eq_ignore_at(text, 5, b'e')
        && eq_ignore_at(text, 6, b'n')
        && eq_ignore_at(text, 7, b'd')
}

fn has_parser_idcw(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'i')
        && eq_ignore_at(text, 1, b'd')
        && eq_ignore_at(text, 2, b'c')
        && eq_ignore_at(text, 3, b'w')
}

fn has_parser_bonus(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'b')
        && eq_ignore_at(text, 1, b'o')
        && eq_ignore_at(text, 2, b'n')
        && eq_ignore_at(text, 3, b'u')
        && eq_ignore_at(text, 4, b's')
}

fn has_parser_sip(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's') && eq_ignore_at(text, 1, b'i') && eq_ignore_at(text, 2, b'p')
}

fn has_parser_systematic_investment(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b'y')
        && eq_ignore_at(text, 2, b's')
        && eq_ignore_at(text, 3, b't')
        && eq_ignore_at(text, 4, b'e')
        && eq_ignore_at(text, 5, b'm')
        && eq_ignore_at(text, 6, b'a')
        && eq_ignore_at(text, 7, b't')
        && eq_ignore_at(text, 8, b'i')
        && eq_ignore_at(text, 9, b'c')
        && eq_ignore_at(text, 10, b' ')
        && eq_ignore_at(text, 11, b'i')
        && eq_ignore_at(text, 12, b'n')
        && eq_ignore_at(text, 13, b'v')
        && eq_ignore_at(text, 14, b'e')
        && eq_ignore_at(text, 15, b's')
        && eq_ignore_at(text, 16, b't')
        && eq_ignore_at(text, 17, b'm')
        && eq_ignore_at(text, 18, b'e')
        && eq_ignore_at(text, 19, b'n')
        && eq_ignore_at(text, 20, b't')
}

fn has_parser_redemption(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'r')
        && eq_ignore_at(text, 1, b'e')
        && eq_ignore_at(text, 2, b'd')
        && eq_ignore_at(text, 3, b'e')
        && eq_ignore_at(text, 4, b'm')
        && eq_ignore_at(text, 5, b'p')
        && eq_ignore_at(text, 6, b't')
        && eq_ignore_at(text, 7, b'i')
        && eq_ignore_at(text, 8, b'o')
        && eq_ignore_at(text, 9, b'n')
}

fn has_parser_redeem(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'r')
        && eq_ignore_at(text, 1, b'e')
        && eq_ignore_at(text, 2, b'd')
        && eq_ignore_at(text, 3, b'e')
        && eq_ignore_at(text, 4, b'e')
        && eq_ignore_at(text, 5, b'm')
}

fn has_parser_sell(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b's')
        && eq_ignore_at(text, 1, b'e')
        && eq_ignore_at(text, 2, b'l')
        && eq_ignore_at(text, 3, b'l')
}

fn has_parser_purchase(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'p')
        && eq_ignore_at(text, 1, b'u')
        && eq_ignore_at(text, 2, b'r')
        && eq_ignore_at(text, 3, b'c')
        && eq_ignore_at(text, 4, b'h')
        && eq_ignore_at(text, 5, b'a')
        && eq_ignore_at(text, 6, b's')
        && eq_ignore_at(text, 7, b'e')
}

fn has_parser_buy(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'b') && eq_ignore_at(text, 1, b'u') && eq_ignore_at(text, 2, b'y')
}

fn has_parser_nfo(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'n') && eq_ignore_at(text, 1, b'f') && eq_ignore_at(text, 2, b'o')
}

fn has_parser_allotment(text: &[u8]) -> bool {
    eq_ignore_at(text, 0, b'a')
        && eq_ignore_at(text, 1, b'l')
        && eq_ignore_at(text, 2, b'l')
        && eq_ignore_at(text, 3, b'o')
        && eq_ignore_at(text, 4, b't')
        && eq_ignore_at(text, 5, b'm')
        && eq_ignore_at(text, 6, b'e')
        && eq_ignore_at(text, 7, b'n')
        && eq_ignore_at(text, 8, b't')
}

fn parser_keyword_hits(text: &[u8]) -> u32 {
    let mut hits = 0_u32;
    let mut index = 0;
    while index < text.len() {
        let slice = &text[index..];
        if let Some(&first) = slice.first() {
            match first.to_ascii_lowercase() {
                b'a' => {
                    if has_parser_allotment(slice) {
                        hits |= 4096;
                    }
                }
                b'b' => {
                    if has_parser_bonus(slice) {
                        hits |= 512;
                    }
                    if has_parser_buy(slice) {
                        hits |= 4096;
                    }
                }
                b'd' => {
                    if has_parser_dividend(slice) {
                        hits |= 256;
                    }
                }
                b'i' => {
                    if has_parser_idcw(slice) {
                        hits |= 256;
                    }
                }
                b'n' => {
                    if has_parser_nfo(slice) {
                        hits |= 4096;
                    }
                }
                b'p' => {
                    if has_parser_purchase(slice) {
                        hits |= 4096;
                    }
                }
                b'r' => {
                    if has_parser_reversal(slice) || has_parser_reversed(slice) {
                        hits |= 1;
                    }
                    if has_parser_reinvest(slice) {
                        hits |= 128;
                    }
                    if has_parser_redemption(slice) || has_parser_redeem(slice) {
                        hits |= 2048;
                    }
                }
                b's' => {
                    if has_parser_stamp_duty(slice) || has_parser_stt(slice) {
                        hits |= 2;
                    }
                    if has_parser_swp(slice) || has_parser_systematic_withdrawal(slice) {
                        hits |= 4;
                    }
                    if has_parser_stp_in_space(slice)
                        || has_parser_stp_in_hyphen(slice)
                        || has_parser_stp_in_underscore(slice)
                    {
                        hits |= 8;
                    }
                    if has_parser_stp_out_space(slice)
                        || has_parser_stp_out_hyphen(slice)
                        || has_parser_stp_out_underscore(slice)
                    {
                        hits |= 16;
                    }
                    if has_parser_switch_in_space(slice)
                        || has_parser_switch_in_hyphen(slice)
                        || has_parser_switch_in_underscore(slice)
                    {
                        hits |= 32;
                    }
                    if has_parser_switch_out_space(slice)
                        || has_parser_switch_out_hyphen(slice)
                        || has_parser_switch_out_underscore(slice)
                    {
                        hits |= 64;
                    }
                    if has_parser_sip(slice) || has_parser_systematic_investment(slice) {
                        hits |= 1024;
                    }
                    if has_parser_sell(slice) {
                        hits |= 2048;
                    }
                }
                _ => {}
            }
        }
        index += 1;
    }
    hits
}

/// Normalizes an ASCII CAS transaction description using the production
/// keyword precedence order.
pub fn normalize_cas_tx_type(bytes: &[u8]) -> CasTxType {
    let trimmed = trim_ascii(bytes);
    let hits = parser_keyword_hits(trimmed);
    classify_cas_tx_type_from_hits(hits)
}

/// Pure decision projection from the generator-resolved CAS keyword hit mask.
#[must_use]
pub const fn classify_cas_tx_type_from_hits(hits: u32) -> CasTxType {
    if hits & 1 != 0 {
        CasTxType::Reversal
    } else if hits & 2 != 0 {
        CasTxType::StampDuty
    } else if hits & 4 != 0 {
        CasTxType::Swp
    } else if hits & 8 != 0 {
        CasTxType::StpIn
    } else if hits & 16 != 0 {
        CasTxType::StpOut
    } else if hits & 32 != 0 {
        CasTxType::SwitchIn
    } else if hits & 64 != 0 {
        CasTxType::SwitchOut
    } else if hits & 128 != 0 {
        CasTxType::DividendReinvest
    } else if hits & 256 != 0 {
        CasTxType::DividendPayout
    } else if hits & 512 != 0 {
        CasTxType::Bonus
    } else if hits & 1024 != 0 {
        CasTxType::Sip
    } else if hits & 2048 != 0 {
        CasTxType::Redemption
    } else if hits & 4096 != 0 {
        CasTxType::Purchase
    } else {
        CasTxType::Other
    }
}

/// Returns `true` when the single-stock look-through percentage triggers the
/// production 10% concentration insight.
#[must_use]
pub fn has_single_stock_concentration(max_single_stock_pct: f64) -> bool {
    max_single_stock_pct >= 10.0
}

/// Returns `true` when the active scheme count triggers the production
/// scheme-proliferation insight (`> 15` schemes).
#[must_use]
pub const fn has_scheme_proliferation(active_scheme_count: usize) -> bool {
    active_scheme_count > 15
}

/// Returns `true` when both regular-plan value and annual TER savings are
/// positive, triggering the production regular-plan drag insight.
#[must_use]
pub const fn has_regular_plan_drag(regular_positive: bool, savings_positive: bool) -> bool {
    regular_positive && savings_positive
}

/// Returns `true` when the profile id matches the target and belongs to the
/// target user, mirroring the production tenant-isolated deletion predicate.
#[must_use]
pub fn profile_owned_by(
    profile_id: &str,
    user_id: &str,
    target_profile_id: &str,
    target_user_id: &str,
) -> bool {
    profile_id == target_profile_id && user_id == target_user_id
}

/// Finds the index of the owned profile matching both target identifiers.
#[must_use]
pub fn find_owned_profile_index(
    profile_ids: &[&str],
    user_ids: &[&str],
    target_profile_id: &str,
    target_user_id: &str,
) -> Option<usize> {
    if profile_ids.len() != user_ids.len() {
        return None;
    }
    let mut index = 0;
    while index < profile_ids.len() {
        if profile_owned_by(
            profile_ids[index],
            user_ids[index],
            target_profile_id,
            target_user_id,
        ) {
            return Some(index);
        }
        index += 1;
    }
    None
}
