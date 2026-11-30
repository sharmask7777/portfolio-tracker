"""CLI-Anything Portfolio Tracker Harness.

Agent-native command-line interface for financial computations, statutory tax,
and portfolio planning with REPL and JSON output.
"""

import json
import os
import sys
import click
from pathlib import Path
from typing import Optional

from cli_anything.portfolio.core.backend import invoke_portfolio_cli
from cli_anything.portfolio.core.session import PortfolioSession
from cli_anything.portfolio.utils.repl_skin import ReplSkin

_active_session: Optional[PortfolioSession] = None
_repl_mode = False

def get_session() -> Optional[PortfolioSession]:
    return _active_session

@click.group(invoke_without_command=True)
@click.option("--json", "use_json", is_flag=True, default=False, help="Output as machine-readable JSON")
@click.option("--session", "session_path", type=str, default=None, help="Path to session state file")
@click.option("--dry-run", "dry_run", is_flag=True, default=False, help="Run command without persisting changes")
@click.pass_context
def cli(ctx, use_json, session_path, dry_run):
    """Agent-native CLI for portfolio calculations, tax, and invariants."""
    global _active_session
    if session_path and os.path.exists(session_path):
        _active_session = PortfolioSession.load(session_path)

    ctx.ensure_object(dict)
    ctx.obj["use_json"] = use_json
    ctx.obj["session_path"] = session_path
    ctx.obj["dry_run"] = dry_run

    if ctx.invoked_subcommand is None:
        ctx.invoke(repl_cmd)

@cli.result_callback()
def auto_save_on_exit(result, use_json, session_path, dry_run, **kwargs):
    """Auto-save session after one-shot mutations unless --dry-run is set."""
    if _repl_mode or dry_run:
        return
    sess = get_session()
    if sess and sess._modified and sess.path:
        try:
            sess.save_session()
        except Exception as e:
            click.echo(f"Warning: Auto-save failed: {e}", err=True)

# ============================================================================
# Tax Subcommands
# ============================================================================

@cli.group()
def tax():
    """Statutory Indian capital gains tax commands (Budget 2024, Sec 112A)."""
    pass

@tax.command("compute")
@click.option("--lots", type=click.Path(exists=True), help="Path to realized gain lots JSON")
@click.option("--golden-vector", help="Golden vector ID from golden_tax_vectors.json")
@click.option("--fy", default="2024-25", help="Financial Year (e.g. 2024-25)")
@click.pass_context
def tax_compute(ctx, lots, golden_vector, fy):
    """Compute realized capital gains and Schedule CG Table F accruals."""
    args = ["tax", "compute", "--fy", fy]
    if lots:
        args.extend(["--lots", str(lots)])
    if golden_vector:
        args.extend(["--golden-vector", golden_vector])

    out = invoke_portfolio_cli(args, json_mode=ctx.obj["use_json"])
    if ctx.obj["use_json"]:
        click.echo(json.dumps(out, indent=2))
    else:
        click.echo(out.get("stdout", str(out)))

@tax.command("harvest")
@click.option("--threshold", default="125000", help="Section 112A annual exemption threshold")
@click.pass_context
def tax_harvest(ctx, threshold):
    """Run Section 112A tax-loss and tax harvesting simulation."""
    args = ["tax", "harvest", "--threshold", threshold]
    out = invoke_portfolio_cli(args, json_mode=ctx.obj["use_json"])
    if ctx.obj["use_json"]:
        click.echo(json.dumps(out, indent=2))
    else:
        click.echo(out.get("stdout", str(out)))

@tax.command("audit")
@click.option("--file", type=click.Path(exists=True), help="Path to golden_tax_vectors.json")
@click.pass_context
def tax_audit(ctx, file):
    """Audit all golden tax vectors against CBDT statutory rules."""
    args = ["tax", "audit-vectors"]
    if file:
        args.extend(["--file", str(file)])
    out = invoke_portfolio_cli(args, json_mode=ctx.obj["use_json"])
    if ctx.obj["use_json"]:
        click.echo(json.dumps(out, indent=2))
    else:
        click.echo(out.get("stdout", str(out)))

# ============================================================================
# Calc Subcommands
# ============================================================================

@cli.group()
def calc():
    """Performance, XIRR root-finding, and metrics commands."""
    pass

@calc.command("xirr")
@click.option("--flows", required=True, help="Cash flows JSON file or raw JSON array")
@click.pass_context
def calc_xirr(ctx, flows):
    """Calculate exact cash flow XIRR down to 10^-6 tolerance."""
    args = ["calc", "xirr", "--flows", flows]
    out = invoke_portfolio_cli(args, json_mode=ctx.obj["use_json"])
    if ctx.obj["use_json"]:
        click.echo(json.dumps(out, indent=2))
    else:
        click.echo(out.get("stdout", str(out)))

