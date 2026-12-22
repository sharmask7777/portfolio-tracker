//! Pure exact-arithmetic kernels for Portfolio Tracker.
//!
//! This crate is synchronous and Zero-I/O with `#![forbid(unsafe_code)]`. It
//! intentionally has no `rust_decimal`, `chrono`, `serde`, async, filesystem,
//! or environment dependencies so that production kernels can also be verified
//! with Kani within a tight time budget.

#![forbid(unsafe_code)]
#![deny(clippy::cognitive_complexity)]
#![deny(clippy::too_many_arguments)]
#![deny(clippy::fn_params_excessive_bools)]

/// Exact integer and rational arithmetic kernels with banker's rounding.
pub mod arithmetic;
/// Civil-date arithmetic and statutory date tables.
pub mod date;
/// Allocation-free classification, parser, insight, and profile decisions.
pub mod decision;
/// Fixed-buffer FIFO lot replay and holdings balance kernels.
pub mod fifo;
/// Exact performance ratios, post-tax values, cash flows, and XIRR guards.
pub mod performance;
/// Generated statutory constants; edit the JSON source instead.
pub mod statutory_generated;
/// Statutory tax classification and grandfathering kernels.
pub mod tax;
/// Granular timeline checkpoint-policy predicates over civil dates.
pub mod timeline;
/// Exact X-Ray overlap, allocation, and catalog decision kernels.
pub mod xray;
