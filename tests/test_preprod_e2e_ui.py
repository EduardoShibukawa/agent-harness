"""`scripts/preprod_e2e_ui.py` (ATR-P07): evidence writer for the preprod web-UI gate.

The gate runs Playwright + `verify.py --browser` against the ingress and pins the served bundle to the
commit under test. These tests stub both subprocesses and `/web/build.json` and pin the behaviours that
the b011746 run exposed: the verify stdout/stderr must be saved next to the summary (its non-zero exit
can carry zero findings and zero console errors), and `sha`/`expected_sha` parity gates `ok`
independently of the sub-gates.
"""

from __future__ import annotations

import importlib.util
import json
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "preprod_e2e_ui.py"

_spec = importlib.util.spec_from_file_location("preprod_e2e_ui", SCRIPT)
assert _spec is not None and _spec.loader is not None
gate: Any = importlib.util.module_from_spec(_spec)
sys.modules["preprod_e2e_ui"] = gate
_spec.loader.exec_module(gate)


def _proc(returncode: int = 0, stdout: str = "", stderr: str = "") -> SimpleNamespace:
    return SimpleNamespace(returncode=returncode, stdout=stdout, stderr=stderr)


class _Httpx:
    """Stands in for httpx: /web/build.json answers with `sha` (or raises when `error` is set)."""

    HTTPError = Exception

    def __init__(self, sha: str | None = None, status_code: int = 200, error: Exception | None = None) -> None:
        self.sha = sha
        self.status_code = status_code
        self.error = error

    def get(self, *_args: Any, **_kwargs: Any) -> Any:
        if self.error:
            raise self.error
        return SimpleNamespace(
            status_code=self.status_code,
            json=lambda: {"sha": self.sha or "", "ui_impl": "web"},
        )


@pytest.fixture()
def evidence_dir(tmp_path: Path) -> Path:
    out = tmp_path / "e2e-ui.json"
    (out.parent / ".keep").touch()
    return out.parent


def _run_gate(
    monkeypatch: pytest.MonkeyPatch,
    evidence_dir: Path,
    *,
    pw: SimpleNamespace,
    verify: SimpleNamespace,
    httpx: _Httpx,
    head: str = "abc1234",
    base_url: str = "http://preprod.test",
    extra_argv: list[str] | None = None,
    kubectl: SimpleNamespace | None = None,
) -> dict[str, Any]:
    calls: list[list[str]] = []

    def run(cmd: list[str], **_kwargs: Any) -> SimpleNamespace:
        calls.append([str(part) for part in cmd])
        if str(cmd[0]) == "kubectl":
            return kubectl if kubectl is not None else _proc(0)
        return pw if str(cmd[0]) == "make" else verify

    monkeypatch.setattr(gate, "subprocess", SimpleNamespace(run=run))
    monkeypatch.setattr(gate, "httpx", httpx)
    monkeypatch.setattr(gate, "_git_head_short", lambda: head)
    out = evidence_dir / "e2e-ui.json"
    argv = ["--base-url", base_url, "--output", str(out)] + (extra_argv or [])
    rc = gate.main(argv)
    report = json.loads(out.read_text(encoding="utf-8"))
    return {"rc": rc, "report": report, "calls": calls, "dir": evidence_dir}


def test_verify_stdout_stderr_are_saved_next_to_the_summary(
    monkeypatch: pytest.MonkeyPatch, evidence_dir: Path
) -> None:
    """A non-zero verify with zero findings is only diagnosable from its captured output (issue 3)."""
    result = _run_gate(
        monkeypatch,
        evidence_dir,
        pw=_proc(0, "16 passed\n"),
        verify=_proc(1, "verify --browser: ...\n", "ui-smoke: FAIL — history search did not filter: None\n"),
        httpx=_Httpx("abc1234"),
    )
    report = result["report"]
    assert report["verify_log"] == ".storage/preprod/e2e-ui.verify.log" or report["verify_log"].endswith(
        "e2e-ui.verify.log"
    )
    log = (evidence_dir / "e2e-ui.verify.log").read_text(encoding="utf-8")
    assert "exit=1" in log
    assert "verify --browser" in log  # stdout
    assert "ui-smoke: FAIL — history search did not filter: None" in log  # stderr: the real reason
    assert report["playwright_ok"] is True and report["verify_ok"] is False
    assert report["ok"] is False and result["rc"] == 1


def test_all_green_requires_sha_parity(monkeypatch: pytest.MonkeyPatch, evidence_dir: Path) -> None:
    result = _run_gate(
        monkeypatch,
        evidence_dir,
        pw=_proc(0),
        verify=_proc(0, "ui-smoke: PASS\n"),
        httpx=_Httpx("abc1234def5678"),  # long sha vs the short HEAD prefix
    )
    report = result["report"]
    assert report["playwright_ok"] and report["verify_ok"] and report["sha_matches"]
    assert report["ok"] is True and report["passed"] is True and result["rc"] == 0


