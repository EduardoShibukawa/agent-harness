"""Contract gates for the generated UI fixtures.

Two independent guarantees:

1. **Fail-closed coverage** — every endpoint string the legacy collector UI actually calls
   (extracted from ``src/copilot/ui/js/`` plus the few dynamically-built path families) has a
   matching entry in ``tests/fixtures/ui-contract/index.json``.
2. **Determinism** — ``scripts/export_ui_contract.py --check`` regenerates every fixture from the
   real FastAPI app and diffs it against the committed files, returning 0 only when there is no
   drift.

Keeping these as tests means a UI endpoint silently losing its fixture, or a volatile field
leaking into a fixture, breaks CI rather than production.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
FIXTURE_DIR = ROOT / "tests" / "fixtures" / "ui-contract"
INDEX_PATH = FIXTURE_DIR / "index.json"
JS_ROOT = ROOT / "src" / "copilot" / "ui" / "js"
EXPORT_SCRIPT = ROOT / "scripts" / "export_ui_contract.py"

# JS string literals that look like an API path. ``${...}`` is a runtime interpolation.
_LITERAL_RE = re.compile(r"""["'`](/[a-zA-Z][^"'`\s]*)["'`]""")
_PATH_PREFIXES = ("/api", "/altpay", "/chat", "/health")


def _canon(path: str) -> str:
    """Reduce a JS literal / path template to a comparable form (query + params stripped)."""
    path = path.split("?", 1)[0]
    path = re.sub(r"\$\{[^}]*\}", "{}", path)
    path = re.sub(r"\{[^}]*\}", "{}", path)
    path = re.sub(r"/{2,}", "/", path)
    return path.rstrip("/")


def _static_endpoints() -> set[str]:
    """Endpoint path literals found directly in the legacy UI JavaScript."""
    out: set[str] = set()
    for path in sorted(JS_ROOT.rglob("*.js")):
        for match in _LITERAL_RE.finditer(path.read_text(encoding="utf-8")):
            literal = match.group(1)
            # ``/altpay/${path}`` is a family expanded explicitly below; the literal itself is
            # not a concrete endpoint.
            if literal.startswith(_PATH_PREFIXES) and "${path}" not in literal:
                out.add(_canon(literal))
    return out


# Path families built at runtime by api.js helpers (`historyPath`, `approvalsPath`), the
# ``/altpay/${path}`` outreach dispatch in actions.js, and the conversation PATCH in main.js.
# These are derived from the legacy source and enumerated here so the coverage gate is explicit.
_DYNAMIC_ENDPOINTS = {
    "/api/customers/{}/conversations",
    "/api/customers/{}/conversations/{}",
    "/api/customers/{}/approvals",
    "/altpay/emails",
    "/altpay/sms",
    "/altpay/scheduled-messages",
    "/altpay/calls",
    "/altpay/autopay-offers",
}


@pytest.fixture(scope="module")
def index() -> list[dict]:
    assert INDEX_PATH.is_file(), f"missing {INDEX_PATH} (run scripts/export_ui_contract.py)"
    data = json.loads(INDEX_PATH.read_text(encoding="utf-8"))
    assert isinstance(data, list) and data
    return data


def test_index_entries_are_well_formed(index: list[dict]) -> None:
    """Every manifest row names the four required fields and a real, parseable fixture file."""
    required = {"endpoint", "method", "path_template", "fixture"}
    names: set[str] = set()
    for entry in index:
        assert required <= set(entry), f"index entry missing fields: {entry}"
        assert entry["fixture"] not in names, f"duplicate fixture {entry['fixture']}"
        names.add(entry["fixture"])
        target = FIXTURE_DIR / entry["fixture"]
        assert target.is_file(), f"missing fixture file: {target}"
        # Fixtures are canonical JSON: re-serialising must be byte-identical.
        payload = json.loads(target.read_text(encoding="utf-8"))
        assert (
            target.read_text(encoding="utf-8")
            == json.dumps(payload, indent=2, sort_keys=True, ensure_ascii=False) + "\n"
        ), f"fixture is not canonical JSON: {target}"
    assert names == {p.name for p in FIXTURE_DIR.glob("*.json")} - {"index.json"}, (
        "index.json and fixture files must be in one-to-one correspondence"
    )


def test_every_legacy_ui_endpoint_has_a_fixture(index: list[dict]) -> None:
    """Fail closed: no endpoint the UI calls may be absent from the contract manifest."""
    indexed = {_canon(entry["path_template"]) for entry in index}
    ui_endpoints = _static_endpoints() | {_canon(p) for p in _DYNAMIC_ENDPOINTS}

    # The extraction must actually find endpoints — otherwise the gate is vacuous.
    assert len(_static_endpoints()) >= 8, "endpoint extraction from legacy JS found too few paths"

    missing = sorted(ui_endpoints - indexed)
    assert not missing, "legacy UI endpoints missing from ui-contract index.json: " + ", ".join(missing)


def test_chat_fixtures_cover_read_and_pending_draft() -> None:
    """The /chat fixtures document both a read answer and a HITL pending_approval draft."""
    read = json.loads((FIXTURE_DIR / "chat_read.json").read_text(encoding="utf-8"))
    pending = json.loads((FIXTURE_DIR / "chat_pending.json").read_text(encoding="utf-8"))

    read_types = {block["type"] for block in read["blocks"]}
    assert read["schema"] == "blocks/1"
    assert read["customer_id"] == "cus_iufrdrca"
    assert "chart" in read_types and "text" in read_types and "receipt" in read_types
    assert any(block.get("id") == "aging_breakdown" for block in read["blocks"])
    assert read["pending_approval"] is None  # a read question stages no action

    pending_types = {block["type"] for block in pending["blocks"]}
    assert pending["schema"] == "blocks/1"
    assert "approval" in pending_types
    assert pending["pending_approval"] is not None, "expected a pending_approval draft"
    assert pending["pending_approval"]["customer_id"] == "cus_iufrdrca"


def test_export_check_passes() -> None:
    """Regenerating from the live app in memory must produce byte-identical fixtures."""
    result = subprocess.run(
        [sys.executable, str(EXPORT_SCRIPT), "--check"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0, (
        f"export_ui_contract.py --check failed\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
