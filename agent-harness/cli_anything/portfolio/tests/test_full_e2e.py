"""End-to-end and subprocess CLI tests for cli-anything-portfolio."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import pytest

def _resolve_cli(name: str) -> str:
    path = shutil.which(name)
    if path:
        return path
    # Fallback to python module execution
    return sys.executable

class TestCLISubprocess:
    @classmethod
    def setup_class(cls):
        cls.cli_bin = _resolve_cli("cli-anything-portfolio")

    def _run_cli(self, args: list) -> subprocess.CompletedProcess:
        if self.cli_bin.endswith("python") or self.cli_bin.endswith("python3"):
            cmd = [self.cli_bin, "-m", "cli_anything.portfolio.portfolio_cli"] + args
        else:
            cmd = [self.cli_bin] + args

        return subprocess.run(
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=False,
        )

    def test_tax_audit_golden_vectors(self):
        proc = self._run_cli(["--json", "tax", "audit"])
        assert proc.returncode == 0, f"tax audit failed: {proc.stderr}"
        data = json.loads(proc.stdout)
        assert data["all_passed"] is True
        assert data["total_vectors"] == 10
        assert data["failed_vectors"] == 0

    def test_calc_xirr_precision(self):
        flows = json.dumps([
            {"date": "2023-01-01", "amount": "-100000"},
            {"date": "2024-01-01", "amount": "115000"}
        ])
        proc = self._run_cli(["--json", "calc", "xirr", "--flows", flows])
        assert proc.returncode == 0, f"calc xirr failed: {proc.stderr}"
        data = json.loads(proc.stdout)
        assert data["xirr_percentage"] == "15.00%"
        assert data["convergence"] == "CONVERGED_WITHIN_TOLERANCE"

    def test_cas_normalization(self):
        desc = "HDFC BALANCED ADVANTAGE FUND - SIP REVERSAL"
        proc = self._run_cli(["--json", "cas", "normalize", "--desc", desc])
        assert proc.returncode == 0
        data = json.loads(proc.stdout)
        assert data["canonical_type"] == "REVERSAL"

    def test_mock_portfolios_list(self):
        proc = self._run_cli(["--json", "mock", "list"])
        assert proc.returncode == 0
        data = json.loads(proc.stdout)
        assert isinstance(data, list)
        assert len(data) == 10
        assert data[0]["name"] == "Aurora Growth Family"

    def test_gatekeeper_all(self):
        proc = self._run_cli(["--json", "gate", "all"])
        assert proc.returncode == 0
        data = json.loads(proc.stdout)
        assert data["overall_status"] == "ALL_GATES_PASSED"

    def test_auto_save_and_dry_run(self):
        with tempfile.NamedTemporaryFile(suffix=".json", delete=False) as f:
            session_file = f.name

        try:
            # 1. Initialize session
            proc = self._run_cli(["--json", "session", "new", "--name", "TestAutoSave", "--out", session_file])
            assert proc.returncode == 0

            # 2. Dry run buy: should NOT modify session on disk
            proc = self._run_cli([
                "--json",
                "--session", session_file,
                "--dry-run",
                "session", "buy",
                "--scheme", "Parag Parikh",
                "--units", "10",
                "--nav", "50",
                "--date", "2024-01-01"
            ])
            assert proc.returncode == 0
            with open(session_file, "r") as sf:
                state = json.load(sf)
            assert len(state["transactions"]) == 0  # Dry-run preserved empty state

            # 3. Real buy: MUST auto-save to disk
            proc = self._run_cli([
                "--json",
                "--session", session_file,
                "session", "buy",
                "--scheme", "Parag Parikh",
                "--units", "10",
                "--nav", "50",
                "--date", "2024-01-01"
            ])
            assert proc.returncode == 0
            with open(session_file, "r") as sf:
                state = json.load(sf)
            assert len(state["transactions"]) == 1  # Auto-save succeeded
            assert state["transactions"][0]["scheme"] == "Parag Parikh"

        finally:
            if os.path.exists(session_file):
                os.remove(session_file)

    def test_e2e_cas_validate_statement_pan(self):
        """E2E test verifying cas validate on structured statement JSON with folio-level PAN."""
        with tempfile.NamedTemporaryFile("w+", suffix=".json", delete=False) as f:
            cas_data = {
                "investor_info": {"name": "Aarav Sharma"},
                "folios": [
                    {
                        "folio": "987654",
                        "PAN": "ABCDE1234F",
                        "schemes": [
                            {
                                "scheme": "Parag Parikh Flexi Cap",
                                "transactions": [
                                    {"date": "2024-01-01", "type": "PURCHASE", "units": 50.0}
                                ]
                            }
                        ]
                    }
                ]
            }
            json.dump(cas_data, f)
            temp_path = f.name

        try:
            proc = self._run_cli(["--json", "cas", "validate", "--input", temp_path])
            assert proc.returncode == 0
            res = json.loads(proc.stdout)
            assert res["status"] == "VALID_TRANSACTION_STREAM"
            assert res["total_transactions"] == 1
        finally:
            if os.path.exists(temp_path):
                os.remove(temp_path)
