"""Real-subprocess tests for the deterministic CLI/TUI anti-slop verifier."""

from __future__ import annotations

import json
import sys
from pathlib import Path

import pytest
import yaml

from hkit_data.verify_cli import main, verify_cli
from hkit_data.verify_common import validate_payload, write_report

REPO = Path(__file__).resolve().parents[2]
DEMO = REPO / "tests" / "fixtures" / "tui" / "demo.py"


def _spec(directory: Path, probes: list[dict] | None = None, heading: str = "## Design") -> Path:
    text = heading + "\n\n"
    if probes is not None:
        text += "```yaml probes\n" + yaml.safe_dump(probes, sort_keys=False) + "```\n"
    path = directory / "spec.md"
    path.write_text(text, encoding="utf-8")
    return path


def _probe(code: str, **extra: object) -> dict:
    return {"argv": [sys.executable, "-c", code], **extra}


def _tui_code(text: str) -> str:
    return (
        "import sys,tty,termios; fd=sys.stdin.fileno(); old=termios.tcgetattr(fd); "
        "tty.setraw(fd); sys.stdout.write(" + repr(text) + "); sys.stdout.flush(); "
        "sys.stdin.read(1); termios.tcsetattr(fd,termios.TCSADRAIN,old)"
    )


_TUI_ENV_CODE = (
    "import os,sys,tty,termios; fd=sys.stdin.fileno(); old=termios.tcgetattr(fd); "
    "tty.setraw(fd); "
    "open(sys.argv[1],'w').write(os.environ['HKIT_PROBE_X']+'|'+os.environ['TERM']); "
    "sys.stdout.flush(); sys.stdin.read(1); termios.tcsetattr(fd,termios.TCSADRAIN,old)"
)

# SPEC-H39:AC-3 — late setraw (TCSAFLUSH) must not swallow the quit key.
_LATE_TUI_CODE = (
    "import sys,time,tty,termios; time.sleep(2.0); "
    "fd=sys.stdin.fileno(); old=termios.tcgetattr(fd); tty.setraw(fd); "
    "sys.stdout.write('\\x1b[1;1H'); sys.stdout.flush(); "
    "sys.stdin.read(1); termios.tcsetattr(fd,termios.TCSADRAIN,old)"
)


def _run(directory: Path, probes: list[dict]) -> dict:
    report = verify_cli(spec=_spec(directory, probes), repo=directory)
    validate_payload("verify_report.schema.json", report)
    target = write_report(report, directory / "report.json", directory)
    assert target.exists()
    return report


def _rules(report: dict) -> set[str]:
    return {item["rule_id"] for item in report["findings"]}


@pytest.mark.parametrize(
    ("code", "extra", "expected"),
    [
        ("pass", {"expect": "help"}, "HG-CLI-HELP"),
        (
            "import sys; sys.stderr.write('bad arg\\n'); sys.exit(2)",
            {"expect": "help"},
            "HG-CLI-HELP",
        ),
        ("print('\\x1b[31mred')", {}, "HG-CLI-ANSI"),
        ("print('not json')", {"json": True}, "HG-CLI-JSON"),
        ("print('done')", {"expect": "fail"}, "HG-CLI-STDERR"),
        ("import sys; sys.exit(1)", {"expect": "fail"}, "HG-CLI-STDERR"),
        ("print('done 🚀')", {}, "HG-CLI-EMOJI"),
        ("import sys; sys.exit(3)", {}, "HG-CLI-EXIT"),
        (
            "import sys; sys.stderr.write('boom\\n'); sys.exit(1)",
            {"expect": "ok"},
            "HG-CLI-EXIT",
        ),
    ],
)
def test_cli_rules_fire_on_offending_command(
    tmp_path: Path, code: str, extra: dict, expected: str
) -> None:
    report = _run(tmp_path, [_probe(code, **extra)])

    assert expected in _rules(report)
    assert report["verdict"] == "FAIL"
    assert report["metrics"]["probes_run"] == 1
    assert report["metrics"]["probes_failed"] == 1


@pytest.mark.parametrize(
    ("code", "extra"),
    [
        ("print('usage: demo')", {"expect": "help"}),
        ("print('plain')", {}),
        (
            "import json,os,sys; assert os.environ['NO_COLOR']=='1'; "
            "assert not sys.stdout.isatty(); print(json.dumps({'ok': True}))",
            {"json": True},
        ),
        (
            "import json,sys; print(json.dumps({'ok': False})); "
            "sys.stderr.write('nope\\n'); sys.exit(3)",
            {"expect": "fail", "json": True},
        ),
        ("print('ok ✓')", {}),
    ],
)
# SPEC-H66:AC-5 — CLI negative/positive probes with exit codes and reports.
def test_clean_commands_pass(tmp_path: Path, code: str, extra: dict) -> None:
    report = _run(tmp_path, [_probe(code, **extra)])

    assert _rules(report) == set()
    assert report["verdict"] == "PASS"
    assert report["metrics"]["probes_failed"] == 0


