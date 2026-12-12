"""Contract tests for the SPEC-H39 feature A/B runner (harness/feature_ab/runner.py).

No real opencode, no network: only pure helpers, a throwaway git repo and a fake home.
"""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

import pytest
import yaml

from harness.feature_ab import runner

ROOT = Path(__file__).resolve().parents[2]


def _git(cwd: Path, *args: str) -> str:
    p = subprocess.run(
        ["git", "-c", "user.name=t", "-c", "user.email=t@invalid", *args],
        cwd=cwd,
        capture_output=True,
        text=True,
        check=True,
    )
    return p.stdout


YAML = "version: 1\nproject_name: x\nstacks:\n  - rust\nfeatures:\n  anti_loop: off\n  code_quality: off\nverify_rules:\n  - paths: ['a']\n"


def test_set_features_block_replaces_and_preserves_other_keys():
    modes = runner.arm_modes("shadow")
    out = runner.set_features_block(YAML, modes)
    before, after = yaml.safe_load(YAML), yaml.safe_load(out)
    assert after["features"] == modes
    assert {k: v for k, v in after.items() if k != "features"} == {k: v for k, v in before.items() if k != "features"}
    assert out.count("features:") == 1
    assert "verify_rules:\n  - paths: ['a']\n" in out


def test_set_features_block_appends_when_absent():
    text = "version: 1\nstacks: [rust]"  # no trailing newline
    out = runner.set_features_block(text, runner.arm_modes("deny"))
    assert out.startswith("version: 1\nstacks: [rust]\n")
    assert yaml.safe_load(out)["features"] == runner.arm_modes("deny")


def test_arm_modes_cover_schema_groups():
    schema = json.loads((ROOT / "schemas" / "harness_config.schema.json").read_text())
    keys = set(schema["properties"]["features"]["properties"])
    assert set(runner.arm_modes("deny")) == keys == set(runner.GROUPS)
    assert set(runner.arm_modes("deny").values()) == {"deny"}
    assert set(runner.arm_modes("shadow").values()) == {"shadow"}
    assert runner.arm_modes("noharness") is None


def test_build_env_scrubs_and_sets(monkeypatch, tmp_path):
    monkeypatch.setenv("HKIT_X", "1")
    monkeypatch.setenv("ORCA_Y", "2")
    monkeypatch.setenv("KEEP_ME", "3")
    env = runner.build_env(tmp_path / "w", tmp_path / "xdg")
    assert "HKIT_X" not in env and "ORCA_Y" not in env
    assert env["KEEP_ME"] == "3"
    assert env["HKIT_NO_WRAP"] == "1"
    assert env["PWD"] == str(tmp_path / "w")
    assert env["XDG_CONFIG_HOME"] == str(tmp_path / "xdg")


# SPEC-H48:AC-2 — foreign VIRTUAL_ENV and its bin are dropped from env/PATH
def test_build_env_drops_foreign_venv(monkeypatch, tmp_path):
    monkeypatch.setenv("VIRTUAL_ENV", "/x/.venv")
    monkeypatch.setenv("PATH", "/x/.venv/bin/:/usr/bin")
    monkeypatch.setenv("KEEP_ME", "3")
    env = runner.build_env(tmp_path / "w", tmp_path / "xdg")
    assert "VIRTUAL_ENV" not in env
    assert "VIRTUAL_ENV_PROMPT" not in env
    assert env["PATH"] == "/usr/bin"
    assert env["KEEP_ME"] == "3"
    assert env["HKIT_NO_WRAP"] == "1"


def _fake_home(tmp_path: Path) -> Path:
    home = tmp_path / "home"
    (home / ".config" / "opencode" / "plugins").mkdir(parents=True)
    (home / ".config" / "opencode" / "plugins" / "hkit.ts").write_text("hkit")
    (home / ".config" / "opencode" / "plugins" / "other.js").write_text("other")
    (home / ".config" / "opencode" / "opencode.json").write_text("{}")
    (home / ".config" / "gh").mkdir()
    (home / ".config" / "gh" / "hosts.yml").write_text("h")
    return home


