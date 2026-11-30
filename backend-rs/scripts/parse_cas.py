import json
import sys
from contextlib import redirect_stdout
from datetime import date, datetime
from decimal import Decimal

import casparser


class CASDataEncoder(json.JSONEncoder):
    def default(self, obj):
        if isinstance(obj, (date, datetime)):
            return obj.isoformat()
        if isinstance(obj, Decimal):
            return float(obj)
        return super().default(obj)

MIN_ARGS = 2

def parse_cas(file_path: str, password: str) -> None:
    try:
        # read_cas_pdf can print non-fatal warnings directly to stdout.
        # Redirect stdout to sys.stderr during extraction so stdout remains strictly valid JSON.
        with redirect_stdout(sys.stderr):
            data = casparser.read_cas_pdf(file_path, password)

        # Convert Pydantic model to dict
        if hasattr(data, "model_dump"):
            data_dict = data.model_dump()
        elif hasattr(data, "dict"):
            data_dict = data.dict()
        else:
            data_dict = data

        # Ensure we have a consistent structure
        if "investor_info" not in data_dict and "investor" in data_dict:
            data_dict["investor_info"] = data_dict["investor"]

        # If investor_info is missing PAN, populate it from folios/schemes if available
        investor_info = data_dict.get("investor_info")
        has_pan = bool(
            investor_info.get("pan") or investor_info.get("PAN")
        ) if isinstance(investor_info, dict) else True
        if isinstance(investor_info, dict) and not has_pan:
            for folio in data_dict.get("folios", []):
                pan = folio.get("PAN") or folio.get("pan")
                if pan and str(pan).strip():
                    investor_info["pan"] = str(pan).strip()
                    break
                for scheme in folio.get("schemes", []):
                    span = scheme.get("PAN") or scheme.get("pan")
                    if span and str(span).strip():
                        investor_info["pan"] = str(span).strip()
                        break
                if investor_info.get("pan"):
                    break

        print(json.dumps(data_dict, cls=CASDataEncoder, indent=2))
    except (RuntimeError, ValueError, TypeError, OSError) as e:
        print(json.dumps({"error": str(e), "type": type(e).__name__}), file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    if len(sys.argv) < MIN_ARGS:
        print(json.dumps({"error": "File path required"}), file=sys.stderr)
        sys.exit(1)

    file_path = sys.argv[1]
    password = sys.argv[2] if len(sys.argv) > MIN_ARGS else ""

    parse_cas(file_path, password)
