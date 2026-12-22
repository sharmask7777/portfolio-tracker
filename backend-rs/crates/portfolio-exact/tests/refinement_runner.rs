//! Emits refinement observations for the shared vector corpus.
//!
//! Run by `backend-rs/scripts/verify-formal.sh`; the output feeds
//! `scripts/formal/generate_refinement_lean.py`, which turns every observation
//! into a `by decide` Lean theorem about the matching model.

#![allow(clippy::expect_used, clippy::unwrap_used)]

include!("refinement_vectors.rs");

#[test]
#[ignore = "run by verify-formal.sh"]
fn emit_refinement_observations() {
    for (id, (num, den)) in ARITHMETIC_IDS.iter().zip(ARITHMETIC_CASES.iter()) {
        let result = portfolio_exact::arithmetic::round_div_nearest_even(*num, *den)
            .expect("refinement vectors must stay in the kernel domain");
        println!("REFINE|{id}|{result}");
    }
}
