"""Unit tests for cli-anything-portfolio core modules."""

import os
import tempfile
import pytest

from cli_anything.portfolio.core.session import PortfolioSession
from cli_anything.portfolio.utils.session_lock import locked_save_json

def test_session_lifecycle():
    with tempfile.NamedTemporaryFile(suffix=".json", delete=False) as f:
        temp_path = f.name

    try:
        sess = PortfolioSession("Test Retirement", temp_path)
        sess.save_session()
        assert os.path.exists(temp_path)

        # 1. Purchase
        tx1 = sess.buy("HDFC Top 100", 100.0, 50.0, "2024-01-01")
        assert tx1["amount"] == "5000.0"
        assert len(sess.transactions) == 1
        assert sess._modified is True

        # 2. Status
        status = sess.status()
        assert status["total_transactions"] == 1
        assert len(status["holdings"]) == 1
        assert status["holdings"][0]["scheme"] == "HDFC Top 100"
        assert status["holdings"][0]["total_units"] == "100.0000"

        # 3. Partial redemption
        tx2 = sess.sell("HDFC Top 100", 40.0, 60.0, "2024-06-01")
        assert tx2["amount"] == "2400.0"
        status_after_sell = sess.status()
        assert status_after_sell["holdings"][0]["total_units"] == "60.0000"

        # 4. Undo
        assert sess.undo() is True
        status_after_undo = sess.status()
        assert status_after_undo["holdings"][0]["total_units"] == "100.0000"

        # 5. Redo
        assert sess.redo() is True
        status_after_redo = sess.status()
        assert status_after_redo["holdings"][0]["total_units"] == "60.0000"

    finally:
        if os.path.exists(temp_path):
            os.remove(temp_path)

def test_locked_save_json():
    with tempfile.NamedTemporaryFile(suffix=".json", delete=False) as f:
        temp_path = f.name

    try:
        data = {"key": "value", "numbers": [1, 2, 3]}
        locked_save_json(temp_path, data)

        import json
        with open(temp_path, "r", encoding="utf-8") as f:
            loaded = json.load(f)

        assert loaded["key"] == "value"
        assert loaded["numbers"] == [1, 2, 3]
    finally:
        if os.path.exists(temp_path):
            os.remove(temp_path)
