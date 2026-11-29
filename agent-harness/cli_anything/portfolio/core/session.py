"""Stateful portfolio planning session with auto-save and undo/redo."""

import os
from datetime import datetime, timezone
from typing import Any, Dict, List, Optional

from cli_anything.portfolio.utils.session_lock import locked_save_json

class PortfolioSession:
    def __init__(self, name: str, path: str):
        self.name = name
        self.path = os.path.abspath(path)
        self.created_at = datetime.now(timezone.utc).isoformat()
        self.updated_at = self.created_at
        self.transactions: List[Dict[str, Any]] = []
        self.undo_stack: List[List[Dict[str, Any]]] = []
        self.redo_stack: List[List[Dict[str, Any]]] = []
        self._modified = False

    @classmethod
    def load(cls, path: str) -> "PortfolioSession":
        import json
        with open(path, "r", encoding="utf-8") as f:
            data = json.load(f)

        sess = cls(data.get("name", "Unnamed Session"), path)
        sess.created_at = data.get("created_at", sess.created_at)
        sess.updated_at = data.get("updated_at", sess.updated_at)
        sess.transactions = data.get("transactions", [])
        sess.undo_stack = data.get("undo_stack", [])
        sess.redo_stack = data.get("redo_stack", [])
        sess._modified = False
        return sess

    def save_session(self) -> None:
        """Persist session state to disk using locked atomic write."""
        self.updated_at = datetime.now(timezone.utc).isoformat()
        payload = {
            "name": self.name,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "transactions": self.transactions,
            "undo_stack": self.undo_stack,
            "redo_stack": self.redo_stack,
        }
        locked_save_json(self.path, payload)
        self._modified = False

    def buy(self, scheme: str, units: float, nav: float, date: str) -> Dict[str, Any]:
        self.undo_stack.append(list(self.transactions))
        self.redo_stack.clear()

        amount = round(units * nav, 2)
        tx = {
            "id": f"tx_{len(self.transactions) + 1}",
            "date": date,
            "tx_type": "BUY",
            "scheme": scheme,
            "units": str(units),
            "nav": str(nav),
            "amount": str(amount),
        }
        self.transactions.append(tx)
        self._modified = True
        return tx

    def sell(self, scheme: str, units: float, nav: float, date: str) -> Dict[str, Any]:
        self.undo_stack.append(list(self.transactions))
        self.redo_stack.clear()

        amount = round(units * nav, 2)
        tx = {
            "id": f"tx_{len(self.transactions) + 1}",
            "date": date,
            "tx_type": "SELL",
            "scheme": scheme,
            "units": str(units),
            "nav": str(nav),
            "amount": str(amount),
        }
        self.transactions.append(tx)
        self._modified = True
        return tx

    def undo(self) -> bool:
        if not self.undo_stack:
            return False
        self.redo_stack.append(list(self.transactions))
        self.transactions = self.undo_stack.pop()
        self._modified = True
        return True

    def redo(self) -> bool:
        if not self.redo_stack:
            return False
        self.undo_stack.append(list(self.transactions))
        self.transactions = self.redo_stack.pop()
        self._modified = True
        return True

    def status(self) -> Dict[str, Any]:
        holdings: Dict[str, Dict[str, float]] = {}
        for tx in self.transactions:
            scheme = tx["scheme"]
            u = float(tx["units"])
            a = float(tx["amount"])
            if scheme not in holdings:
                holdings[scheme] = {"units": 0.0, "invested": 0.0}

            if tx["tx_type"] == "BUY":
                holdings[scheme]["units"] += u
                holdings[scheme]["invested"] += a
            elif tx["tx_type"] == "SELL":
                holdings[scheme]["units"] -= u
                holdings[scheme]["invested"] -= a

        holdings_list = []
        for scheme, vals in holdings.items():
            u = vals["units"]
            inv = vals["invested"]
            avg_nav = round(inv / u, 4) if u > 0 else 0.0
            holdings_list.append({
                "scheme": scheme,
                "total_units": f"{u:.4f}",
                "invested_amount": f"{inv:.2f}",
                "avg_nav": f"{avg_nav:.4f}",
            })

        return {
            "name": self.name,
            "total_transactions": len(self.transactions),
            "holdings": holdings_list,
            "can_undo": len(self.undo_stack) > 0,
            "can_redo": len(self.redo_stack) > 0,
        }
