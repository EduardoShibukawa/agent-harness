"""`--ui web|legacy` plumbing in the two-speed verifier (flag parsing + live cookie step).

`harness/scripts/verify.py` gains `--ui` (default `legacy`, choices `web|legacy`) and forwards it to the
smoke engine. `harness/scripts/ui_smoke.py` accepts the same flag and, in live mode with `--ui web`, must
visit the safe `/ui/switch?to=web` URL once so the `qb_ui` cookie is set before any scenario.
"""

from __future__ import annotations

import importlib.util
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
VERIFY = ROOT / "harness" / "scripts" / "verify.py"
SMOKE = ROOT / "harness" / "scripts" / "ui_smoke.py"


def load(path: Path):
    spec = importlib.util.spec_from_file_location(path.stem, path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


verify = load(VERIFY)
smoke = load(SMOKE)


def test_verify_flag_defaults_to_legacy_and_accepts_web() -> None:
    assert verify.build_parser().parse_args(["--browser"]).ui == "legacy"
    assert verify.build_parser().parse_args(["--browser", "--ui", "web"]).ui == "web"
    assert verify.build_parser().parse_args(["--browser", "--ui", "legacy"]).ui == "legacy"


def test_verify_rejects_unknown_ui() -> None:
    with pytest.raises(SystemExit):
        verify.build_parser().parse_args(["--browser", "--ui", "mobile"])


def test_smoke_flag_defaults_to_legacy_and_accepts_web() -> None:
    assert smoke.parse_args([]).ui == "legacy"
    assert smoke.parse_args(["--ui", "web"]).ui == "web"
    assert smoke.parse_args(["--ui", "legacy"]).ui == "legacy"


def test_smoke_rejects_unknown_ui() -> None:
    with pytest.raises(SystemExit):
        smoke.parse_args(["--ui", "mobile"])


def test_live_web_runs_the_switch_cookie_step() -> None:
    assert smoke.switch_url("web", live=True) == "/ui/switch?to=web"
    # Live legacy must force the cookie now that web is the default; local runs pick UI_IMPL instead.
    assert smoke.switch_url("legacy", live=True) == "/ui/switch?to=legacy"
    assert smoke.switch_url("web", live=False) is None


def test_verify_forwards_ui_to_the_smoke_engine(monkeypatch: pytest.MonkeyPatch) -> None:
    args = verify.build_parser().parse_args(["--browser", "--ui", "web"])
    captured: list[list[str]] = []

    def fake_run(cmd: list[str], cwd: str) -> object:
        captured.append(cmd)
        return type("R", (), {"returncode": 0})()

    monkeypatch.setattr(verify.subprocess, "run", fake_run)
    assert verify.run_browser(args) == 0
    assert captured and "harness/scripts/ui_smoke.py" in captured[0]
    assert captured[0][captured[0].index("--ui") + 1] == "web"


def test_fast_runs_legacy_dom_then_web_check(monkeypatch: pytest.MonkeyPatch) -> None:
    captured: list[list[str]] = []

    def fake_run(cmd: list[str], cwd: str) -> object:
        captured.append(cmd)
        return type("R", (), {"returncode": 0})()

    monkeypatch.setattr(verify.subprocess, "run", fake_run)
    assert verify.run_fast() == 0
    assert len(captured) == 2
    assert "test_ui_js.py" in " ".join(captured[0])
    assert captured[1] == ["make", "web-check"]


def test_fast_fails_if_either_gate_fails(monkeypatch: pytest.MonkeyPatch) -> None:
    codes = iter([0, 1])

    def fake_run(cmd: list[str], cwd: str) -> object:
        return type("R", (), {"returncode": next(codes)})()

    monkeypatch.setattr(verify.subprocess, "run", fake_run)
    assert verify.run_fast() != 0  # web gate fails

    codes = iter([1, 0])

    def fake_run2(cmd: list[str], cwd: str) -> object:
        return type("R", (), {"returncode": next(codes)})()

    monkeypatch.setattr(verify.subprocess, "run", fake_run2)
    assert verify.run_fast() != 0  # DOM gate fails