def test_make_xdg_noharness_drops_only_hkit_plugin(tmp_path):
    home = _fake_home(tmp_path)
    xdg = runner.make_xdg(home, tmp_path / "xdg_nh", with_hkit=False)
    oc = xdg / "opencode"
    assert not (oc / "plugins" / "hkit.ts").exists()
    assert (oc / "plugins" / "other.js").read_text() == "other"
    assert (oc / "opencode.json").is_file() and not oc.is_symlink()
    assert (xdg / "gh").is_symlink()


def test_make_xdg_with_hkit_keeps_plugin(tmp_path):
    home = _fake_home(tmp_path)
    xdg = runner.make_xdg(home, tmp_path / "xdg_d", with_hkit=True)
    assert (xdg / "opencode" / "plugins" / "hkit.ts").read_text() == "hkit"
    assert (xdg / "gh").is_symlink()


def _src_repo(tmp_path: Path) -> Path:
    src = tmp_path / "src"
    src.mkdir()
    _git(src, "init", "-q", "-b", "main")
    (src / "a.txt").write_text("a")
    _git(src, "add", "-A")
    _git(src, "commit", "-qm", "init")
    _git(src, "checkout", "-qb", "side")
    (src / "harness" / "feature_ab").mkdir(parents=True)
    (src / "harness" / "feature_ab" / "x.txt").write_text("hidden")
    _git(src, "add", "-A")
    _git(src, "commit", "-qm", "hidden")
    _git(src, "checkout", "-q", "main")
    return src


# SPEC-H39:AC-2 — the clone at the pin leaks no feature_ab ref and keeps no remote.
def test_clone_at_pin_has_no_leak_and_no_remote(tmp_path):
    src = _src_repo(tmp_path)
    pin = _git(src, "rev-parse", "main").strip()
    clone = runner.make_clone(src, pin, tmp_path / "work")
    assert _git(clone, "remote").strip() == ""
    runner.assert_no_leak(clone)  # does not raise
    with pytest.raises(runner.LeakError):
        runner.assert_no_leak(src)  # all refs: side branch has harness/feature_ab/


def test_pending_skips_ok_only():
    plan = [("s", "deny", 0, "m"), ("s", "shadow", 0, "m"), ("s", "deny", 0, "other")]
    rows = [
        {"task": "s", "arm": "deny", "rep": 0, "model": "m", "status": "ok"},
        {"task": "s", "arm": "shadow", "rep": 0, "model": "m", "status": "error"},
    ]
    assert runner.pending(plan, rows) == [("s", "shadow", 0, "m"), ("s", "deny", 0, "other")]


def test_features_profile_and_rule_counts():
    ev = [
        {"features_profile": "aaa", "rule_id": "R1", "decision": "deny"},
        {"features_profile": "bbb", "rule_id": "R1", "decision": "allow", "shadow_of": "deny"},
        {"features_profile": "bbb", "rule_id": "R2", "decision": "allow", "shadow_of": "deny"},
        {"features_profile": "bbb", "rule_id": "HG-POST-COMPACT", "decision": "allow", "shadow_of": "allow"},
        {"features_profile": "bbb", "rule_id": "HG-POST-COMPACT", "decision": "allow"},
        {"features_profile": None, "decision": "allow"},
    ]
    assert runner.features_profile(ev) == "bbb"
    assert runner.features_profile([]) == "noharness"
    assert runner.features_profile([{"features_profile": None}]) == "noharness"
    zero = {"deny": 0, "allow": 0, "shadow_deny": 0, "shadow_allow": 0}
    assert runner.rule_counts(ev) == {
        "R1": {**zero, "deny": 1, "shadow_deny": 1},
        "R2": {**zero, "shadow_deny": 1},
        "HG-POST-COMPACT": {**zero, "allow": 1, "shadow_allow": 1},
    }


