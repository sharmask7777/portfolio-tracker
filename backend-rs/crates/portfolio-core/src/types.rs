//! Core financial data types, identifiers, and models.

use std::fmt::{self, Display, Formatter};
use std::ops::{Add, AddAssign, Deref, Div, Mul, Neg, Sub, SubAssign};
use std::str::FromStr;

use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::PortfolioError;

/// Money represents a monetary amount rounded to 2 decimal places (standard currency cents/paise).
/// Prevents floating-point precision loss.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default, TS,
)]
#[serde(from = "Decimal", into = "Decimal")]
#[ts(type = "number")]
pub struct Money(Decimal);

impl Money {
    /// Number of decimal places for financial amounts (2 decimal places).
    pub const PRECISION: u32 = 2;
    /// Constant zero money instance.
    pub const ZERO: Money = Money(Decimal::ZERO);

    /// Creates a new `Money` instance rounded to 2 decimal places using Banker's rounding (`MidpointNearestEven`).
    pub fn new(amount: Decimal) -> Self {
        Self(amount.round_dp_with_strategy(Self::PRECISION, RoundingStrategy::MidpointNearestEven))
    }

    /// Returns a zero-value `Money` instance.
    pub fn zero() -> Self {
        Self::ZERO
    }

    /// Borrows the underlying `Decimal` value.
    pub fn as_decimal(&self) -> &Decimal {
        &self.0
    }

    /// Consumes and converts into the underlying `Decimal` value.
    pub fn to_decimal(self) -> Decimal {
        self.0
    }

    /// Returns `true` if the monetary amount is zero.
    pub fn is_zero(&self) -> bool {
        self.0.is_zero()
    }

    /// Returns `true` if the monetary amount is strictly positive (> 0).
    pub fn is_positive(&self) -> bool {
        self.0.is_sign_positive() && !self.0.is_zero()
    }

    /// Returns `true` if the monetary amount is strictly negative (< 0).
    pub fn is_negative(&self) -> bool {
        self.0.is_sign_negative()
    }

    /// Returns the absolute value of the monetary amount.
    pub fn abs(&self) -> Self {
        Self(self.0.abs())
    }
}

impl Deref for Money {
    type Target = Decimal;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Display for Money {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{:.2}", self.0)
    }
}

impl FromStr for Money {
    type Err = PortfolioError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Decimal::from_str(s.trim())
            .map(Money::new)
            .map_err(|e| PortfolioError::ParseError(e.to_string()))
    }
}

impl From<Decimal> for Money {
    fn from(d: Decimal) -> Self {
        Money::new(d)
    }
}

impl From<Money> for Decimal {
    fn from(m: Money) -> Self {
        m.0
    }
}

impl From<&Money> for Decimal {
    fn from(m: &Money) -> Self {
        m.0
    }
}

impl Add for Money {
    type Output = Money;
    fn add(self, rhs: Self) -> Money {
        Money::new(self.0 + rhs.0)
    }
}

impl Add<&Money> for Money {
    type Output = Money;
    fn add(self, rhs: &Money) -> Money {
        Money::new(self.0 + rhs.0)
    }
}

impl Add<Money> for &Money {
    type Output = Money;
    fn add(self, rhs: Money) -> Money {
        Money::new(self.0 + rhs.0)
    }
}

impl Add<&Money> for &Money {
    type Output = Money;
    fn add(self, rhs: &Money) -> Money {
        Money::new(self.0 + rhs.0)
    }
}