def test_sha_mismatch_fails_even_when_both_subgates_pass(monkeypatch: pytest.MonkeyPatch, evidence_dir: Path) -> None:
    """`sha=unknown` (the b011746 bug) must keep the gate red despite a green Playwright + verify."""
    result = _run_gate(
        monkeypatch,
        evidence_dir,
        pw=_proc(0),
        verify=_proc(0),
        httpx=_Httpx("unknown"),
    )
    report = result["report"]
    assert report["sha"] == "unknown" and report["sha_matches"] is False
    assert report["playwright_ok"] and report["verify_ok"]
    assert report["ok"] is False and result["rc"] == 1


def test_build_json_failure_is_recorded(monkeypatch: pytest.MonkeyPatch, evidence_dir: Path) -> None:
    result = _run_gate(
        monkeypatch,
        evidence_dir,
        pw=_proc(0),
        verify=_proc(0),
        httpx=_Httpx(error=OSError("connection reset")),
    )
    report = result["report"]
    assert report["sha"] is None
    assert "GET /web/build.json failed" in (report["build_error"] or "")
    assert report["ok"] is False and result["rc"] == 1


def test_playwright_command_targets_the_base_url(monkeypatch: pytest.MonkeyPatch, evidence_dir: Path) -> None:
    result = _run_gate(
        monkeypatch,
        evidence_dir,
        pw=_proc(0),
        verify=_proc(0),
        httpx=_Httpx("abc1234"),
    )
    playwright_cmd = next(c for c in result["calls"] if c[0] == "make")
    assert playwright_cmd[:2] == ["make", "e2e-ui"]
    assert "E2E_BASE_URL=http://preprod.test" in playwright_cmd


PREPROD_INGRESS = "http://preprod.quellbrook.localhost:8080"


def test_preprod_ingress_resets_both_ledgers_before_the_gates(
    monkeypatch: pytest.MonkeyPatch, evidence_dir: Path
) -> None:
    """The k3d PVCs persist touches/complaints across runs; the gate must start from a clean ledger
    (the approval specs would otherwise race a permanently churned customer, CON-003)."""
    result = _run_gate(
        monkeypatch,
        evidence_dir,
        pw=_proc(0),
        verify=_proc(0, "ui-smoke: PASS\n"),
        httpx=_Httpx("abc1234"),
        base_url=PREPROD_INGRESS,
    )
    calls = result["calls"]
    kubectl_calls = [c for c in calls if c[0] == "kubectl"]
    first_gate_call = next(i for i, c in enumerate(calls) if c[0] in {"make", sys.executable})
    assert kubectl_calls and max(calls.index(c) for c in kubectl_calls) < first_gate_call
    flat = " ".join(" ".join(c) for c in kubectl_calls)
    for deployment, directory in gate.LEDGER_DIRS.items():
        assert f"exec {deployment}" in flat
        assert f"rm -f {directory}/*" in flat
    assert "rollout restart" in flat and flat.count("rollout status") == len(gate.LEDGER_DIRS)
    report = result["report"]
    assert report["state_reset"] == {
        "ok": True,
        "detail": report["state_reset"]["detail"],
        "requested": True,
    }
    assert report["ok"] is True and result["rc"] == 0


def test_local_base_url_never_touches_kubernetes(monkeypatch: pytest.MonkeyPatch, evidence_dir: Path) -> None:
    result = _run_gate(
        monkeypatch,
        evidence_dir,
        pw=_proc(0),
        verify=_proc(0),
        httpx=_Httpx("abc1234"),
        base_url="http://127.0.0.1:8000",
    )
    assert not any(c[0] == "kubectl" for c in result["calls"])
    assert result["report"]["state_reset"]["requested"] is False
    assert result["report"]["ok"] is True and result["rc"] == 0


def test_reset_state_never_flag_disables_the_ingress_reset(monkeypatch: pytest.MonkeyPatch, evidence_dir: Path) -> None:
    result = _run_gate(
        monkeypatch,
        evidence_dir,
        pw=_proc(0),
        verify=_proc(0),
        httpx=_Httpx("abc1234"),
        base_url=PREPROD_INGRESS,
        extra_argv=["--reset-state", "never"],
    )
    assert not any(c[0] == "kubectl" for c in result["calls"])
    assert result["report"]["state_reset"]["requested"] is False


def test_failed_ledger_reset_fails_the_gate_without_running_it(
    monkeypatch: pytest.MonkeyPatch, evidence_dir: Path
) -> None:
    """Contaminated state must not be papered over: if kubectl exec fails, the sub-gates are skipped
    (they would only measure misleading state) and the report says why."""
    result = _run_gate(
        monkeypatch,
        evidence_dir,
        pw=_proc(0),
        verify=_proc(0),
        httpx=_Httpx("abc1234"),
        base_url=PREPROD_INGRESS,
        kubectl=_proc(1, "", "Error from server: pods not found"),
    )
    assert not any(c[0] in {"make", sys.executable} for c in result["calls"])
    report = result["report"]
    assert report["ok"] is False and result["rc"] == 1
    assert report["state_reset"]["ok"] is False
    assert "pods not found" in str(report["state_reset"]["detail"])
