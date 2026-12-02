"""Offline boundary tests for the SPEC-H41 T03 batch driver (no model, no network, no atlas binary)."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

import pytest

from harness.feature_ab import atlas_env, claude_host, claude_runner as cr

SECRET_API = "sk-ant-api03-SECRETVALUE"
SECRET_OAUTH = "oauth-SECRETVALUE"
HKIT_HOOKS = {"Stop": [{"hooks": [{"type": "command", "command": "hkit hook stop --host claude"}]}]}


def _git(cwd: Path, *args: str) -> str:
    cmd = ["git", "-c", "user.name=t", "-c", "user.email=t@invalid", *args]
    return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, check=True).stdout


def test_settings_logger_in_every_arm_hkit_hooks_only_in_hkit_arms():
    for arm in claude_host.ARMS:
        hooks = cr.build_settings(arm, HKIT_HOOKS, "python log.py")["hooks"]
        assert {e["hooks"][0]["command"] for ev in ("PreToolUse", "PostToolUse") for e in hooks[ev]} == {
            "python log.py PreToolUse",
            "python log.py PostToolUse",
        }
        assert all(e["matcher"] == "*" for ev in ("PreToolUse", "PostToolUse") for e in hooks[ev])
        assert ("Stop" in hooks) == claude_host.arm_uses_hkit(arm)


def test_write_settings_is_outside_config_dir_and_logger_prints_nothing(tmp_path):
    clone = tmp_path / "repo"
    (clone / "adapters").mkdir(parents=True)
    (clone / "adapters" / "claude_settings.json").write_text(json.dumps({"hooks": HKIT_HOOKS}))
    path, hooklog = cr.write_settings(tmp_path, clone, "hkit")
    assert path.parent == tmp_path and "Stop" in json.loads(path.read_text())["hooks"]
    p = subprocess.run(
        [cr.sys.executable, str(tmp_path / "hooklog.py"), "PreToolUse"],
        input='{"tool_name": "Bash", "permission_mode": "bypassPermissions"}',
        capture_output=True,
        text=True,
    )
    assert p.stdout == "" and p.returncode == 0
    entry = json.loads(hooklog.read_text())
    assert entry["event"] == "PreToolUse" and entry["stdin"]["tool_name"] == "Bash"


@pytest.mark.parametrize(
    ("secret", "var", "other"),
    [
        (SECRET_API, "ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN"),
        (SECRET_OAUTH, "CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_API_KEY"),
    ],
)
def test_auth_routing_and_secret_never_reaches_row_or_scrubbed_text(tmp_path, monkeypatch, secret, var, other):
    monkeypatch.setenv("CLAUDE_CODE_OAUTH_TOKEN", "parent-token")
    monkeypatch.setenv("HKIT_X", "1")
    auth = tmp_path / "auth"
    auth.write_text(secret + "\n")
    got = cr.read_secret(auth)
    env = cr.run_env(tmp_path / "run", tmp_path / "clone", got, {"CLAUDE_AUTOCOMPACT_PCT_OVERRIDE": "5"})
    assert env[var] == secret and other not in env
    assert env["HOME"] == str(tmp_path / "run" / "home") and env["ATLAS_HOME"] == str(tmp_path / "run" / "atlas")
    assert "HKIT_X" not in env and env["CLAUDE_AUTOCOMPACT_PCT_OVERRIDE"] == "5"
    assert {"UV_CACHE_DIR", "UV_PYTHON_INSTALL_DIR", "CARGO_HOME", "RUSTUP_HOME"} <= set(env)
    assert secret not in cr.scrub(json.dumps({"error": f"boom {secret}", "n": 1}), secret)
    auth.write_text("a\nb\n")
    with pytest.raises(cr.BatchError):
        cr.read_secret(auth)


def test_clone_uses_atlas_ab_branch_prefix_and_leaves_no_branch(tmp_path):
    repo = tmp_path / "src"
    repo.mkdir()
    _git(repo, "init", "-q", "-b", "main")
    (repo / "f.txt").write_text("x")
    _git(repo, "add", "f.txt")
    _git(repo, "commit", "-qm", "c")
    seen: list[str] = []
    real = cr.rn._git

    def spy(cwd, *args):
        if args[:2] == ("branch", "-f"):
            seen.append(args[2])
        return real(cwd, *args)

    cr.rn._git, orig = spy, cr.rn._git
    try:
        clone = cr.make_clone(repo, "HEAD", tmp_path / "work")
    finally:
        cr.rn._git = orig
    assert seen and seen[0].startswith("atlas-ab/pin-") and not seen[0].startswith("feature-ab/")
    assert (clone / "f.txt").is_file() and "atlas-ab" not in _git(repo, "branch", "--list")


def test_recall_mismatch_fails_the_batch(tmp_path, monkeypatch):
    # first atlas run is semantic, the second finds no model file: a recall-mode mismatch stops the batch with exit 2
    modes = iter(["semantic", "lexical"])
    monkeypatch.setattr(cr, "preflight", lambda repo: {"bin": tmp_path, "plugin": tmp_path, "model_cache": tmp_path})
    monkeypatch.setattr(cr, "owner_fp", lambda: {"x": "same"})
    auth = tmp_path / "auth"
    auth.write_text(SECRET_API)

    def fake_run_one(repo, task, arm, rep, model, o, ctx):
        mode = next(modes)
        bad = ctx.setdefault("recall", mode) != mode
        return {"task": task, "arm": arm, "rep": rep, "model": model, "hidden_pass": False,
                "status": "recall_mismatch" if bad else "ok", "error": f"leaked {SECRET_API}"}  # fmt: skip

    monkeypatch.setattr(cr, "run_one", fake_run_one)
    results = tmp_path / "res" / "results.jsonl"
    argv = ["--arms", "atlas,hkit_atlas", "--auth-file", str(auth), "--results", str(results), "--repo", str(tmp_path)]
    assert cr.main(argv) == 2
    text = results.read_text() + results.with_suffix(".meta.json").read_text()
    assert len(results.read_text().splitlines()) == 2 and "recall" in text and SECRET_API not in text


PROBE_LIMIT = "You've hit your 5-hour limit · resets 4:30pm (America/Sao_Paulo)"


def test_usage_limited_detects_limits_and_ignores_normal_output():
    assert claude_host.usage_limited(PROBE_LIMIT, "", {})
    assert claude_host.usage_limited("", "", {"api_error_status": 429})
    assert claude_host.usage_limited("", "API Error: Overloaded", {})
    assert claude_host.usage_limited("", "", {"error": "rate_limit"})
    assert not claude_host.usage_limited("Fixed the bug, tests pass.", "warn: slow", {"is_error": False})


def test_usage_limited_run_skips_hidden_tests_and_keeps_artifacts(tmp_path, monkeypatch):
    out = json.dumps({"is_error": True, "num_turns": 1, "result": PROBE_LIMIT})
    monkeypatch.setattr(claude_host, "run", lambda *a: {"rc": 1, "out": out, "err": "", "timed_out": False})
    art = tmp_path / "art"
    art.mkdir()
    row: dict = {"task": "s", "arm": "none", "hidden_pass": False, "defect_escape": None, "status": "error"}
    cr.agent_call(tmp_path, {}, ["claude"], 5, None, art, row)
    assert row["_limited"] is True and (art / "result.txt").read_text() == PROBE_LIMIT

    def boom(*a):
        raise AssertionError("hidden tests must not run")

    monkeypatch.setattr(cr.rn, "_diff_and_hidden", boom)
    row.update(timed_out=False, _t0=0)
    ctx = {"bin": tmp_path, "secret": None}
    cr.after_run(tmp_path, tmp_path, tmp_path / "none.jsonl", art, row, ctx, tmp_path, {})
    got = (row["status"], row["error"], row["hidden_pass"], row["defect_escape"])
    assert got == ("usage_limit", "usage_limit", None, None) and (art / "result.txt").is_file()


def test_main_stops_after_first_usage_limit_row(tmp_path, monkeypatch):
    monkeypatch.setattr(cr, "preflight", lambda repo: {"bin": tmp_path, "plugin": tmp_path, "model_cache": tmp_path})
    monkeypatch.setattr(cr, "owner_fp", lambda: {"x": "same"})
    auth = tmp_path / "auth"
    auth.write_text(SECRET_API)
    calls: list[str] = []

    def fake_run_one(repo, task, arm, rep, model, o, ctx):
        calls.append(arm)
        st = "usage_limit" if len(calls) == 2 else "ok"
        return {"task": task, "arm": arm, "rep": rep, "model": model, "hidden_pass": None, "status": st, "error": None}

    monkeypatch.setattr(cr, "run_one", fake_run_one)
    results = tmp_path / "res" / "results.jsonl"
    argv = ["--arms", "none,hkit,atlas", "--auth-file", str(auth), "--results", str(results), "--repo", str(tmp_path)]
    assert cr.main(argv) == 2
    assert len(calls) == 2 and len(results.read_text().splitlines()) == 2
    assert json.loads(results.with_suffix(".meta.json").read_text())["batch_error"].startswith("usage_limit")


def test_resume_after_usage_limit_plans_limited_and_untried_runs():
    plan = [("s", a, 1, "m") for a in ("none", "hkit", "atlas")]
    rows = [
        {"task": "s", "arm": "none", "rep": 1, "model": "m", "status": "ok"},
        {"task": "s", "arm": "hkit", "rep": 1, "model": "m", "status": "usage_limit"},
    ]
    assert cr.rn.pending(plan, rows) == plan[1:]


def test_owner_fingerprint_change_exits_2(tmp_path, monkeypatch):
    fps = iter([{"~/.zshrc": "a"}, {"~/.zshrc": "b"}])
    monkeypatch.setattr(cr, "owner_fp", lambda: next(fps))
    monkeypatch.setattr(cr, "preflight", lambda repo: {})
    monkeypatch.setattr(cr, "dry_setup", lambda repo, pre: {})
    results = tmp_path / "r" / "results.jsonl"
    assert cr.main(["--setup-only", "--results", str(results), "--repo", str(tmp_path)]) == 2
    assert json.loads(results.with_suffix(".meta.json").read_text())["owner_changes"] == ["~/.zshrc"]


def test_hooklog_stats_permission_modes_rewrites_and_spans():
    def entry(event, t, cmd, tid="t1", mode="bypassPermissions"):
        stdin = {"tool_name": "Bash", "tool_use_id": tid, "tool_input": {"command": cmd}, "permission_mode": mode}
        return {"t": t, "event": event, "stdin": stdin}

    stats = cr.hooklog_stats(
        [entry("PreToolUse", 1.0, "cargo test"), entry("PostToolUse", 3.0, "cargo test || echo atlas-exit-nonzero")]
    )
    assert stats["permission_modes"] == ["bypassPermissions"]
    assert stats["bash_pre"] == ["cargo test"] and stats["rewrites"] == 1
    assert stats["tool_span_s"] == {"n": 1, "mean": 2.0, "max": 2.0}
    assert atlas_env.index_report({"--rescan": {"rc": 0, "out": "ok", "err": ""}}) == (True, "")
    assert atlas_env.index_report({"--rescan": {"rc": 0, "out": "root stale", "err": ""}})[0] is False


def test_run_env_drops_parent_claude_and_anthropic_vars(tmp_path, monkeypatch):
    for k in (
        "CLAUDECODE",
        "CLAUDE_CODE_SESSION_ID",
        "CLAUDE_EFFORT",
        "CLAUDE_PID",
        "ANTHROPIC_BASE_URL",
        "ANTHROPIC_X",
    ):
        monkeypatch.setenv(k, "parent")
    env = cr.run_env(tmp_path / "run", tmp_path / "clone", SECRET_OAUTH, {})
    left = {k for k in env if k.startswith(("CLAUDE", "ANTHROPIC"))}
    assert left == {"CLAUDE_CONFIG_DIR", "CLAUDE_CODE_OAUTH_TOKEN"}


REPORT = (
    "hook\tinjected\thits\thit_rate\tby_key\tby_source\tby_quote\ttokens_injected\ttokens_on_hits\n"
    "gate\tevents\tp50_ms\tp95_ms\tmax_ms\tqueue_p95_ms\trefused\toverruns\toverrun_open\tslowest\n"
    "PostToolUse\t10\t0.2\t0.3\t0.3\t0.3\t0\t0\t0\tqueue=0\n"
    "PreToolUse\t10\t0.4\t1.5\t1.5\t0.1\t2\t1\t1\tmain_context=1\n"
    "row\thook\ttime\tsession\tagent\tkey\tcos\tfts\tbytes\tread\thit\n"
)


def test_parse_hook_report_gates_and_empty_sections():
    rep = atlas_env.parse_hook_report(REPORT)
    assert rep["injections"] == [] and rep["rows"] == []
    assert rep["gates"]["PreToolUse"] == {"events": 10, "p95_ms": 1.5, "refused": 2, "overruns": 1, "overrun_open": 1}
    assert rep["gates"]["PostToolUse"]["p95_ms"] == 0.3
    assert atlas_env.parse_hook_report("") == {"injections": [], "gates": {}, "rows": []}


def test_report_row_merges_in_order_with_hkit_events():
    text = REPORT + "1\tUserPromptSubmit\t2026-01-01T00:00:02.000Z\ts\ta\tk\t0.5\t0.1\t10\t1\t1\n"
    events, source = atlas_env.atlas_order_events(atlas_env.parse_hook_report(text), None)
    assert source == "report:rows"
    hkit = [{"timestamp_utc": f"2026-01-01T00:00:0{i}.000Z", "phase": "pre", "rule_id": "r"} for i in (1, 3)]
    order = claude_host.hook_order(hkit, events)
    assert [e["source"] for e in order] == ["hkit", "atlas", "hkit"]
    assert atlas_env.atlas_order_events(atlas_env.parse_hook_report(REPORT), None) == ([], "none")


def test_hook_gate_events_read_only(tmp_path):
    import sqlite3

    assert atlas_env.hook_gate_events(tmp_path) is None
    (tmp_path / "state").mkdir()
    con = sqlite3.connect(tmp_path / "state" / "atlas.sqlite")
    con.execute("CREATE TABLE hook_gate(id INTEGER PRIMARY KEY, time TEXT, event TEXT, tool TEXT, outcome TEXT)")
    con.execute(
        "INSERT INTO hook_gate(time, event, tool, outcome) VALUES('2026-01-01T00:00:01Z','PreToolUse','Bash','pass')"
    )
    con.commit()
    con.close()
    ev = atlas_env.hook_gate_events(tmp_path)
    assert ev and ev[0]["event"] == "PreToolUse"
    assert atlas_env.atlas_order_events({"rows": []}, ev)[1] == "sqlite:hook_gate"


def _owner_json_main(tmp_path, monkeypatch, before, after, hash_changed=True):
    states = iter([before, after])
    fps = iter([{".claude.json": "a"}, {".claude.json": "b" if hash_changed else "a"}])
    monkeypatch.setattr(cr, "claude_state", lambda: next(states))
    monkeypatch.setattr(cr, "owner_fp", lambda: next(fps))
    monkeypatch.setattr(cr, "preflight", lambda repo: {})
    monkeypatch.setattr(cr, "dry_setup", lambda repo, pre: {})
    results = tmp_path / "r" / "results.jsonl"
    rc = cr.main(["--setup-only", "--results", str(results), "--repo", str(tmp_path)])
    return rc, json.loads(results.with_suffix(".meta.json").read_text())


def _st(*projects, marker=False):
    return {"projects": sorted(projects), "marker": marker}


def test_main_exit_codes_for_claude_json_markers(tmp_path, monkeypatch):
    rc, meta = _owner_json_main(tmp_path, monkeypatch, _st("/a"), _st("/a"))
    assert rc == 0 and meta["owner_changes"] == [] and meta["claude_json_hash_changed"] is True
    rc, meta = _owner_json_main(tmp_path, monkeypatch, _st("/a"), _st("/a", "/x/atlas_ab_1", marker=True))
    assert rc == 2 and ".claude.json:markers" in meta["owner_changes"]
    rc, meta = _owner_json_main(tmp_path, monkeypatch, _st("/a"), _st("/a", "/home/o/wt"))
    assert rc == 0 and meta["claude_json_new_projects"] == ["/home/o/wt"]


def test_claude_json_verdict_cases(tmp_path):
    import tempfile

    v = claude_host.owner_verdict
    fp_a, fp_b = {".claude.json": "a"}, {".claude.json": "b"}
    roots = [Path(tempfile.gettempdir()), tmp_path / "runs"]
    ok = v(fp_a, fp_b, _st("/a"), _st("/a"), roots)
    assert ok["owner_changes"] == [] and ok["claude_json_hash_changed"] is True
    marked = v(fp_a, fp_b, _st("/a"), _st("/a", "/x/atlas_ab_1/repo", marker=True), roots)
    assert ".claude.json:markers" in marked["owner_changes"]
    under = str(Path(tempfile.gettempdir()).resolve() / "zzz" / "repo")
    assert ".claude.json:markers" in v(fp_a, fp_a, _st("/a"), _st("/a", under), roots)["owner_changes"]
    art = str(tmp_path / "runs" / "t-none-1")
    assert ".claude.json:markers" in v(fp_a, fp_a, _st("/a"), _st("/a", art), roots)["owner_changes"]
    other = v(fp_a, fp_b, _st("/a"), _st("/a", "/home/o/worktree"), roots)
    assert other["owner_changes"] == [] and other["claude_json_new_projects"] == ["/home/o/worktree"]
    other_fp = v({"x": "1", **fp_a}, {"x": "2", **fp_b}, _st(), _st(), roots)
    assert other_fp["owner_changes"] == ["x"]


def test_claude_json_state_reads_markers_without_writing(tmp_path):
    f = tmp_path / ".claude.json"
    f.write_text(json.dumps({"projects": {"/p/atlas_ab_x": {}}, "other": "ok"}))
    before = f.read_bytes()
    st = claude_host.claude_json_state(tmp_path)
    assert st["marker"] and st["projects"] == ["/p/atlas_ab_x"] and f.read_bytes() == before