@calc.command("metrics")
@click.option("--invested", required=True, help="Invested capital amount in INR")
@click.option("--current", required=True, help="Current market value in INR")
@click.option("--days", type=int, default=None, help="Holding duration in calendar days")
@click.pass_context
def calc_metrics(ctx, invested, current, days):
    """Compute absolute returns and CAGR."""
    args = ["calc", "metrics", "--invested", invested, "--current", current]
    if days:
        args.extend(["--days", str(days)])
    out = invoke_portfolio_cli(args, json_mode=ctx.obj["use_json"])
    if ctx.obj["use_json"]:
        click.echo(json.dumps(out, indent=2))
    else:
        click.echo(out.get("stdout", str(out)))

# ============================================================================
# X-Ray Subcommands
# ============================================================================

@cli.group()
def xray():
    """Portfolio X-Ray, stock overlap, and look-through analytics."""
    pass

@xray.command("overlap")
@click.option("--fund-a", required=True, type=click.Path(exists=True), help="Fund A holdings JSON")
@click.option("--fund-b", required=True, type=click.Path(exists=True), help="Fund B holdings JSON")
@click.pass_context
def xray_overlap(ctx, fund_a, fund_b):
    """Compute pairwise stock overlap between two mutual funds."""
    args = ["xray", "overlap", "--fund-a", str(fund_a), "--fund-b", str(fund_b)]
    out = invoke_portfolio_cli(args, json_mode=ctx.obj["use_json"])
    if ctx.obj["use_json"]:
        click.echo(json.dumps(out, indent=2))
    else:
        click.echo(out.get("stdout", str(out)))

# ============================================================================
# CAS Subcommands
# ============================================================================

@cli.group()
def cas():
    """CAS statement parsing, validation, and de-identification."""
    pass

@cas.command("normalize")
@click.option("--desc", required=True, help="Raw CAS transaction description")
@click.pass_context
def cas_normalize(ctx, desc):
    """Normalize raw statement text to canonical uppercase transaction type."""
    args = ["cas", "normalize", "--desc", desc]
    out = invoke_portfolio_cli(args, json_mode=ctx.obj["use_json"])
    if ctx.obj["use_json"]:
        click.echo(json.dumps(out, indent=2))
    else:
        click.echo(out.get("stdout", str(out)))

@cas.command("anonymize")
@click.option("--input", "in_file", required=True, type=click.Path(exists=True), help="Input CAS JSON")
@click.option("--output", "out_file", required=True, type=click.Path(), help="Output sanitized JSON")
@click.pass_context
def cas_anonymize(ctx, in_file, out_file):
    """Strip PII and generate synthetic test fixture (Zero-PII compliant)."""
    args = ["cas", "anonymize", "--input", str(in_file), "--output", str(out_file)]
    out = invoke_portfolio_cli(args, json_mode=ctx.obj["use_json"])
    if ctx.obj["use_json"]:
        click.echo(json.dumps(out, indent=2))
    else:
        click.echo(out.get("stdout", str(out)))

@cas.command("validate")
@click.option("--input", "in_file", required=True, type=click.Path(exists=True), help="Input CAS statement JSON or transactions stream")
@click.pass_context
def cas_validate(ctx, in_file):
    """Validate CAS statement transaction integrity and PAN resolution invariants."""
    args = ["cas", "validate", "--input", str(in_file)]
    out = invoke_portfolio_cli(args, json_mode=ctx.obj["use_json"])
    if ctx.obj["use_json"]:
        click.echo(json.dumps(out, indent=2))
    else:
        click.echo(out.get("stdout", str(out)))

@cas.command("parse")
@click.option("--file", "file_path", required=True, type=click.Path(exists=True), help="Input CAS statement PDF or JSON")
@click.option("--password", "-p", default=None, help="Password for protected PDF")
@click.pass_context
def cas_parse(ctx, file_path, password):
    """Parse and validate CAS statement (PDF/JSON) with PAN resolution."""
    args = ["cas", "parse", "--file", str(file_path)]
    if password:
        args.extend(["--password", password])
    out = invoke_portfolio_cli(args, json_mode=ctx.obj["use_json"])
    if ctx.obj["use_json"]:
        click.echo(json.dumps(out, indent=2))
    else:
        click.echo(out.get("stdout", str(out)))

# ============================================================================
# Mock & Gate Subcommands
# ============================================================================

@cli.group()
def mock():
    """Canonical 10 synthetic mock portfolios inspection and export."""
    pass