def test_parse_session_id():
    out = '{"type":"step_start"}\nnot json\n{"type":"text","sessionID":"ses_abc","part":{"sessionID":"ses_zzz"}}\n'
    assert runner.parse_session_id(out) == "ses_abc"
    assert runner.parse_session_id('{"type":"x"}\n') is None
    assert runner.parse_session_id("") is None


def test_batch_refuses_when_serve_running(monkeypatch, tmp_path, capsys):
    monkeypatch.setattr(runner, "ps_output", lambda: "123 /x/opencode.real serve --service --port 1\n")

    def boom(*a, **k):
        raise AssertionError("must not run")

    monkeypatch.setattr(runner, "run_one", boom)
    rc = runner.main(["--model", "m", "--repo", str(tmp_path), "--results", str(tmp_path / "r.jsonl")])
    assert rc == 2
    assert "serve" in capsys.readouterr().err
    assert not (tmp_path / "r.jsonl").exists()


def test_noharness_guard_flags_existing_events(tmp_path):
    clone = tmp_path / "c"
    ev = clone / ".storage" / "harness" / "hook_events.jsonl"
    assert runner.noharness_violation(clone) is False
    ev.parent.mkdir(parents=True)
    ev.write_text("{}\n")
    assert runner.noharness_violation(clone) is True
    assert runner.arm_status("noharness", clone) == "invalid_noharness"
    assert runner.arm_status("deny", clone) == "ok"


def test_diff_vs_base_counts_agent_commits(tmp_path):
    src = _src_repo(tmp_path)
    base = _git(src, "rev-parse", "HEAD").strip()
    (src / "new.py").write_text("x")
    _git(src, "add", "-A")
    _git(src, "commit", "-qm", "agent work")
    (src / "untracked.txt").write_text("u")
    n, patch, commits = runner.diff_vs_base(src, base)
    assert (n, commits) == (2, 1)
    assert "new.py" in patch and "untracked.txt" in patch


# --- SPEC-H39 T05a: `<group>-off` ablation arms --------------------------------


def test_arm_modes_off_arm_ablates_one_group():
    for group in ("completion_proof", "anti_loop"):
        modes = runner.arm_modes(f"{group}-off")
        assert set(modes) == set(runner.GROUPS)
        assert modes[group] == "off"
        assert all(m == "deny" for g, m in modes.items() if g != group)


def test_arm_modes_rejects_non_toggleable_and_unknown_arms():
    for arm in ("safety-off", "routing-off", "bogus"):
        with pytest.raises(ValueError):
            runner.arm_modes(arm)


def test_set_features_block_with_off_arm():
    out = runner.set_features_block(YAML, runner.arm_modes("completion_proof-off"))
    assert yaml.safe_load(out)["features"]["completion_proof"] == "off"


def test_main_rejects_invalid_arm_before_running(monkeypatch, capsys):
    monkeypatch.setattr(runner, "ps_output", lambda: "")

    def boom(*a, **k):
        raise AssertionError("must not run")

    monkeypatch.setattr(runner, "run_one", boom)
    rc = runner.main(["--model", "m", "--arms", "deny,bogus"])
    assert rc == 2
    assert "bogus" in capsys.readouterr().err


def _arm_repo(tmp_path: Path) -> Path:
    repo = tmp_path / "repo"
    repo.mkdir()
    (repo / "harness.yaml").write_text("version: 1\nproject_name: t06\nfeatures:\n  anti_loop: deny\n")
    _git(repo, "init", "-q")
    _git(repo, "add", ".")
    _git(repo, "commit", "-qm", "init")
    return repo


