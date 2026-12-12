"""Contract tests for the SPEC-H41 T02 host (harness/feature_ab/claude_host.py, atlas_env.py).

No Claude call, no atlas build and no network: pure helpers, a throwaway git
repo and a fake home.
"""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

import pytest

from harness.feature_ab import atlas_env, claude_host


def _git(cwd: Path, *args: str) -> str:
    p = subprocess.run(
        ["git", "-c", "user.name=t", "-c", "user.email=t@invalid", *args],
        cwd=cwd,
        capture_output=True,
        text=True,
        check=True,
    )
    return p.stdout


# --------------------------------------------------------------------------- atlas env


def test_atlas_config_disables_setup_side_effects(tmp_path):
    cfg = atlas_env.atlas_config(tmp_path / "repo")
    assert cfg["update"] == {"enabled": False, "notify": False}
    assert cfg["models"]["auto_download"] is False
    assert cfg["models"]["files"] == [atlas_env.MODEL_FILE]
    assert cfg["code"]["roots"] == [{"name": "repo", "root": str(tmp_path / "repo")}]
    assert cfg["db"] == "state/atlas.sqlite"


def test_write_config_is_json_at_atlas_home(tmp_path):
    home = tmp_path / "atlas"
    path = atlas_env.write_config(home, tmp_path / "repo")
    assert path == home / "atlas.json"
    assert json.loads(path.read_text()) == atlas_env.atlas_config(tmp_path / "repo")


def test_check_pin_accepts_only_the_pinned_commit(tmp_path, monkeypatch):
    src = tmp_path / "src"
    src.mkdir()
    _git(src, "init", "-q")
    (src / "a").write_text("a")
    _git(src, "add", "-A")
    _git(src, "commit", "-qm", "pin")
    sha = _git(src, "rev-parse", "HEAD").strip()
    monkeypatch.setattr(atlas_env, "ATLAS_COMMIT", sha)
    assert atlas_env.check_pin(src) == sha
    monkeypatch.setattr(atlas_env, "ATLAS_COMMIT", "0" * 40)
    with pytest.raises(atlas_env.AtlasEnvError, match="pinned"):
        atlas_env.check_pin(src)


def test_stage_plugin_points_at_the_source_built_binary(tmp_path):
    src = tmp_path / "atlas-src"
    for rel in atlas_env.PLUGIN_FILES:
        (src / rel).parent.mkdir(parents=True, exist_ok=True)
        (src / rel).write_text(rel)
    built = tmp_path / "build" / "atlas"
    built.parent.mkdir()
    built.write_text("binary")
    plugin = atlas_env.stage_plugin(src, built, tmp_path / "plugin")
    assert (plugin / "bin" / "atlas").read_text() == "binary"
    assert (plugin / "hooks" / "hooks.json").read_text() == "hooks/hooks.json"
    assert (plugin / ".claude-plugin" / "plugin.json").is_file()


def test_no_project_settings_absent_is_fine_and_present_fails(tmp_path):
    atlas_env.no_project_settings(tmp_path)
    (tmp_path / ".claude").mkdir()
    (tmp_path / ".claude" / "settings.local.json").write_text("{}")
    with pytest.raises(atlas_env.AtlasEnvError, match="project settings"):
        atlas_env.no_project_settings(tmp_path)


def test_recall_mode_follows_the_pinned_model_file(tmp_path):
    home = tmp_path / "atlas"
    assert atlas_env.recall_mode(home) == "lexical"
    (home / "models").mkdir(parents=True)
    (home / "models" / atlas_env.MODEL_FILE["file"]).write_bytes(b"x")
    assert atlas_env.recall_mode(home) == "semantic"


def test_env_sets_atlas_home_only():
    out = atlas_env.env(Path("/tmp/atlas"), base={"KEEP": "1"})
    assert out == {"KEEP": "1", "ATLAS_HOME": "/tmp/atlas"}


# --------------------------------------------------------------------------- claude host