@mock.command("list")
@click.pass_context
def mock_list(ctx):
    """List all 10 canonical synthetic mock portfolios."""
    out = invoke_portfolio_cli(["mock", "list"], json_mode=ctx.obj["use_json"])
    if ctx.obj["use_json"]:
        click.echo(json.dumps(out, indent=2))
    else:
        click.echo(out.get("stdout", str(out)))

@mock.command("verify")
@click.option("--scenario", type=int, default=None, help="Scenario ID (1-10) or all if omitted")
@click.pass_context
def mock_verify(ctx, scenario):
    """Verify invariant assertions across synthetic portfolios."""
    args = ["mock", "verify"]
    if scenario:
        args.extend(["--scenario", str(scenario)])
    out = invoke_portfolio_cli(args, json_mode=ctx.obj["use_json"])
    if ctx.obj["use_json"]:
        click.echo(json.dumps(out, indent=2))
    else:
        click.echo(out.get("stdout", str(out)))

@cli.group()
def gate():
    """Quality gatekeeper and repository invariant audits."""
    pass

@gate.command("all")
@click.pass_context
def gate_all(ctx):
    """Execute all invariant checks (Parity, Anti-PII, View Boundaries)."""
    out = invoke_portfolio_cli(["gate", "all"], json_mode=ctx.obj["use_json"])
    if ctx.obj["use_json"]:
        click.echo(json.dumps(out, indent=2))
    else:
        click.echo(out.get("stdout", str(out)))

# ============================================================================
# Session & REPL
# ============================================================================

@cli.group()
def session():
    """Stateful portfolio planning session with auto-save and undo/redo."""
    pass

@session.command("new")
@click.option("--name", required=True, help="Session name")
@click.option("--out", required=True, type=click.Path(), help="Output session state file")
@click.pass_context
def session_new(ctx, name, out):
    """Create a new portfolio session."""
    sess = PortfolioSession(name, out)
    sess.save_session()
    res = {"status": "SESSION_CREATED", "name": name, "path": out}
    if ctx.obj["use_json"]:
        click.echo(json.dumps(res, indent=2))
    else:
        click.echo(f"Created new session '{name}' at {out}")

@session.command("buy")
@click.option("--scheme", required=True, help="Mutual fund scheme or equity name")
@click.option("--units", required=True, type=float, help="Units purchased")
@click.option("--nav", required=True, type=float, help="NAV at purchase")
@click.option("--date", required=True, help="Purchase date (YYYY-MM-DD)")
@click.pass_context
def session_buy(ctx, scheme, units, nav, date):
    """Record purchase transaction."""
    sess = get_session()
    if not sess:
        click.echo("Error: No active session. Pass --session <file>", err=True)
        sys.exit(1)

    tx = sess.buy(scheme, units, nav, date)
    if not ctx.obj["dry_run"]:
        sess.save_session()

    res = {
        "action": "BUY",
        "status": "SIMULATION" if ctx.obj["dry_run"] else "APPLIED_AND_SAVED",
        "dry_run": ctx.obj["dry_run"],
        "transaction": tx,
    }
    if ctx.obj["use_json"]:
        click.echo(json.dumps(res, indent=2))
    else:
        click.echo(f"Purchased {units} units of {scheme} at ₹{nav} (₹{tx['amount']})")

@session.command("status")
@click.pass_context
def session_status(ctx):
    """View active holdings and status of current session."""
    sess = get_session()
    if not sess:
        click.echo("Error: No active session. Pass --session <file>", err=True)
        sys.exit(1)

    res = sess.status()
    if ctx.obj["use_json"]:
        click.echo(json.dumps(res, indent=2))
    else:
        click.echo(f"=== Session: {res['name']} ===")
        click.echo(f"Transactions: {res['total_transactions']}")
        for h in res["holdings"]:
            click.echo(f" - {h['scheme']}: {h['total_units']} units (Invested ₹{h['invested_amount']})")

@cli.command("repl")
@click.pass_context
def repl_cmd(ctx):
    """Start interactive terminal REPL."""
    global _repl_mode
    _repl_mode = True

    skin = ReplSkin("portfolio", version="0.1.0")
    skin.print_banner()

    while True:
        try:
            line = input(skin.prompt("portfolio")).strip()
            if not line:
                continue
            if line in ("exit", "quit", "q"):
                skin.print_goodbye()
                break
            if line == "help":
                skin.info("Available subcommands: tax, calc, xray, cas, mock, session, gate")
                continue
            
            # Delegate to click runner
            args = line.split()
            try:
                cli.main(args=args, standalone_mode=False)
            except Exception as e:
                skin.error(str(e))
        except (EOFError, KeyboardInterrupt):
            skin.print_goodbye()
            break

def main():
    cli()

if __name__ == "__main__":
    main()
