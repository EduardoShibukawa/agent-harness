"""Behavioral ports of the 12 Rust tests for the unified hkit-dream CLI."""

from __future__ import annotations

import json
import os
from datetime import UTC, datetime
from pathlib import Path

import pytest

from hkit_data.dream import main, run_orchestrate
from hkit_data.dream_loop import (
    DEFAULT_MODEL,
    call_llm,
    emit_iteration,
    filter_since,
    load_records,
    parse_opencode_jsonl,
    resolve_model,
    telemetry_path,
)

_LLM_ENV = (
    "HKIT_DREAM_MODEL",
    "HKIT_OPENCODE_BIN",
    "HKIT_DREAM_OFFLINE",
    "HKIT_AUTO_APPROVE",
    "HIKIT_AUTO_APPROVE",
)


def _clean_llm_env(monkeypatch: pytest.MonkeyPatch) -> None:
    for key in _LLM_ENV:
        monkeypatch.delenv(key, raising=False)


def _bot_yaml(level: int, max_iters: int) -> str:
    return (
        "dreamer:\n  role: implementer\n  pool: dreamer\n  prompt: d.md\n"
        "lucid:\n  role: reviewer\n  pool: lucid\n  prompt: l.md\n"
        "architect:\n  role: curator\n  pool: architect\n  prompt: a.md\n"
        f"loop:\n  level: {level}\n  max_iters: {max_iters}\n"
        "  token_budget: 5000\n  eval_threshold: 0.85\n"
    )


def _setup(repo: Path, yaml: str, expected: str) -> Path:
    (repo / "harness.yaml").write_text("version: 1\nproject_name: t\n", encoding="utf-8")
    bot_dir = repo / ".hkit/bots/test-bot"
    bot_dir.mkdir(parents=True)
    (bot_dir / "bot.yaml").write_text(yaml, encoding="utf-8")
    (bot_dir / "answer-key.md").write_text(expected, encoding="utf-8")
    for name, body in (("d.md", "# dreamer\n"), ("l.md", "# lucid\n"), ("a.md", "# architect\n")):
        (bot_dir / name).write_text(body, encoding="utf-8")
    return bot_dir


def _write_record(path: Path, pass_flag: bool = True) -> None:
    record = {
        "iteration": 2,
        "timestamp_utc": datetime.now(UTC).isoformat(),
        "version": 3,
        "score": 0.9,
        "pass": pass_flag,
        "tokens": 10,
        "cost_usd": 0.02,
        "duration_secs": 1.0,
        "model": "test/model",
        "change_type": "none",
        "approved": pass_flag,
    }
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(record) + "\n", encoding="utf-8")


def _orchestrate(bot_dir: Path, repo: Path) -> int:
    return main(["orchestrate", "--bot", str(bot_dir / "bot.yaml"), "--repo", str(repo)])


def test_contract_version(capsys: pytest.CaptureFixture[str]) -> None:
    assert main(["--contract-version"]) == 0
    assert capsys.readouterr().out.strip() == "1"


def test_verify_eval_rejects_missing_repo(tmp_path: Path) -> None:
    answer_key = tmp_path / "answer-key.md"
    answer_key.write_text("# ak\n", encoding="utf-8")
    assert main(["eval", "--eval", str(answer_key), "--bot", "x", "--repo", str(tmp_path)]) == 1


def test_mine_rejects_missing_repo(tmp_path: Path) -> None:
    assert main(["mine", "--bot", "x", "--repo", str(tmp_path)]) == 1


def test_bootstrap_creates_structure(tmp_path: Path) -> None:
    (tmp_path / "harness.yaml").write_text("version: 1\nproject_name: test\n", encoding="utf-8")
    assert (
        main(
            [
                "bootstrap",
                "--name",
                "test-bot",
                "--level",
                "2",
                "--fs-globs",
                "src/**",
                "--repo",
                str(tmp_path),
            ]
        )
        == 0
    )
    bot_dir = tmp_path / ".hkit/bots/test-bot"
    for name in ("bot.yaml", "dreamer.md", "lucid.md", "architect.md", "answer-key.md"):
        assert (bot_dir / name).exists()
    assert (bot_dir / "versions").is_dir()


def test_emit_iteration_writes_file(tmp_path: Path) -> None:
    emit_iteration("b", "success", 1.0, 10, 0.01, tmp_path)
    metrics = tmp_path / ".storage/metrics/dream_loop.prom"
    assert metrics.exists()
    assert 'dream_loop_iteration_total{bot="b",result="success"} 1' in metrics.read_text()


