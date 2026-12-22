//! Kani verification harnesses for Portfolio Tracker.
//!
//! Every harness module is gated behind `#[cfg(kani)]`, so normal workspace
//! builds contain no verification code.

#![forbid(unsafe_code)]

// Keep the `portfolio-exact` and `portfolio-core` dependencies live for Cargo's
// unused-dependency check in regular builds; all harness usage lives behind `cfg(kani)`.
#[cfg(not(kani))]
use portfolio_core as _;
#[cfg(not(kani))]
use portfolio_exact as _;

#[cfg(kani)]
extern crate self as portfolio_formal;

#[cfg(kani)]
mod arithmetic_harness;
#[cfg(kani)]
mod generated_scenarios;
#[cfg(kani)]
mod scenarios;
