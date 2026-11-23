"""ATR-P07 (`scripts/verify_preprod.py`): the web-UI e2e evidence gate.

The `assert_p07_e2e_ui` predicate is the gate's core: missing, failing, stale or sha-mismatched
`e2e-ui.json` evidence must fail it, while a fresh passing report whose `sha`/`expected_sha` name the
commit under test must pass. `check_atr_p07` loads the report and formats the `ATR-P07` check.
"""

from __future__ import annotations

import datetime as dt
import importlib.util
import json
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "verify_preprod.py"

_spec = importlib.util.spec_from_file_location("_verify_preprod_ui", SCRIPT)
assert _spec is not None and _spec.loader is not None
vp = importlib.util.module_from_spec(_spec)
sys.modules["_verify_preprod_ui"] = vp  # the @dataclass Check resolves its module via sys.modules
_spec.loader.exec_module(vp)

NOW = dt.datetime(2031, 3, 31, 12, 0, 0, tzinfo=dt.UTC)
COMMIT = "0123456789abcdef0123456789abcdef01234567"


def good_report(**overrides: object) -> dict[str, object]:
    report: dict[str, object] = {
        "ok": True,
        "passed": True,
        "sha": "0123456789ab",
        "expected_sha": "0123456",
        "finished_at_utc": NOW.isoformat(timespec="seconds"),
    }
    report.update(overrides)
    return report


def test_p07_passes_on_fresh_passing_sha_matching_evidence() -> None:
    ok, detail = vp.assert_p07_e2e_ui(good_report(), COMMIT, now=NOW, max_age_min=120)
    assert ok, detail


@pytest.mark.parametrize(
    ("report", "reason"),
    [
        (None, "missing"),
        (good_report(ok=False, passed=False), "did not pass"),
        (good_report(sha="deadbeef1234"), "does not equal"),
        (good_report(sha="deadbeef1234", expected_sha="deadbeef"), "commit under test"),
        (good_report(sha=""), "lacks"),
        (good_report(expected_sha=""), "lacks"),
        (good_report(finished_at_utc=(NOW - dt.timedelta(minutes=200)).isoformat(timespec="seconds")), "stale"),
    ],
    ids=["missing", "failing", "sha-mismatch", "commit-mismatch", "no-sha", "no-expected", "stale"],
)
def test_p07_blocks_bad_or_mismatched_evidence(report: dict[str, object] | None, reason: str) -> None:
    ok, detail = vp.assert_p07_e2e_ui(report, COMMIT, now=NOW, max_age_min=120)
    assert not ok and reason in detail


@pytest.mark.requires_git
def test_check_atr_p07_reads_and_scores_the_evidence(tmp_path: Path) -> None:
    head = subprocess.run(
        ["git", "rev-parse", "--short", "HEAD"], cwd=ROOT, capture_output=True, text=True
    ).stdout.strip()
    (tmp_path / "e2e-ui.json").write_text(
        json.dumps(
            {
                "ok": True,
                "passed": True,
                "sha": head,
                "expected_sha": head,
                "finished_at_utc": dt.datetime.now(dt.UTC).isoformat(timespec="seconds"),
            }
        ),
        encoding="utf-8",
    )
    check = vp.check_atr_p07(tmp_path / "e2e-ui.json", now=dt.datetime.now(dt.UTC), max_age_min=120)
    assert check.id == "ATR-P07" and check.passed, check.detail

    missing = vp.check_atr_p07(tmp_path / "absent.json", now=dt.datetime.now(dt.UTC), max_age_min=120)
    assert missing.id == "ATR-P07" and not missing.passed and "missing" in missing.detail