@pytest.mark.parametrize(
    ("env", "expected_rules", "expected_verdict"),
    [
        ({"HKIT_PROBE_X": "42"}, set(), "PASS"),
        (None, {"HG-CLI-EXIT"}, "FAIL"),
        ([1, 2], {"HG-CLI-BAD-PROBE"}, "FAIL"),
    ],
)
# SPEC-H07:AC-7
def test_probe_env(
    tmp_path: Path, env: object, expected_rules: set[str], expected_verdict: str
) -> None:
    probe: dict[str, object] = {
        "argv": [sys.executable, "-c", "import os; print(os.environ['HKIT_PROBE_X'])"]
    }
    if env is not None:
        probe["env"] = env
    report = _run(tmp_path, [probe])

    assert _rules(report) == expected_rules
    assert report["verdict"] == expected_verdict
    if "HG-CLI-BAD-PROBE" in expected_rules:
        bad = next(item for item in report["findings"] if item["rule_id"] == "HG-CLI-BAD-PROBE")
        assert "HKIT_PROBE_X" in bad["message"]
        assert report["metrics"]["probes_failed"] == 1


# SPEC-H07:AC-7
def test_tui_probe_env_layers_over_term(tmp_path: Path) -> None:
    out = tmp_path / "tui-env.txt"
    probe = {
        "argv": [sys.executable, "-c", _TUI_ENV_CODE, str(out)],
        "tui": {"cols": 80, "rows": 24, "quit": "q"},
        "env": {"HKIT_PROBE_X": "42"},
    }
    report = _run(tmp_path, [probe])

    assert _rules(report) == set()
    assert out.read_text(encoding="utf-8") == "42|xterm-256color"


@pytest.mark.parametrize(
    ("args", "expected"),
    [([], None), (["--wide"], "HG-TUI-WIDTH"), (["--stuck"], "HG-TUI-QUIT")],
)
def test_tui_fixture_probe(tmp_path: Path, args: list[str], expected: str | None) -> None:
    probe = {
        "argv": [sys.executable, str(DEMO)] + args,
        "tui": {"cols": 80, "rows": 24, "quit": "q"},
    }
    report = _run(tmp_path, [probe])

    if expected:
        assert expected in _rules(report)
        assert report["verdict"] == "FAIL"
    else:
        assert _rules(report) == set()
        assert report["verdict"] == "PASS"
    assert report["metrics"]["probes_run"] == 1


@pytest.mark.parametrize(
    ("text", "expected"),
    [
        ("\x1b[1;80H", None),
        ("\x1b[1;81H", "HG-TUI-WIDTH"),
        ("\x1b[24;80Hx", None),
        ("\x1b[24;80Hxy", "HG-TUI-WIDTH"),
        ("\x1b[25;1H", "HG-TUI-WIDTH"),
        ("\x1b[1;1H\r\nsecond\x1b[2K\x1b[?25l\x1b(B\x1b=\x1b]0;title\x07ok", None),
    ],
)
def test_tui_cursor_tracking(tmp_path: Path, text: str, expected: str | None) -> None:
    probe = {
        "argv": [sys.executable, "-c", _tui_code(text)],
        "tui": {"cols": 80, "rows": 24, "quit": "q"},
    }
    report = _run(tmp_path, [probe])

    assert (expected in _rules(report)) if expected else (_rules(report) == set())


# SPEC-H39:AC-3 — the quit key sent at ~1.5 s arrives before the child switches
# to raw mode; a TCSAFLUSH in setraw would otherwise discard it and hang the child.
def test_tui_quit_survives_late_raw_mode(tmp_path: Path) -> None:
    probe = {
        "argv": [sys.executable, "-c", _LATE_TUI_CODE],
        "tui": {"cols": 80, "rows": 24, "quit": "q"},
    }
    report = _run(tmp_path, [probe])

    assert _rules(report) == set()


@pytest.mark.parametrize(
    ("heading", "body"),
    [
        ("## Design", "No probes here.\n"),
        ("## 9. Design", "```yaml other\nx\n```\n"),
        ("## Other", "```yaml probes\n[]\n```\n"),
    ],
)
def test_missing_probes_block_fails_closed(tmp_path: Path, heading: str, body: str) -> None:
    path = _spec(tmp_path, heading=heading)
    path.write_text(heading + "\n\n" + body, encoding="utf-8")

    report = verify_cli(spec=path, repo=tmp_path)
    validate_payload("verify_report.schema.json", report)

    assert "HG-CLI-NO-PROBES" in _rules(report)
    assert report["verdict"] == "FAIL"


# SPEC-H66:AC-2 — CLI recipe: bounded probes, fail-closed on missing probes.
def test_main_writes_report_file(tmp_path: Path) -> None:
    payload = tmp_path / "snippet.py"
    payload.write_text("import json; print(json.dumps({'ok': True}))\n", encoding="utf-8")
    target = tmp_path / "out.json"
    spec = _spec(tmp_path, [{"argv": [sys.executable, str(payload)], "json": True}])

    code = main(["--spec", str(spec), "--repo", str(tmp_path), "--out", str(target)])

    assert code == 0
    report = json.loads(target.read_text(encoding="utf-8"))
    assert report["layer"] == "cli"
    assert report["verdict"] == "PASS"
    assert report["metrics"]["probes_run"] == 1
