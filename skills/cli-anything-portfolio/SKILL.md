---
name: cli-anything-portfolio
description: >-
  Agent-native CLI interface for Portfolio Tracker. Computes statutory capital gains
  tax (Budget 2024, Sec 112A, grandfathering), exact XIRR ($10^-6$), portfolio X-Ray
  stock overlap, CAS normalization/anonymization, mock scenarios, and stateful sessions.
---

# CLI-Anything Portfolio Tracker Harness

Agent-native CLI interface providing deterministic financial calculations, statutory tax accounting, and portfolio scenario modeling for AI agents.

## Quick Start

```bash
# 1. Statutory Tax Audit
cli-anything-portfolio --json tax audit

# 2. Capital Gains Computation
cli-anything-portfolio --json tax compute --golden-vector gf_01_sale_gt_fmv_gt_cost

# 3. High-Precision XIRR Root-Finding
cli-anything-portfolio --json calc xirr --flows '[{"date": "2023-01-01", "amount": "-100000"}, {"date": "2024-01-01", "amount": "115000"}]'

# 4. CAS Statement Normalization & Invariant Validation
cli-anything-portfolio --json cas normalize --desc "SIP REVERSAL - NIPPON INDIA SMALL CAP"
cli-anything-portfolio --json cas parse --file /path/to/statement.pdf --password "secret"
cli-anything-portfolio --json cas validate --input statement.json

# 5. Inspect 10 Synthetic Mock Portfolios
cli-anything-portfolio --json mock list

# 6. Run Repository Quality & Invariant Gatekeeper
cli-anything-portfolio --json gate all
```

## Stateful Planning Session (Auto-Save + Undo/Redo)

```bash
# Initialize planning session
cli-anything-portfolio --json session new --name "Retirement 2030" --out session.json

# Record purchase (auto-saved)
cli-anything-portfolio --json --session session.json session buy --scheme "Parag Parikh Flexi Cap" --units 100 --nav 50.0 --date 2024-01-01

# Inspect holdings
cli-anything-portfolio --json --session session.json session status

# Preview mutation without persisting
cli-anything-portfolio --json --session session.json --dry-run session sell --scheme "Parag Parikh Flexi Cap" --units 20 --nav 60.0 --date 2024-06-01

# Undo last change
cli-anything-portfolio --json --session session.json session undo
```

## Interactive REPL Shell

Launch the interactive REPL with unified terminal styling:

```bash
cli-anything-portfolio repl
```