impl AddAssign for Money {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl Sub for Money {
    type Output = Money;
    fn sub(self, rhs: Self) -> Money {
        Money::new(self.0 - rhs.0)
    }
}

impl Sub<&Money> for Money {
    type Output = Money;
    fn sub(self, rhs: &Money) -> Money {
        Money::new(self.0 - rhs.0)
    }
}

impl Sub<Money> for &Money {
    type Output = Money;
    fn sub(self, rhs: Money) -> Money {
        Money::new(self.0 - rhs.0)
    }
}

impl Sub<&Money> for &Money {
    type Output = Money;
    fn sub(self, rhs: &Money) -> Money {
        Money::new(self.0 - rhs.0)
    }
}

impl SubAssign for Money {
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

impl Neg for Money {
    type Output = Money;
    fn neg(self) -> Money {
        Money::new(-self.0)
    }
}

impl Mul<Percentage> for Money {
    type Output = Money;
    fn mul(self, rhs: Percentage) -> Money {
        Money::new((self.0 * rhs.0) / Decimal::from(100))
    }
}

impl Mul<&Percentage> for Money {
    type Output = Money;
    fn mul(self, rhs: &Percentage) -> Money {
        Money::new((self.0 * rhs.0) / Decimal::from(100))
    }
}

impl Mul<Percentage> for &Money {
    type Output = Money;
    fn mul(self, rhs: Percentage) -> Money {
        Money::new((self.0 * rhs.0) / Decimal::from(100))
    }
}

impl Mul<&Percentage> for &Money {
    type Output = Money;
    fn mul(self, rhs: &Percentage) -> Money {
        Money::new((self.0 * rhs.0) / Decimal::from(100))
    }
}

impl Mul<Decimal> for Money {
    type Output = Money;
    fn mul(self, rhs: Decimal) -> Money {
        Money::new(self.0 * rhs)
    }
}

impl Div<Decimal> for Money {
    type Output = Money;
    fn div(self, rhs: Decimal) -> Money {
        Money::new(self.0 / rhs)
    }
}

impl Div<Units> for Money {
    type Output = Nav;
    fn div(self, rhs: Units) -> Nav {
        Nav::new(self.0 / rhs.0)
    }
}

impl Div<Money> for Money {
    type Output = Decimal;
    fn div(self, rhs: Money) -> Decimal {
        self.0 / rhs.0
    }
}

impl std::iter::Sum for Money {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Money::ZERO, |acc, m| acc + m)
    }
}

impl<'a> std::iter::Sum<&'a Money> for Money {
    fn sum<I: Iterator<Item = &'a Self>>(iter: I) -> Self {
        iter.fold(Money::ZERO, |acc, m| acc + *m)
    }
}

/// Units represents mutual fund or stock share count rounded to 4 decimal places.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default, TS,
)]
#[serde(from = "Decimal", into = "Decimal")]
#[ts(type = "number")]
pub struct Units(Decimal);

impl Units {
    /// Number of decimal places for holding units (4 decimal places).
    pub const PRECISION: u32 = 4;
    /// Constant zero units instance.
    pub const ZERO: Units = Units(Decimal::ZERO);

    /// Creates a new `Units` instance rounded to 4 decimal places using Banker's rounding (`MidpointNearestEven`).
    pub fn new(amount: Decimal) -> Self {
        Self(amount.round_dp_with_strategy(Self::PRECISION, RoundingStrategy::MidpointNearestEven))
    }

    /// Returns a zero-value `Units` instance.
    pub fn zero() -> Self {
        Self::ZERO
    }

    /// Borrows the underlying `Decimal` value.
    pub fn as_decimal(&self) -> &Decimal {
        &self.0
    }

    /// Consumes and converts into the underlying `Decimal` value.
    pub fn to_decimal(self) -> Decimal {
        self.0
    }

    /// Returns `true` if the unit count is zero.
    pub fn is_zero(&self) -> bool {
        self.0.is_zero()
    }

    /// Returns `true` if the unit count is strictly positive (> 0).
    pub fn is_positive(&self) -> bool {
        self.0.is_sign_positive() && !self.0.is_zero()
    }

    /// Returns `true` if the unit count is strictly negative (< 0).
    pub fn is_negative(&self) -> bool {
        self.0.is_sign_negative()
    }

    /// Returns the absolute value of the units.
    pub fn abs(&self) -> Self {
        Self(self.0.abs())
    }
}

impl Deref for Units {
    type Target = Decimal;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Display for Units {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{:.4}", self.0)
    }
}

