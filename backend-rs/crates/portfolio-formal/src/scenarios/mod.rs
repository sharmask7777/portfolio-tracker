#![cfg(kani)]
//! Kani scenario adapters for `portfolio-exact` kernels.

/// Cross-domain mock/parity/defensive adapters composed from exact kernels.
pub mod cross_domain;
/// Fixed-buffer FIFO adapters and bounded conservation/order properties.
pub mod holdings;
/// Performance, post-tax, drag, and XIRR guardrail adapters/properties.
pub mod performance;
/// Pure decision adapters for registered scenario harnesses.
pub mod tax;
/// Pure adapters for tax loss set-off, advance tax, ITR, ELSS, and exit-load scenarios.
pub mod tax_rules;
/// Granular timeline checkpoint-policy adapter.
pub mod timeline;
/// X-Ray overlap, allocation, and security-master adapters/properties.
pub mod xray;
