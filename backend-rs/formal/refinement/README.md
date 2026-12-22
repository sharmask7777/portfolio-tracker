# Refinement Corpus

The refinement corpus ties the Lean models to the Rust `portfolio-exact` kernels on the
same inputs. For every case, the Rust kernel is executed, its output is flattened with
the encoding below, and Lean proves `encode (model inputs) = rustObservation` by kernel
reduction. A disagreement fails the Lean build; a stale result file fails the staleness
gate in `backend-rs/scripts/verify-formal.sh`.

## Observation Encoding

Both sides flatten results into `List Int` with identical rules:

| Value | Encoding |
| :--- | :--- |
| `Int` | the value itself |
| `Bool` | `0` or `1` |
| `Option α` | `0` when `none`, `1, value…` when `some` |
| enum | the 1-based ordinal through an **explicit `match` on both sides** (never a Rust discriminant) |
| struct | fields in declaration order |
| list | length, then each element in order |
| `Result` | never encoded: the corpus only contains in-domain cases that must be `Ok` |

The Rust runner asserts every case returns `Ok` and aborts naming the case otherwise;
error paths stay covered by the kernels' unit tests.

## Files

- `vectors.json` – the corpus (ids, kernel, inputs), generated deterministically by
  `scripts/formal/generate_refinement_vectors.py`.
- `rust_results.txt` – one `REFINE|<id>|<observation>,…` line per case, produced by
  `cargo test -p portfolio-exact --test refinement_runner -- --ignored --nocapture`.
- `../lean/PortfolioSpec/Generated/RefinementVectors.lean` and `Refinement.lean` –
  generated from the vectors and the Rust results by
  `scripts/formal/generate_refinement_lean.py`.

Regenerate after any kernel or vector change:

```bash
python3 scripts/formal/generate_refinement_vectors.py
(cd backend-rs && cargo test -p portfolio-exact --test refinement_runner -- --ignored --nocapture) \
  | grep '^REFINE|' | sort > backend-rs/formal/refinement/rust_results.txt
python3 scripts/formal/generate_refinement_lean.py --emit
```

`--check` on both generators, plus the staleness gate, enforce that the committed files match.