impl FromStr for Units {
    type Err = PortfolioError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Decimal::from_str(s.trim())
            .map(Units::new)
            .map_err(|e| PortfolioError::ParseError(e.to_string()))
    }
}

impl From<Decimal> for Units {
    fn from(d: Decimal) -> Self {
        Units::new(d)
    }
}

impl From<Units> for Decimal {
    fn from(u: Units) -> Self {
        u.0
    }
}

impl From<&Units> for Decimal {
    fn from(u: &Units) -> Self {
        u.0
    }
}

impl Add for Units {
    type Output = Units;
    fn add(self, rhs: Self) -> Units {
        Units::new(self.0 + rhs.0)
    }
}

impl Add<&Units> for Units {
    type Output = Units;
    fn add(self, rhs: &Units) -> Units {
        Units::new(self.0 + rhs.0)
    }
}

impl Add<Units> for &Units {
    type Output = Units;
    fn add(self, rhs: Units) -> Units {
        Units::new(self.0 + rhs.0)
    }
}

impl Add<&Units> for &Units {
    type Output = Units;
    fn add(self, rhs: &Units) -> Units {
        Units::new(self.0 + rhs.0)
    }
}

impl AddAssign for Units {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl Sub for Units {
    type Output = Units;
    fn sub(self, rhs: Self) -> Units {
        Units::new(self.0 - rhs.0)
    }
}

impl Sub<&Units> for Units {
    type Output = Units;
    fn sub(self, rhs: &Units) -> Units {
        Units::new(self.0 - rhs.0)
    }
}

impl Sub<Units> for &Units {
    type Output = Units;
    fn sub(self, rhs: Units) -> Units {
        Units::new(self.0 - rhs.0)
    }
}

impl Sub<&Units> for &Units {
    type Output = Units;
    fn sub(self, rhs: &Units) -> Units {
        Units::new(self.0 - rhs.0)
    }
}

impl SubAssign for Units {
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

impl Neg for Units {
    type Output = Units;
    fn neg(self) -> Units {
        Units::new(-self.0)
    }
}

impl Mul<Nav> for Units {
    type Output = Money;
    fn mul(self, rhs: Nav) -> Money {
        Money::new(self.0 * rhs.0)
    }
}

impl Mul<&Nav> for Units {
    type Output = Money;
    fn mul(self, rhs: &Nav) -> Money {
        Money::new(self.0 * rhs.0)
    }
}

impl Mul<Nav> for &Units {
    type Output = Money;
    fn mul(self, rhs: Nav) -> Money {
        Money::new(self.0 * rhs.0)
    }
}

impl Mul<&Nav> for &Units {
    type Output = Money;
    fn mul(self, rhs: &Nav) -> Money {
        Money::new(self.0 * rhs.0)
    }
}

impl Mul<Decimal> for Units {
    type Output = Units;
    fn mul(self, rhs: Decimal) -> Units {
        Units::new(self.0 * rhs)
    }
}

impl Div<Decimal> for Units {
    type Output = Units;
    fn div(self, rhs: Decimal) -> Units {
        Units::new(self.0 / rhs)
    }
}

impl Div<Units> for Units {
    type Output = Result<Decimal, PortfolioError>;
    fn div(self, rhs: Units) -> Self::Output {
        if rhs.0.is_zero() {
            Err(PortfolioError::DivisionByZero)
        } else {
            Ok(self.0 / rhs.0)
        }
    }
}

impl Div<&Units> for Units {
    type Output = Result<Decimal, PortfolioError>;
    fn div(self, rhs: &Units) -> Self::Output {
        self / *rhs
    }
}

impl Div<Units> for &Units {
    type Output = Result<Decimal, PortfolioError>;
    fn div(self, rhs: Units) -> Self::Output {
        *self / rhs
    }
}

impl Div<&Units> for &Units {
    type Output = Result<Decimal, PortfolioError>;
    fn div(self, rhs: &Units) -> Self::Output {
        *self / *rhs
    }
}

impl std::iter::Sum for Units {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Units::ZERO, |acc, u| acc + u)
    }
}

