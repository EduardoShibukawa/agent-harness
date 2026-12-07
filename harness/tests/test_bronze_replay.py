"""Contract tests for harness/bronze_replay.py (SPEC-H43 T04).

No real hkit and no network: a fake binary written into tmp_path decides by substring.
"""

from __future__ import annotations

import json
import stat
from pathlib import Path

from harness import bronze_replay

FAKE = """#!/usr/bin/env python3
import json, os, sys
payload = json.load(sys.stdin)
record = os.environ.get("HKIT_RECORD")
if record:
    payload["_cwd_entries"] = sorted(os.listdir(payload["cwd"]))
    with open(record, "a") as fh:
        fh.write(json.dumps(payload) + "\\n")
deny = DENY_ON and "DENYME" in payload["tool_input"]["command"]
print("HG-BRONZE-READONLY blocked" if deny else "ok", file=sys.stderr)
sys.exit(2 if deny else 0)
"""


def fake_hkit(tmp_path: Path, deny: bool = False) -> str:
    tmp_path.mkdir(parents=True, exist_ok=True)
    path = tmp_path / "hkit"
    path.write_text(FAKE.replace("DENY_ON", str(deny)))
    path.chmod(path.stat().st_mode | stat.S_IEXEC)
    return str(path)


def event(command: str | None) -> dict:
    data = {"description": "x"} if command is None else {"command": command}
    return {"type": "tool", "part": {"state": {"input": data}}}


def write_run(runs: Path, name: str, commands: list[str | None]) -> None:
    directory = runs / name
    directory.mkdir(parents=True)
    lines = [json.dumps(event(c)) for c in commands]
    lines += ["not json", json.dumps({"type": "text"}), json.dumps({"part": {"state": {}}})]
    (directory / "stdout.jsonl").write_text("\n".join(lines) + "\n")


def fixture(runs: Path) -> None:
    write_run(runs, "b-run", ["echo ok", "DENYME one", None])
    write_run(runs, "a-run", ["cargo fmt --all", "DENYME two", "git status --short"])


def test_commands_keeps_only_command_strings(tmp_path):
    write_run(tmp_path, "one", ["echo a", None, "echo b"])
    assert bronze_replay.runs(tmp_path) == {"one": ["echo a", "echo b"]}


# SPEC-H43:AC-5 — the replay reports Bronze denies per run before and after.
def test_counts_denies_per_run_before_and_after(tmp_path, capsys):
    runs = tmp_path / "runs"
    fixture(runs)
    after = fake_hkit(tmp_path, deny=True)
    before = fake_hkit(tmp_path / "before")
    code = bronze_replay.main(["--runs-dir", str(runs), "--hkit", before, "--hkit-after", after])
    out = capsys.readouterr().out
    assert code == 1, "a new deny must exit 1"
    assert "before: 0 HG-BRONZE-READONLY denies" in out
    assert "after:  2 HG-BRONZE-READONLY denies" in out
    assert "new denies: 2" in out


def test_json_shape_and_per_run_counts(tmp_path, capsys):
    runs = tmp_path / "runs"
    fixture(runs)
    binary = fake_hkit(tmp_path, deny=True)
    code = bronze_replay.main(["--runs-dir", str(runs), "--hkit", binary, "--json"])
    data = json.loads(capsys.readouterr().out)
    assert code == 0, "the same binary cannot produce a new deny"
    assert data["before"] == 2 and data["after"] is None
    assert data["runs"] == {"a-run": 1, "b-run": 1}
    assert data["changed"] == [] and data["new_denies"] == []
    assert data["commands"] == 5 and data["runs_total"] == 2


def test_payload_is_isolated_and_sessions_are_fresh(tmp_path, monkeypatch):
    runs = tmp_path / "runs"
    write_run(runs, "one", ["echo a", "echo b"])
    record = tmp_path / "payloads.jsonl"
    monkeypatch.setenv("HKIT_RECORD", str(record))
    binary = fake_hkit(tmp_path)
    assert bronze_replay.main(["--runs-dir", str(runs), "--hkit", binary]) == 0
    payloads = [json.loads(line) for line in record.read_text().splitlines()]
    assert [p["tool_input"]["command"] for p in payloads] == ["echo a", "echo b"]
    assert {p["hook_event_name"] for p in payloads} == {"PreToolUse"}
    assert len({p["session_id"] for p in payloads}) == 2, "commands must not share a session"
    assert {tuple(p["_cwd_entries"]) for p in payloads} == {("harness.yaml",)}
    assert {p["cwd"] != str(Path.cwd()) for p in payloads} == {True}


def test_empty_runs_dir_is_refused(tmp_path, capsys):
    binary = fake_hkit(tmp_path)
    assert bronze_replay.main(["--runs-dir", str(tmp_path / "none"), "--hkit", binary]) == 2
    assert "stdout.jsonl" in capsys.readouterr().err
