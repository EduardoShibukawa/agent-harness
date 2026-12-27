"""Hidden verifier for task_07: spec delivery field."""
import re
from pathlib import Path

VALID = {"draft", "stub", "partial", "implemented-unverified", "verified"}

def test_specs_have_delivery():
    root = Path(__file__).resolve().parents[3]
    specs = list((root / "docs" / "apps").glob("*/specs/*.md"))
    assert specs, "no specs found"
    bad = []
    for s in specs:
        text = s.read_text()
        m = re.search(r"^delivery:\s*(.+)$", text, re.M)
        if not m or m.group(1).strip() not in VALID:
            bad.append(str(s))
    assert not bad, f"specs missing/invalid delivery: {bad[:5]}"