impl<'a> std::iter::Sum<&'a Units> for Units {
    fn sum<I: Iterator<Item = &'a Self>>(iter: I) -> Self {
        iter.fold(Units::ZERO, |acc, u| acc + *u)
    }
}

/// Nav represents the Net Asset Value per unit rounded to 4 decimal places.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default, TS,
)]
#[serde(from = "Decimal", into = "Decimal")]
#[ts(type = "number")]
pub struct Nav(Decimal);

impl Nav {
    /// Number of decimal places for NAV values (4 decimal places).
    pub const PRECISION: u32 = 4;
    /// Constant zero NAV instance.
    pub const ZERO: Nav = Nav(Decimal::ZERO);

    /// Creates a new `Nav` instance rounded to 4 decimal places using Banker's rounding (`MidpointNearestEven`).
    pub fn new(val: Decimal) -> Self {
        Self(val.round_dp_with_strategy(Self::PRECISION, RoundingStrategy::MidpointNearestEven))
    }

    /// Returns a zero-value `Nav` instance.
    pub fn zero() -> Self {
        Self::ZERO
    }

    /// Borrows the underlying `Decimal` value.
    pub fn as_decimal(&self) -> &Decimal {
        &self.0
    }

    /// Consumes and converts into the underlying `Decimal` value.
    pub fn to_decimal(self) -> Decimal {
        self.0
    }

    /// Returns `true` if the NAV is zero.
    pub fn is_zero(&self) -> bool {
        self.0.is_zero()
    }

    /// Returns `true` if the NAV is strictly positive (> 0).
    pub fn is_positive(&self) -> bool {
        self.0.is_sign_positive() && !self.0.is_zero()
    }

    /// Returns `true` if the NAV is strictly negative (< 0).
    pub fn is_negative(&self) -> bool {
        self.0.is_sign_negative()
    }
}

impl Deref for Nav {
    type Target = Decimal;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Display for Nav {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{:.4}", self.0)
    }
}

impl FromStr for Nav {
    type Err = PortfolioError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Decimal::from_str(s.trim())
            .map(Nav::new)
            .map_err(|e| PortfolioError::ParseError(e.to_string()))
    }
}

impl From<Decimal> for Nav {
    fn from(d: Decimal) -> Self {
        Nav::new(d)
    }
}

impl From<Nav> for Decimal {
    fn from(n: Nav) -> Self {
        n.0
    }
}

impl From<&Nav> for Decimal {
    fn from(n: &Nav) -> Self {
        n.0
    }
}

impl Mul<Units> for Nav {
    type Output = Money;
    fn mul(self, rhs: Units) -> Money {
        Money::new(self.0 * rhs.0)
    }
}

impl Mul<&Units> for Nav {
    type Output = Money;
    fn mul(self, rhs: &Units) -> Money {
        Money::new(self.0 * rhs.0)
    }
}

impl Mul<Units> for &Nav {
    type Output = Money;
    fn mul(self, rhs: Units) -> Money {
        Money::new(self.0 * rhs.0)
    }
}

impl Mul<&Units> for &Nav {
    type Output = Money;
    fn mul(self, rhs: &Units) -> Money {
        Money::new(self.0 * rhs.0)
    }
}

/// Percentage represents a percentage value (e.g. 15.5 for 15.5%).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default, TS,
)]
#[serde(transparent)]
#[ts(type = "number")]
pub struct Percentage(Decimal);

impl Percentage {
    /// Constant zero percentage instance.
    pub const ZERO: Percentage = Percentage(Decimal::ZERO);

    /// Constructs a `Percentage` directly from a percentage value (e.g. 15.5 for 15.5%).
    pub fn from_percentage(pct: Decimal) -> Self {
        Self(pct)
    }

    /// Constructs a `Percentage` from a fraction (e.g. 0.155 becomes 15.5%).
    pub fn from_fraction(fraction: Decimal) -> Self {
        Self(fraction * Decimal::from(100))
    }

