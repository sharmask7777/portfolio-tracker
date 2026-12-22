#![cfg(kani)]
//! Kani scenario adapters for `portfolio-exact` kernels.

/// Fixed-buffer FIFO adapters and bounded conservation/order properties.
pub mod holdings;
/// Pure decision adapters for registered scenario harnesses.
pub mod tax;
/// Pure adapters for tax loss set-off, advance tax, ITR, ELSS, and exit-load scenarios.
pub mod tax_rules;