def test_claude_env_isolates_and_drops_parent_auth(tmp_path):
    base = {"ANTHROPIC_BASE_URL": "https://leak", "ANTHROPIC_AUTH_TOKEN": "t", "KEEP": "1"}
    env = claude_host.claude_env(tmp_path / "run", base=base, api_key="k")
    assert env["HOME"] == str(tmp_path / "run" / "home")
    assert env["CLAUDE_CONFIG_DIR"] == str(tmp_path / "run" / "claude")
    assert env["ATLAS_HOME"] == str(tmp_path / "run" / "atlas")
    assert "ANTHROPIC_BASE_URL" not in env and "ANTHROPIC_AUTH_TOKEN" not in env
    assert env["ANTHROPIC_API_KEY"] == "k" and env["KEEP"] == "1"
    for name in ("home", "claude", "atlas"):
        assert (tmp_path / "run" / name).is_dir()


def test_seed_auth_copies_minimal_credential(tmp_path):
    src, dest = tmp_path / "src", tmp_path / "dest"
    assert claude_host.seed_auth(src, dest) is False
    cred = src / ".claude" / ".credentials.json"
    cred.parent.mkdir(parents=True)
    cred.write_text("{}")
    assert claude_host.seed_auth(src, dest) is True
    assert (dest / ".claude" / ".credentials.json").read_text() == "{}"


def test_owner_fingerprint_detects_create_modify_and_absent(tmp_path):
    home = tmp_path / "home"
    home.mkdir()
    before = claude_host.owner_fingerprint(home)
    assert before[".zshrc"] == "absent"
    (home / ".zshrc").write_text("a")
    after = claude_host.owner_fingerprint(home)
    assert claude_host.owner_changes(before, after) == [".zshrc"]
    (home / ".zshrc").write_text("b")
    assert claude_host.owner_changes(after, claude_host.owner_fingerprint(home)) == [".zshrc"]
    assert claude_host.owner_changes(before, before) == []


def test_owner_fingerprint_hashes_directory_trees(tmp_path):
    home = tmp_path / "home"
    atlas = home / "Library" / "Application Support" / "atlas"
    atlas.mkdir(parents=True)
    (atlas / "atlas.json").write_text("{}")
    before = claude_host.owner_fingerprint(home)["Library/Application Support/atlas"]
    assert before != "absent"
    (atlas / "state").mkdir()
    (atlas / "state" / "atlas.sqlite").write_bytes(b"db")
    assert claude_host.owner_changes(
        {"d": before}, {"d": claude_host.owner_fingerprint(home)["Library/Application Support/atlas"]}
    )


def test_claude_cmd_carries_isolation_flags(tmp_path):
    cmd = claude_host.claude_cmd(
        "do it", plugin_dir=tmp_path / "p", settings=tmp_path / "s.json", allowed_tools=("Bash", "Edit")
    )
    assert cmd[:3] == ["claude", "-p", "do it"]
    assert cmd[cmd.index("--model") + 1] == claude_host.MODEL
    assert cmd[cmd.index("--output-format") + 1] == "json"
    assert cmd[cmd.index("--plugin-dir") + 1] == str(tmp_path / "p")
    assert cmd[cmd.index("--settings") + 1] == str(tmp_path / "s.json")
    assert cmd[cmd.index("--allowed-tools") + 1] == "Bash,Edit"


def test_parse_claude_json_reads_usage_and_cost():
    payload = {
        "result": "OK",
        "is_error": False,
        "session_id": "ses_1",
        "num_turns": 2,
        "duration_ms": 1234,
        "total_cost_usd": 0.0042,
        "usage": {
            "input_tokens": 10,
            "output_tokens": 5,
            "cache_read_input_tokens": 100,
            "cache_creation_input_tokens": 7,
        },
    }
    parsed = claude_host.parse_claude_json("noise\n" + json.dumps(payload))
    assert (parsed["tokens_input"], parsed["tokens_output"]) == (10, 5)
    assert (parsed["tokens_cache_read"], parsed["tokens_cache_creation"]) == (100, 7)
    assert parsed["tokens_active"] == 22
    assert parsed["cost_usd"] == pytest.approx(0.0042)
    assert parsed["session_id"] == "ses_1" and parsed["is_error"] is False