    /// Computes percentage from a ratio (`numerator / denominator * 100`).
    /// Returns `Err(PortfolioError::DivisionByZero)` if denominator is zero.
    pub fn from_ratio(numerator: Decimal, denominator: Decimal) -> Result<Self, PortfolioError> {
        if denominator.is_zero() {
            return Err(PortfolioError::DivisionByZero);
        }
        Ok(Self((numerator / denominator) * Decimal::from(100)))
    }

    /// Returns the percentage as a decimal value (e.g. 15.5).
    pub fn as_percentage(&self) -> Decimal {
        self.0
    }

    /// Borrows the internal decimal representation.
    pub fn as_decimal(&self) -> &Decimal {
        &self.0
    }

    /// Consumes and returns the internal decimal representation.
    pub fn to_decimal(self) -> Decimal {
        self.0
    }

    /// Converts the percentage into its fractional decimal value (e.g. 15.5% becomes 0.155).
    pub fn as_fraction(&self) -> Decimal {
        self.0 / Decimal::from(100)
    }
}

impl Deref for Percentage {
    type Target = Decimal;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Display for Percentage {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}%", self.0)
    }
}

impl FromStr for Percentage {
    type Err = PortfolioError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        let cleaned = trimmed.strip_suffix('%').unwrap_or(trimmed).trim();
        Decimal::from_str(cleaned)
            .map(Percentage::from_percentage)
            .map_err(|e| PortfolioError::ParseError(e.to_string()))
    }
}

impl From<Decimal> for Percentage {
    fn from(d: Decimal) -> Self {
        Percentage::from_percentage(d)
    }
}

impl From<Percentage> for Decimal {
    fn from(p: Percentage) -> Self {
        p.0
    }
}

impl From<&Percentage> for Decimal {
    fn from(p: &Percentage) -> Self {
        p.0
    }
}

impl Mul<Money> for Percentage {
    type Output = Money;
    fn mul(self, rhs: Money) -> Money {
        rhs * self
    }
}

impl Mul<&Money> for Percentage {
    type Output = Money;
    fn mul(self, rhs: &Money) -> Money {
        *rhs * self
    }
}

impl Mul<Money> for &Percentage {
    type Output = Money;
    fn mul(self, rhs: Money) -> Money {
        rhs * *self
    }
}

impl Mul<&Money> for &Percentage {
    type Output = Money;
    fn mul(self, rhs: &Money) -> Money {
        *rhs * *self
    }
}

/// Strongly-typed Permanent Account Number (PAN) with Indian ITD validation.
/// Format: exactly 10 characters `^[A-Z]{5}[0-9]{4}[A-Z]$`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, TS)]
#[ts(type = "string")]
pub struct Pan(String);

impl Pan {
    /// Validates and constructs a strongly-typed `Pan`.
    ///
    /// Must be exactly 10 characters conforming to statutory format `[A-Z]{5}[0-9]{4}[A-Z]`.
    pub fn new(s: impl AsRef<str>) -> Result<Self, PortfolioError> {
        let input = s.as_ref();
        let raw = input.trim();
        if raw.len() != 10 {
            return Err(PortfolioError::InvalidPan(input.to_string()));
        }

        let bytes = raw.as_bytes();
        // First 5 characters: ASCII uppercase letters [A-Z]
        for &b in &bytes[0..5] {
            if !b.is_ascii_uppercase() {
                return Err(PortfolioError::InvalidPan(input.to_string()));
            }
        }
        // Next 4 characters: ASCII digits [0-9]
        for &b in &bytes[5..9] {
            if !b.is_ascii_digit() {
                return Err(PortfolioError::InvalidPan(input.to_string()));
            }
        }
        // Last 1 character: ASCII uppercase letter [A-Z]
        if !bytes[9].is_ascii_uppercase() {
            return Err(PortfolioError::InvalidPan(input.to_string()));
        }

        Ok(Self(raw.to_string()))
    }

