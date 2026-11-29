"""Backend wrapper for portfolio-cli native engine."""

import json
import os
import shutil
import subprocess
from pathlib import Path
from typing import Any, Dict, List, Optional

def find_portfolio_binary() -> str:
    """Locate the native portfolio-cli binary on PATH or in cargo workspace."""
    # 1. Environment override
    if "PORTFOLIO_CLI_PATH" in os.environ and os.path.exists(os.environ["PORTFOLIO_CLI_PATH"]):
        return os.environ["PORTFOLIO_CLI_PATH"]

    # 2. PATH resolution
    which_bin = shutil.which("portfolio-cli")
    if which_bin:
        return which_bin

    # 3. Workspace debug/release build
    repo_root = Path(__file__).resolve().parents[4]
    candidates = [
        repo_root / "backend-rs" / "target" / "release" / "portfolio-cli",
        repo_root / "backend-rs" / "target" / "debug" / "portfolio-cli",
    ]
    for c in candidates:
        if c.exists() and os.access(c, os.X_OK):
            return str(c)

    raise RuntimeError(
        "portfolio-cli executable not found! Build it with: "
        "(cd backend-rs && cargo build --release -p portfolio-cli)"
    )

def invoke_portfolio_cli(args: List[str], json_mode: bool = True) -> Dict[str, Any]:
    """Execute portfolio-cli with arguments and return parsed output."""
    binary = find_portfolio_binary()
    cmd = [binary]
    if json_mode and "--json" not in args:
        cmd.append("--json")
    cmd.extend(args)

    result = subprocess.run(
        cmd,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        check=False,
    )

    if result.returncode != 0 and not result.stdout:
        raise RuntimeError(f"portfolio-cli failed (exit {result.returncode}): {result.stderr.strip()}")

    stdout = result.stdout.strip()
    if json_mode:
        try:
            return json.loads(stdout)
        except json.JSONDecodeError:
            return {
                "exit_code": result.returncode,
                "stdout": stdout,
                "stderr": result.stderr.strip(),
            }
    else:
        return {
            "exit_code": result.returncode,
            "stdout": stdout,
            "stderr": result.stderr.strip(),
        }