def test_parse_claude_json_rejects_payload_without_object():
    with pytest.raises(claude_host.ClaudeHostError):
        claude_host.parse_claude_json("plain text")


def test_hook_order_merges_hkit_and_atlas_by_timestamp():
    hkit = [
        {"timestamp_utc": "2026-12-02T00:00:02Z", "phase": "post", "rule_id": "HG-POST-RESET", "decision": "allow"},
        {"timestamp_utc": "2026-12-02T00:00:04Z", "phase": "stop", "rule_id": "HG-STOP-AUTO-VERIFY-PASS"},
    ]
    atlas = [{"timestamp": "2026-12-02T00:00:03Z", "event": "PreToolUse", "tool_name": "Bash"}]
    trace = claude_host.hook_order(hkit, atlas)
    assert [(r["at"], r["source"]) for r in trace] == [
        ("2026-12-02T00:00:02Z", "hkit"),
        ("2026-12-02T00:00:03Z", "atlas"),
        ("2026-12-02T00:00:04Z", "hkit"),
    ]
    assert trace[1]["phase"] == "PreToolUse" and trace[1]["rule"] == "Bash"


def test_atlas_tail_detection_is_separate_from_gate_denies():
    tailed = "cargo test || echo atlas-exit-nonzero"
    assert claude_host.had_atlas_tail(tailed) is True
    assert claude_host.had_atlas_tail("cargo test") is False
    assert claude_host.rewrite_count([tailed, "git status"]) == 1


def test_probe_ok_requires_a_clean_result():
    ok = json.dumps({"result": "OK", "is_error": False})
    assert claude_host.probe_ok(ok) is True
    assert claude_host.probe_ok(json.dumps({"result": "", "is_error": False})) is False
    assert claude_host.probe_ok(json.dumps({"result": "x", "is_error": True})) is False
    assert claude_host.probe_ok("not json") is False


def test_arm_helpers_partition_the_four_arms():
    assert [a for a in claude_host.ARMS if claude_host.arm_uses_hkit(a)] == ["hkit", "hkit_atlas"]
    assert [a for a in claude_host.ARMS if claude_host.arm_uses_atlas(a)] == ["atlas", "hkit_atlas"]


# SPEC-H41:AC-1 SPEC-H41:AC-2 SPEC-H41:AC-3 SPEC-H41:AC-4 SPEC-H41:AC-5
# The two Track A/B reports ship with the mechanism map, the isolation facts, the
# four-arm results and the per-idea decision.
def test_atlas_reports_carry_every_track():
    repo = Path(__file__).resolve().parents[2]
    idea = (repo / "docs/reports/2026-12-01-atlas-idea-map.md").read_text(encoding="utf-8")
    ab = (repo / "docs/reports/2026-12-02-atlas-ab.md").read_text(encoding="utf-8")
    assert "SPEC-H41" in idea
    for section in ("## 1. Summary", "## 2. Output, reads and tool surface", "## 4. Attribution"):
        assert section in idea, f"idea map missing {section}"
    for m in range(1, 12):
        assert f"| M{m} |" in idea, f"idea map missing M{m}"
    assert "Apache-2.0" in idea and "NOTICE" in idea

    for section in (
        "## Reproduce",
        "## Setup facts",
        "## 1. Outcomes",
        "## 2. atlas command rewrite",
        "## 3. hkit gates",
        "## 7. Isolation and incidents",
        "## 8. Limits",
        "## 10. Decision per idea",
    ):
        assert section in ab, f"A/B report missing {section}"
    assert "n=10" in ab and "Wilson" in ab
    for arm in ("none", "hkit", "atlas", "hkit_atlas"):
        assert arm in ab, f"A/B report missing arm {arm}"
    assert "| M4 | Tool-list budget test | port |" in ab