    /// Returns the underlying PAN string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Deref for Pan {
    type Target = str;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Display for Pan {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for Pan {
    type Err = PortfolioError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

impl Serialize for Pan {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Pan {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        Self::new(&s).map_err(serde::de::Error::custom)
    }
}

/// Canonicalizes a raw mutual fund folio string into a standardized format.
///
/// 1. Trims leading and trailing whitespace.
/// 2. If empty, falls back to `"DEFAULT-FOLIO"`.
/// 3. Strips all internal ASCII whitespace (e.g. `"10101010 / 05"` -> `"10101010/05"`).
/// 4. Uppercases all ASCII alphanumeric characters for case-insensitive determinism.
/// 5. Strips redundant zero sub-account suffixes: if the folio ends with `"/0"`, `"/00"`, etc.,
///    it strips the zero suffix so that `"99999999999/0"` resolves to `"99999999999"`.
pub fn canonicalize_folio_number(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "DEFAULT-FOLIO".to_string();
    }

    let no_spaces: String = trimmed
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect::<String>()
        .to_ascii_uppercase();

    if no_spaces.is_empty() || no_spaces == "DEFAULT-FOLIO" {
        return "DEFAULT-FOLIO".to_string();
    }

    // Strip trailing zero sub-account suffix (e.g. "/0", "/00")
    if let Some((base, suffix)) = no_spaces.rsplit_once('/')
        && !base.is_empty()
        && !suffix.is_empty()
        && suffix.chars().all(|c| c == '0')
    {
        return base.to_string();
    }

    no_spaces
}

/// Extracts the base folio number (the account identifier before any sub-account slash).
pub fn extract_folio_base(raw: &str) -> String {
    let canonical = canonicalize_folio_number(raw);
    canonical.split('/').next().unwrap_or("").to_string()
}

/// Strongly-typed mutual fund or brokerage folio number.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, TS)]
#[ts(type = "string")]
pub struct FolioNumber(String);

impl FolioNumber {
    /// Validates and constructs a strongly-typed `FolioNumber`.
    ///
    /// Must be non-empty ASCII printable text without control characters or angle brackets.
    pub fn new(s: impl AsRef<str>) -> Result<Self, PortfolioError> {
        let input = s.as_ref();
        let raw = input.trim();
        if raw.is_empty() {
            return Err(PortfolioError::InvalidFolio(input.to_string()));
        }

        // Must be ASCII printable without control chars or angle brackets
        for c in raw.chars() {
            if !c.is_ascii() || c.is_ascii_control() || c == '<' || c == '>' {
                return Err(PortfolioError::InvalidFolio(input.to_string()));
            }
        }

        let canonical = canonicalize_folio_number(raw);
        Ok(Self(canonical))
    }

    /// Extracts the canonical base folio number by stripping sub-account suffixes after '/'
    /// and trimming whitespace (e.g. "10101010 / 05" -> "10101010").
    pub fn base_number(&self) -> &str {
        self.0.split('/').next().unwrap_or("").trim()
    }

    /// Returns the underlying folio number string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Normalizes a raw folio number by collapsing whitespace around slashes (e.g. `14751338 / 05` -> `14751338/05`)
    /// and stripping registrar check-digit `/0` or `/00` suffixes (e.g. `577329058171 / 0` -> `577329058171`).
    pub fn canonical_format(s: &str) -> String {
        canonicalize_folio_number(s)
    }
}

impl Deref for FolioNumber {
    type Target = str;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Display for FolioNumber {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for FolioNumber {
    type Err = PortfolioError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

impl Serialize for FolioNumber {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for FolioNumber {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        Self::new(&s).map_err(serde::de::Error::custom)
    }
}

/// Strongly-typed International Securities Identification Number (ISIN).
/// Format: exactly 12 characters `^[A-Z]{2}[A-Z0-9]{10}$`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, TS)]
#[ts(type = "string")]
pub struct Isin(String);

impl Isin {
    /// Validates and constructs a strongly-typed `Isin`.
    ///
    /// Must be exactly 12 uppercase ASCII alphanumeric characters starting with 2-letter country code.
    pub fn new(s: impl AsRef<str>) -> Result<Self, PortfolioError> {
        let input = s.as_ref();
        let raw = input.trim();
        if raw.len() != 12 {
            return Err(PortfolioError::InvalidIsin(input.to_string()));
        }

        let bytes = raw.as_bytes();
        // First 2 characters: uppercase ASCII letters (country code)
        if !bytes[0].is_ascii_uppercase() || !bytes[1].is_ascii_uppercase() {
            return Err(PortfolioError::InvalidIsin(input.to_string()));
        }

        // Remaining 10 characters: uppercase ASCII alphanumeric
        for &b in &bytes[2..12] {
            if !b.is_ascii_uppercase() && !b.is_ascii_digit() {
                return Err(PortfolioError::InvalidIsin(input.to_string()));
            }
        }

        Ok(Self(raw.to_string()))
    }

    /// Returns the underlying ISIN string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the 2-letter ISO country code prefix of the ISIN (e.g. "IN" or "US").
    pub fn country_code(&self) -> &str {
        &self.0[0..2]
    }
}

impl Deref for Isin {
    type Target = str;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Display for Isin {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for Isin {
    type Err = PortfolioError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

impl Serialize for Isin {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Isin {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        Self::new(&s).map_err(serde::de::Error::custom)
    }
}

/// Asset types supported in portfolio tracker matching PostgreSQL enum `AssetType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[ts(export_to = "AssetType.ts")]
pub enum AssetType {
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

impl AssetType {
    /// Maps the domain asset enum to the allocation-free decision kernel enum.
    fn decision_kind(self) -> portfolio_exact::decision::AssetKind {
        match self {
            AssetType::MutualFund => portfolio_exact::decision::AssetKind::MutualFund,
            AssetType::Stock => portfolio_exact::decision::AssetKind::Stock,
            AssetType::FixedDeposit => portfolio_exact::decision::AssetKind::FixedDeposit,
            AssetType::Epf => portfolio_exact::decision::AssetKind::Epf,
            AssetType::Ppf => portfolio_exact::decision::AssetKind::Ppf,
            AssetType::Sgb => portfolio_exact::decision::AssetKind::Sgb,
            AssetType::PhysicalGold => portfolio_exact::decision::AssetKind::PhysicalGold,
        }
    }

    /// Returns `true` if this asset class is classified as pure equity shares.
    pub fn is_equity(&self) -> bool {
        self.decision_kind().is_equity()
    }

    /// Returns `true` if this asset class represents alternative investments (debt, provident fund, gold).
    pub fn is_alternative(&self) -> bool {
        self.decision_kind().is_alternative()
    }

    /// Returns `true` if this asset class is precious metal gold (SGB or Physical Gold).
    pub fn is_gold(&self) -> bool {
        self.decision_kind().is_gold()
    }

    /// Returns the canonical uppercase string representation matching backend/database enums.
    pub fn as_str(&self) -> &'static str {
        match self {
            AssetType::MutualFund => "MUTUAL_FUND",
            AssetType::Stock => "STOCK",
            AssetType::FixedDeposit => "FIXED_DEPOSIT",
            AssetType::Epf => "EPF",
            AssetType::Ppf => "PPF",
            AssetType::Sgb => "SGB",
            AssetType::PhysicalGold => "PHYSICAL_GOLD",
        }
    }
}

impl Display for AssetType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for AssetType {
    type Err = PortfolioError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let clean = s.trim().to_uppercase();
        match clean.as_str() {
            "MUTUAL_FUND" | "MUTUALFUND" => Ok(AssetType::MutualFund),
            "STOCK" => Ok(AssetType::Stock),
            "FIXED_DEPOSIT" | "FIXEDDEPOSIT" | "FD" => Ok(AssetType::FixedDeposit),
            "EPF" => Ok(AssetType::Epf),
            "PPF" => Ok(AssetType::Ppf),
            "SGB" => Ok(AssetType::Sgb),
            "PHYSICAL_GOLD" | "PHYSICALGOLD" | "GOLD" => Ok(AssetType::PhysicalGold),
            _ => Err(PortfolioError::ParseError(format!(
                "Unknown asset type: {s}"
            ))),
        }
    }
}

#[cfg(test)]
mod legacy_coverage_tests {
    use super::*;

    #[test]
    fn parse_errors_and_sum_and_zero_helpers() {
        assert!("not-a-money".parse::<Money>().is_err());
        assert!("not-a-units".parse::<Units>().is_err());
        assert!("not-a-nav".parse::<Nav>().is_err());
        assert!("not-a-percentage".parse::<Percentage>().is_err());
        assert!(Pan::new("ABCDE1234F").is_ok());
        assert!(Pan::new("ABCDE12X4F").is_err());
        assert!("ABCDE1234F".parse::<FolioNumber>().is_ok());
        assert!("INE002A01018".parse::<Isin>().is_ok());
        assert_eq!(AssetType::MutualFund.to_string(), "MUTUAL_FUND");
        assert_eq!(Money::zero(), Money::ZERO);
        assert_eq!(Units::zero(), Units::ZERO);
        assert_eq!(Nav::zero(), Nav::ZERO);
        assert!(Nav::ZERO.is_zero());
        assert!(Nav::new(Decimal::from(-1)).is_negative());
        let money = [Money::new(Decimal::from(1)), Money::new(Decimal::from(2))];
        assert_eq!(money.iter().sum::<Money>(), Money::new(Decimal::from(3)));
        let units = [Units::new(Decimal::from(1)), Units::new(Decimal::from(2))];
        assert_eq!(units.iter().sum::<Units>(), Units::new(Decimal::from(3)));
        assert!(Units::ZERO.is_zero());
        assert!(Units::new(Decimal::from(-1)).is_negative());
    }

    #[test]
    fn rounding_matches_portfolio_exact_bankers_rounding() {
        // Explicit half-to-even ties (positive and negative) at Money (2dp), Units (4dp), Nav (4dp).
        for (raw_str, expected_money, expected_units) in [
            ("1.005", "1.00", "1.0050"),
            ("1.015", "1.02", "1.0150"),
            ("-1.005", "-1.00", "-1.0050"),
            ("-1.015", "-1.02", "-1.0150"),
            ("0.00005", "0.00", "0.0000"),
            ("0.00015", "0.00", "0.0002"),
            ("-0.00005", "0.00", "0.0000"),
            ("-0.00015", "0.00", "-0.0002"),
        ] {
            let d = Decimal::from_str_exact(raw_str).unwrap();
            assert_eq!(
                Money::new(d).to_decimal(),
                Decimal::from_str_exact(expected_money).unwrap()
            );
            assert_eq!(
                Units::new(d).to_decimal(),
                Decimal::from_str_exact(expected_units).unwrap()
            );
            assert_eq!(
                Nav::new(d).to_decimal(),
                Decimal::from_str_exact(expected_units).unwrap()
            );
        }

        // Seeded randomized parity check against portfolio_exact::arithmetic::round_div_nearest_even.
        let mut state: u64 = 0x5EED_CAFE_1234_5678;
        for _ in 0..256 {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let num = ((state >> 16) as i32) as i128;
            let raw_dec = Decimal::from_i128_with_scale(num, 6);

            let expected_paise =
                portfolio_exact::arithmetic::round_div_nearest_even(num, 10_000).unwrap();
            assert_eq!(
                Money::new(raw_dec).to_decimal(),
                Decimal::from_i128_with_scale(expected_paise, 2)
            );

            let expected_4dp =
                portfolio_exact::arithmetic::round_div_nearest_even(num, 100).unwrap();
            let expected_4dp_dec = Decimal::from_i128_with_scale(expected_4dp, 4);
            assert_eq!(Units::new(raw_dec).to_decimal(), expected_4dp_dec);
            assert_eq!(Nav::new(raw_dec).to_decimal(), expected_4dp_dec);
        }
    }
}