def test_receipt_arm_keeps_all_groups_deny_and_writes_the_top_level_key(tmp_path):
    repo = _arm_repo(tmp_path)
    runner._prepare_arm(repo, "completion_proof-receipt")
    cfg = yaml.safe_load((repo / "harness.yaml").read_text())
    assert cfg["completion_proof_auto_verify"] == "receipt"
    assert cfg["features"] == {g: "deny" for g in runner.GROUPS}
    assert runner.arm_modes("completion_proof-receipt") == {g: "deny" for g in runner.GROUPS}
    assert not _git(repo, "status", "--porcelain").strip()


def test_set_top_level_key_replaces_and_appends():
    text = "version: 1\ncompletion_proof_auto_verify: always\nstacks: [rust]\n"
    out = runner.set_top_level_key(text, "completion_proof_auto_verify", "receipt")
    cfg = yaml.safe_load(out)
    assert out.count("completion_proof_auto_verify:") == 1
    assert cfg["completion_proof_auto_verify"] == "receipt"
    assert cfg["stacks"] == ["rust"]


def test_classify_flaky_uses_the_tree_hash_and_the_recheck():
    assert runner.classify_flaky(["h1"], "h1", True) == {
        "flaky": True,
        "real_catches": 0,
    }
    assert runner.classify_flaky(["h1"], "h2", True) == {
        "flaky": False,
        "real_catches": 1,
    }
    assert runner.classify_flaky(["h1"], "h1", False) == {
        "flaky": False,
        "real_catches": 1,
    }
    assert runner.classify_flaky([], "h1", True) == {
        "flaky": False,
        "real_catches": 0,
    }


def test_end_gate_records_reads_the_append_log(tmp_path):
    log = tmp_path / ".storage" / "receipts" / "end-gate.log"
    log.parent.mkdir(parents=True)
    log.write_text(
        '{"outcome":"HG-STOP-VERDICT-FAIL","auto_verify_s":61,"tree_hash":"h1"}\n'
        '{"outcome":"HG-STOP-SCOPED-RECEIPT","auto_verify_s":0,"tree_hash":"h1"}\n'
        "not json\n"
    )
    recs = runner.end_gate_records(tmp_path)
    assert [r["outcome"] for r in recs] == [
        "HG-STOP-VERDICT-FAIL",
        "HG-STOP-SCOPED-RECEIPT",
    ]
    assert recs[0]["auto_verify_s"] == 61
    assert runner.end_gate_records(tmp_path / "missing") == []


# SPEC-H39:AC-1 SPEC-H39:AC-2 SPEC-H39:AC-3 SPEC-H39:AC-4
# The task suite, the runner tests and the two reports ship together.
def test_task_suite_and_reports_cover_the_baseline_and_ablation():
    repo = Path(__file__).resolve().parents[2]
    for task in ("s", "m", "c", "z"):
        root = repo / "harness/feature_ab/tasks" / task
        assert (root / "TASK.md").is_file(), f"{task} has no TASK.md"
        assert (root / "rubric.md").is_file(), f"{task} has no rubric.md"
        assert (root / "reference.patch").is_file(), f"{task} has no reference.patch"
        assert any(p.name.startswith("hidden") for p in root.iterdir()), f"{task} has no hidden test"

    baseline = (repo / "docs/reports/2026-12-02-feature-baseline.md").read_text(encoding="utf-8")
    assert "SPEC-H39" in baseline
    for section in ("## 1. Outcomes", "## 2. Cost per arm", "## 3. Trigger rates", "## 4. Caveats"):
        assert section in baseline, f"baseline missing {section}"
    for arm in ("deny", "shadow", "noharness"):
        assert arm in baseline, f"baseline missing arm {arm}"
    assert "hy4-flash" in baseline and "Wilson" in baseline

    ablation = (repo / "docs/reports/2026-12-02-feature-ablation.md").read_text(encoding="utf-8")
    for section in ("## 1. Outcomes", "## 2. Cost", "## 6. Verdicts (AC-4)"):
        assert section in ablation, f"ablation missing {section}"
    assert "completion_proof" in ablation
