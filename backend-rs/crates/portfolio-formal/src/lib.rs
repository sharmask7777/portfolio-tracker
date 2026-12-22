//! Kani verification harnesses for Portfolio Tracker.
//!
//! Every harness module is gated behind `#[cfg(kani)]`, so normal workspace
//! builds contain no verification code.

#![forbid(unsafe_code)]

// Keep the `portfolio-exact` dependency live for Cargo's unused-dependency
// check in regular builds; all harness usage lives behind `cfg(kani)`.
#[cfg(not(kani))]
use portfolio_exact as _;

#[cfg(kani)]
mod arithmetic_harness;