def test_status_quality_cost_read_real_telemetry(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = telemetry_path(tmp_path, "bot")
    _write_record(path)
    records = load_records(tmp_path, "bot")
    assert len(filter_since(records, "7d")) == 1
    assert len(filter_since(records, "30d")) == 1
    assert main(["dream-loop", "status", "--bot", "bot", "--repo", str(tmp_path)]) == 0
    assert (
        main(["dream-loop", "quality", "--bot", "bot", "--repo", str(tmp_path), "--since", "7d"])
        == 0
    )
    assert main(["dream-loop", "architect-report", "--bot", "bot", "--repo", str(tmp_path)]) == 0
    assert (
        main(["dream-loop", "cost", "--bot", "bot", "--repo", str(tmp_path), "--since", "30d"]) == 0
    )
    assert (
        main(
            [
                "dream-loop",
                "trace",
                "--bot",
                "bot",
                "--repo",
                str(tmp_path),
                "--iteration",
                "2",
            ]
        )
        == 0
    )
    output = capsys.readouterr().out
    assert "iterations=1" in output
    assert "total_cost=0.0200" in output


def test_no_telemetry_is_safe(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    assert main(["dream-loop", "status", "--bot", "missing", "--repo", str(tmp_path)]) == 0
    assert (
        main(
            ["dream-loop", "quality", "--bot", "missing", "--repo", str(tmp_path), "--since", "all"]
        )
        == 0
    )
    assert "status=pending" in capsys.readouterr().out


def test_parses_opencode_multiline_jsonl() -> None:
    stream = (
        '{"type":"step_start"}\n'
        '{"type":"reasoning","part":{"text":"thinking"}}\n'
        '{"type":"text","part":{"text":"line one"}}\n'
        '{"type":"text","part":{"text":"line two"}}\n'
        '{"type":"step_finish","part":{"cost":0.015,"tokens":{"input":10,"output":32}}}\n'
    )
    out = parse_opencode_jsonl(stream)
    assert out["text"] == "line one\nline two"
    assert out["tokens"] == 42
    assert out["cost_usd"] == pytest.approx(0.015)


def test_resolves_model_chain(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    _clean_llm_env(monkeypatch)
    monkeypatch.setenv("HKIT_DREAM_MODEL", "override/model")
    assert resolve_model(tmp_path, "dreamer") == "override/model"

    monkeypatch.delenv("HKIT_DREAM_MODEL")
    bindir = tmp_path / "bin"
    bindir.mkdir()
    fake = bindir / "hkit"
    fake.write_text(
        "#!/bin/sh\n"
        'for arg in "$@"; do\n'
        '  if [ "$arg" = "dreamer" ]; then\n'
        '    printf \'%s\' \'{"pool":"dreamer","primary":"custom/model"}\'\n'
        "    exit 0\n"
        "  fi\n"
        "done\n"
        "printf '%s' '{}'\n",
        encoding="utf-8",
    )
    fake.chmod(0o755)
    monkeypatch.setenv("PATH", f"{bindir}:{os.environ['PATH']}")
    assert resolve_model(tmp_path, "dreamer") == "custom/model"
    assert resolve_model(tmp_path, "unknown") == DEFAULT_MODEL


def test_offline_pass_writes_verdict_and_telemetry(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    _clean_llm_env(monkeypatch)
    monkeypatch.setenv("HKIT_DREAM_OFFLINE", "1")
    monkeypatch.setenv("HIKIT_AUTO_APPROVE", "1")
    bot_dir = _setup(tmp_path, _bot_yaml(2, 2), "expected: dreamer\n")
    assert _orchestrate(bot_dir, tmp_path) == 0
    assert (bot_dir / "outputs/output.md").exists()
    verdict = json.loads((bot_dir / "verdict.json").read_text(encoding="utf-8"))
    assert verdict["pass"]
    telemetry = telemetry_path(tmp_path, "test-bot").read_text(encoding="utf-8")
    assert '"approved":true' in telemetry


def test_offline_fail_proposes_version(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    _clean_llm_env(monkeypatch)
    monkeypatch.setenv("HKIT_DREAM_OFFLINE", "1")
    bot_dir = _setup(tmp_path, _bot_yaml(1, 2), "expected: missing-marker\n")
    assert _orchestrate(bot_dir, tmp_path) == 1
    assert (bot_dir / "versions/v2-dreamer.md").exists()


def test_real_llm_path_via_fake_opencode(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    _clean_llm_env(monkeypatch)
    bot_dir = _setup(tmp_path, _bot_yaml(1, 1), "expected: REAL-LLM-OK\n")
    fake = tmp_path / "fake-opencode.sh"
    fake.write_text(
        '#!/bin/sh\nprintf \'%s\' \'{"text":"REAL-LLM-OK","tokens":7,"cost":0.02}\'\n',
        encoding="utf-8",
    )
    fake.chmod(0o755)
    monkeypatch.setenv("HKIT_OPENCODE_BIN", str(fake))
    assert _orchestrate(bot_dir, tmp_path) == 0
    telemetry = telemetry_path(tmp_path, "test-bot").read_text(encoding="utf-8")
    assert '"cost_usd":0.04' in telemetry


def test_multi_iteration_refines_and_promotes_dreamer_prompt(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    _clean_llm_env(monkeypatch)
    monkeypatch.setenv("HKIT_AUTO_APPROVE", "1")
    bot_dir = _setup(tmp_path, _bot_yaml(2, 2), "expected: GOLD\n")
    fake = tmp_path / "fake-opencode"
    fake.write_text(
        "#!/usr/bin/env python3\n"
        "import json, sys\n"
        "prompt = sys.argv[-1]\n"
        "def emit(text, tokens=5, cost=0.01):\n"
        '    print(json.dumps({"type": "text", "part": {"text": text}}))\n'
        '    print(json.dumps({"type": "step_finish", "part": {"tokens": {"total": tokens}, '
        '"cost": cost}}))\n'
        'if "You are the implementer agent" in prompt:\n'
        '    emit("GOOD-V2" if "REFINED-V2" in prompt else "BAD-V1")\n'
        'elif "You are the reviewer agent" in prompt:\n'
        '    ok = "GOOD-V2" in prompt\n'
        '    verdict = {"score": 1.0 if ok else 0.0, "pass": ok, "cases": [], '
        '"rationale": "checked"}\n'
        '    emit("```json\\n" + json.dumps(verdict) + "\\n```")\n'
        "else:\n"
        '    emit("# REFINED-V2\\n")\n',
        encoding="utf-8",
    )
    fake.chmod(0o755)
    monkeypatch.setenv("HKIT_OPENCODE_BIN", str(fake))
    assert _orchestrate(bot_dir, tmp_path) == 0
    assert (bot_dir / "d.md").read_text(encoding="utf-8").strip() == "# REFINED-V2"
    telemetry = telemetry_path(tmp_path, "test-bot").read_text(encoding="utf-8")
    assert len(telemetry.splitlines()) == 2


# SPEC-H25:AC-7 — every hkit opencode CLI call passes --standalone first.
def test_call_llm_passes_standalone_first(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    _clean_llm_env(monkeypatch)
    log = tmp_path / "argv.json"
    fake = tmp_path / "fake-opencode"
    fake.write_text(
        "#!/usr/bin/env python3\n"
        "import json, os, sys\n"
        "log = os.environ.get('FAKE_DREAM_ARGV_LOG')\n"
        "if log:\n"
        "    open(log, 'w').write(json.dumps(sys.argv[1:]))\n"
        "print(json.dumps({'type': 'text', 'part': {'text': 'ok'}}))\n"
        "print(json.dumps({'type': 'step_finish', 'part': "
        "{'tokens': {'total': 1}, 'cost': 0.01}}))\n",
        encoding="utf-8",
    )
    fake.chmod(0o755)
    monkeypatch.setenv("HKIT_OPENCODE_BIN", str(fake))
    monkeypatch.setenv("FAKE_DREAM_ARGV_LOG", str(log))
    result = call_llm(tmp_path, "model-x", "r", "p", "body", "context")
    argv = json.loads(log.read_text())
    assert argv[0] == "--standalone" and argv[1] == "run"
    assert result["text"] == "ok"


def test_orchestrate_accepts_bot_directory_path(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    _clean_llm_env(monkeypatch)
    monkeypatch.setenv("HKIT_DREAM_OFFLINE", "1")
    bot_dir = _setup(tmp_path, _bot_yaml(1, 1), "expected: offline\n")
    assert run_orchestrate(bot_dir, tmp_path) == 0
