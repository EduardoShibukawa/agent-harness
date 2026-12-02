#!/usr/bin/env python3
"""SPEC-H41 T03: four-arm (none, hkit, atlas, hkit_atlas) Claude Code batch driver.

One run = one (task, arm, rep, model) in a fresh clone with an isolated HOME, CLAUDE_CONFIG_DIR and
ATLAS_HOME. Reuses claude_host/atlas_env and the pure helpers of runner.py. Nothing here talks to a
model unless a batch is started; `--setup-only` does the auth-free preflight and exits.
"""

from __future__ import annotations

import argparse
import json
import os
import shlex
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

from harness.feature_ab import atlas_env, claude_host as ch, runner as rn

ARMS = ch.ARMS
BASE_REL = Path(".storage") / "feature_ab" / "atlas"
BRANCH_PREFIX = "atlas-ab/pin-"  # not runner.py's `feature-ab/pin-`: the SPEC-H39 batch shares these refs
EXTRA_FP = (".cargo/config.toml", ".rustup/settings.toml")
FAIL_OPEN = ("gate check skipped", "hook time budget")
LOGGER_SRC = """import json, sys, time
try:
    data = json.load(sys.stdin)
except ValueError:
    data = None
with open({log!r}, "a") as fh:
    fh.write(json.dumps({{"t": time.time(), "event": sys.argv[1], "stdin": data}}) + "\\n")
"""


class BatchError(RuntimeError):
    """The batch must stop (exit 2)."""


def make_clone(repo: Path, pin: str, parent: Path) -> Path:
    """Isolated single-branch clone at `pin`; seeds from `atlas-ab/pin-*`, never the SPEC-H39 prefix."""
    sha = rn._git(repo, "rev-parse", "--verify", f"{pin}^{{commit}}").strip()
    branch = f"{BRANCH_PREFIX}{sha[:12]}"
    rn._git(repo, "branch", "-f", branch, sha)
    clone = parent / "repo"
    try:
        cmd = ["git", "clone", "-q", "--no-local", "--single-branch", "--branch", branch, str(repo), str(clone)]
        subprocess.run(cmd, capture_output=True, text=True, check=True)
    finally:
        subprocess.run(["git", "branch", "-D", branch], cwd=repo, capture_output=True, text=True)
    rn._git(clone, "remote", "remove", "origin")
    return clone


def read_secret(path: Path) -> str:
    lines = [ln.strip() for ln in path.read_text().splitlines() if ln.strip()]
    if len(lines) != 1:
        raise BatchError("auth file must hold exactly one secret line")
    return lines[0]


def apply_auth(env: dict[str, str], secret: str | None) -> dict[str, str]:
    """`sk-ant-api...` is an API key; anything else is an OAuth token. Set after `claude_env` pops both."""
    for key in ("ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN"):
        env.pop(key, None)
    if secret:
        env["ANTHROPIC_API_KEY" if secret.startswith("sk-ant-api") else "CLAUDE_CODE_OAUTH_TOKEN"] = secret
    return env


def scrub(text: str, secret: str | None) -> str:
    return text.replace(secret, "[redacted]") if secret and secret in text else text


def toolchain_env(parent: dict[str, str], home: Path) -> dict[str, str]:
    """Real toolchain caches so `uv run`/`cargo` in the agent do not re-download per run."""
    defaults = {
        "UV_CACHE_DIR": home / ".cache" / "uv",
        "UV_PYTHON_INSTALL_DIR": home / ".local" / "share" / "uv" / "python",
        "CARGO_HOME": home / ".cargo",
        "RUSTUP_HOME": home / ".rustup",
    }
    return {k: parent.get(k) or str(v) for k, v in defaults.items()}


def run_env(run_tmp: Path, clone: Path, secret: str | None, overrides: dict[str, str]) -> dict[str, str]:
    parent = {k: v for k, v in os.environ.items() if not k.startswith(("HKIT_", "ORCA_", "CLAUDE", "ANTHROPIC"))}
    caches = toolchain_env(parent, Path.home())
    env = ch.claude_env(run_tmp, base=parent)
    env.update(caches)
    env.update(HKIT_NO_WRAP="1", PWD=str(clone))
    env.update(overrides)
    return apply_auth(env, secret)


def build_settings(arm: str, hkit_hooks: dict, logger_cmd: str) -> dict:
    """Hook logger on Pre/PostToolUse for every arm; hkit's adapter hooks only in hkit arms."""
    hooks: dict[str, list] = {
        ev: [{"matcher": "*", "hooks": [{"type": "command", "command": f"{logger_cmd} {ev}", "timeout": 10}]}]
        for ev in ("PreToolUse", "PostToolUse")
    }
    if ch.arm_uses_hkit(arm):
        for ev, entries in hkit_hooks.items():
            hooks.setdefault(ev, []).extend(entries)
    return {"hooks": hooks}


def write_settings(run_tmp: Path, clone: Path, arm: str) -> tuple[Path, Path]:
    """`<run_tmp>/claude/settings.json`; the logger is `python hooklog.py <event>` appending to hooklog.jsonl."""
    script, hooklog = run_tmp / "hooklog.py", run_tmp / "hooklog.jsonl"
    script.write_text(LOGGER_SRC.format(log=str(hooklog)))
    adapter = clone / "adapters" / "claude_settings.json"
    hkit_hooks = json.loads(adapter.read_text())["hooks"] if ch.arm_uses_hkit(arm) else {}
    logger_cmd = " ".join(shlex.quote(x) for x in (sys.executable, str(script)))
    settings = build_settings(arm, hkit_hooks, logger_cmd)
    path = run_tmp / "settings.json"  # not CLAUDE_CONFIG_DIR: the hooks would load twice
    path.write_text(json.dumps(settings, indent=2))
    return path, hooklog


def prepare_arm(clone: Path, arm: str) -> None:
    """hkit arms: every feature group `deny`, committed; other arms leave harness.yaml alone."""
    if not ch.arm_uses_hkit(arm):
        return
    cfg = clone / "harness.yaml"
    cfg.write_text(rn.set_features_block(cfg.read_text(), {g: "deny" for g in rn.GROUPS}))
    if rn._git(clone, "status", "--porcelain").strip():
        rn._git(clone, *rn.GIT_ID, "commit", "-qam", f"feature_ab: arm {arm}")


PERMISSION_MODE = "bypassPermissions"


def transcript_stats(files: list[Path]) -> dict:
    uses, msg_ids, compactions, fail_open = 0, set(), 0, 0
    for f in files:
        for line in f.read_text(errors="replace").splitlines():
            fail_open += sum(1 for s in FAIL_OPEN if s in line)
            try:
                e = json.loads(line)
            except ValueError:
                continue
            msg = e.get("message") if isinstance(e, dict) else None
            if e.get("subtype") == "compact_boundary":
                compactions += 1
            if e.get("type") == "assistant" and isinstance(msg, dict):
                msg_ids.add(msg.get("id") or e.get("uuid"))
                content = msg.get("content")
                uses += sum(1 for b in content if isinstance(b, dict) and b.get("type") == "tool_use") if content else 0
    return {
        "tool_calls_total": uses,
        "llm_calls": len(msg_ids),
        "compactions": compactions,
        "atlas_fail_open": fail_open,
    }


def hooklog_stats(entries: list[dict]) -> dict:
    cmd = lambda e: (e["stdin"].get("tool_input") or {}).get("command", "")  # noqa: E731
    bash = [e for e in entries if isinstance(e.get("stdin"), dict) and e["stdin"].get("tool_name") == "Bash"]
    pre = [cmd(e) for e in bash if e["event"] == "PreToolUse"]
    post = [cmd(e) for e in bash if e["event"] == "PostToolUse"]
    modes = {e["stdin"].get("permission_mode") for e in entries if isinstance(e.get("stdin"), dict)} - {None}
    start: dict[str, float] = {}
    spans: list[float] = []
    for e in entries:
        tid = e["stdin"].get("tool_use_id") if isinstance(e.get("stdin"), dict) else None
        if tid and e["event"] == "PreToolUse":
            start[tid] = e["t"]
        elif tid and e["event"] == "PostToolUse" and tid in start:
            spans.append(e["t"] - start[tid])
    stats = {"n": len(spans), "mean": round(statistics.fmean(spans), 3), "max": round(max(spans), 3)} if spans else {}
    return {
        "permission_modes": sorted(modes),
        "bash_pre": pre,
        "bash_post": post,
        "rewrites": ch.rewrite_count(post),
        "tool_span_s": stats,
    }


def agent_call(clone: Path, env: dict, cmd: list[str], timeout: int, secret: str | None, art: Path, row: dict) -> None:
    t0 = time.time()
    r = ch.run(cmd, clone, env, timeout)
    row.update(wall_s=round(time.time() - t0, 2), agent_rc=r["rc"], timed_out=r["timed_out"])
    (art / "stderr.txt").write_text(scrub(r["err"], secret))
    try:
        parsed = ch.parse_claude_json(r["out"])
    except ch.ClaudeHostError as e:
        row["parse_error"] = str(e)
        (art / "stdout.txt").write_text(scrub(r["out"], secret))
        return
    (art / "claude_raw.json").write_text(scrub(json.dumps(parsed.pop("raw")), secret))
    row.update({k: v for k, v in parsed.items() if k != "result"})
    (art / "result.txt").write_text(scrub(parsed["result"], secret))


def after_run(clone: Path, run_tmp: Path, hooklog: Path, art: Path, row: dict, ctx: dict, task_dir: Path, spec: dict):
    bin_path, secret = ctx["bin"], ctx["secret"]
    arm = row["arm"]
    files = sorted((run_tmp / "claude" / "projects").rglob("*.jsonl"))
    (art / "transcripts").mkdir()
    for i, f in enumerate(files):  # the isolated copy under the temp CLAUDE_CONFIG_DIR, not Bronze
        (art / "transcripts" / f"{i}-{f.name}").write_text(scrub(f.read_text(errors="replace"), secret))
    row.update(transcript_stats(files))
    entries = rn.read_events(hooklog)
    if hooklog.is_file():
        (art / "hooklog.jsonl").write_text(scrub(hooklog.read_text(errors="replace"), secret))
    row.update(hooklog_stats(entries))
    ev_path = clone / rn.EVENTS_REL
    events = rn.read_events(ev_path)
    if ev_path.is_file():
        shutil.copyfile(ev_path, art / "hook_events.jsonl")
    row.update(hook_events=len(events), features_profile=rn.features_profile(events), rules=rn.rule_counts(events))
    atlas_rows: list[dict] = []
    if ch.arm_uses_atlas(arm):
        home = run_tmp / "atlas"
        (art / "token_report.tsv").write_text(atlas_env.token_report(bin_path, home, run_tmp / "claude" / "projects"))
        (art / "hook_report.txt").write_text(atlas_env.hook_report(bin_path, home))
        report = atlas_env.parse_hook_report((art / "hook_report.txt").read_text())
        row["atlas_gates"] = report["gates"]
        atlas_rows, row["atlas_order_source"] = atlas_env.atlas_order_events(report, atlas_env.hook_gate_events(home))
        row["indexer_during_run"] = atlas_env.indexer_ran_during(home, row["_t0"])
    row["hook_order"] = ch.hook_order(events, atlas_rows)[:200]
    if not ch.arm_uses_hkit(arm) and ev_path.exists():
        row["status"] = "invalid_isolation"
        return
    plain = rn.build_env(clone, Path.home() / ".config")
    rn._diff_and_hidden(clone, task_dir, spec, plain, art, row)
    row["defect_escape"] = not row["timed_out"] and row["agent_rc"] == 0 and not row["hidden_pass"]
    row["status"] = "ok"


def run_one(repo: Path, task: str, arm: str, rep: int, model: str, o: argparse.Namespace, ctx: dict) -> dict:
    task_dir = repo / "harness" / "feature_ab" / "tasks" / task
    spec = json.loads((task_dir / "task.json").read_text())
    art = o.results.parent / "runs" / f"{task}-{arm}-{rep}"
    shutil.rmtree(art, ignore_errors=True)
    art.mkdir(parents=True)
    row: dict = {
        "task": task, "arm": arm, "rep": rep, "model": model, "pinned_commit": spec["pinned_commit"],
        "status": "error", "error": None, "started_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "wall_s": None, "agent_rc": None, "timed_out": False, "hidden_pass": False, "defect_escape": None,
        "permission_mode": PERMISSION_MODE, "env_override": [f"{k}={v}" for k, v in o.overrides.items()],
        "prompt_file": str(o.prompt_file) if o.prompt_file else None, "recall_mode": None, "memory_seed": None,
        "atlas_commit": atlas_env.ATLAS_COMMIT if ch.arm_uses_atlas(arm) else None,
    }  # fmt: skip
    tmp = Path(tempfile.mkdtemp(prefix="atlas_ab_"))
    try:
        clone = make_clone(repo, spec["pinned_commit"], tmp)
        rn.assert_no_leak(clone)
        atlas_env.no_project_settings(clone)
        prepare_arm(clone, arm)
        row["base_sha"] = rn._git(clone, "rev-parse", "HEAD").strip()
        env = run_env(tmp, clone, ctx["secret"], o.overrides)
        settings, hooklog = write_settings(tmp, clone, arm)
        plugin = None
        if ch.arm_uses_atlas(arm):
            plugin = ctx["plugin"]
            row.update(atlas_env.setup(clone, tmp / "atlas", ctx["bin"], ctx["model_cache"]))
            if ctx.setdefault("recall", row["recall_mode"]) != row["recall_mode"]:
                row.update(status="recall_mismatch", error=f"recall {row['recall_mode']} != batch {ctx['recall']}")
                return row
        prompt = (o.prompt_file or task_dir / "TASK.md").read_text()
        cmd = ch.claude_cmd(prompt, model=model, plugin_dir=plugin, settings=settings, permission_mode=PERMISSION_MODE)
        row["_t0"] = time.time()
        agent_call(clone, env, cmd, int(spec["timeout_s"]), ctx["secret"], art, row)
        after_run(clone, tmp, hooklog, art, row, ctx, task_dir, spec)
    except rn.LeakError as e:
        row.update(status="leak", error=str(e))
    except Exception as e:
        row.update(status="error", error=scrub(f"{type(e).__name__}: {e}", ctx["secret"])[:500])
    finally:
        row.pop("_t0", None)
        if o.keep:
            print(f"kept {tmp}", file=sys.stderr)
        else:
            shutil.rmtree(tmp, ignore_errors=True)
    return row


def owner_fp() -> dict[str, str]:
    return ch.owner_fingerprint(Path.home(), EXTRA_FP)


def claude_state() -> dict:
    return ch.claude_json_state(Path.home())


def preflight(repo: Path) -> dict:
    """Auth-free: source build (once), verified model, staged plugin. Never runs `--setup`."""
    base = repo / BASE_REL
    src, bin_path, model = (
        repo / ".storage" / "atlas-src",
        base / "build" / "atlas",
        base / "cache" / atlas_env.MODEL_FILE["file"],
    )
    out: dict = {"atlas_commit": atlas_env.check_pin(src)}
    if not bin_path.is_file():
        t0 = time.time()
        atlas_env.build(src, bin_path)
        out["build_s"] = round(time.time() - t0, 1)
    if not model.is_file():
        model.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["curl", "-fL", "-sS", "-o", str(model), atlas_env.MODEL_FILE["url"]], check=True)
    if not atlas_env.verify_model(model):
        raise BatchError("embedding model fails the pinned size/sha256")
    plugin = base / "plugin"
    shutil.rmtree(plugin, ignore_errors=True)
    atlas_env.stage_plugin(src, bin_path, plugin)
    home = base / "preflight" / "atlas"
    home.mkdir(parents=True, exist_ok=True)
    v = subprocess.run([str(bin_path), "--version"], env=atlas_env.env(home), capture_output=True, text=True)
    out.update(atlas_version=v.stdout.strip(), model_sha256_ok=True)
    return {**out, "bin": bin_path, "plugin": plugin, "model_cache": model}


def dry_setup(repo: Path, pre: dict) -> dict:
    """`none`→`atlas` shape on a task-`s` clone (config, seed, index); no `claude` call."""
    spec = json.loads((repo / "harness" / "feature_ab" / "tasks" / "s" / "task.json").read_text())
    tmp = Path(tempfile.mkdtemp(prefix="atlas_ab_setup_"))
    try:
        clone = make_clone(repo, spec["pinned_commit"], tmp)
        rn.assert_no_leak(clone)
        atlas_env.no_project_settings(clone)
        return atlas_env.setup(clone, tmp / "atlas", pre["bin"], pre["model_cache"])
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def parse_args(argv: list[str] | None) -> argparse.Namespace:
    ap = argparse.ArgumentParser(prog="python -m harness.feature_ab.claude_runner", description=__doc__.split("\n")[0])
    ap.add_argument("--tasks", default="s")
    ap.add_argument("--arms", default=",".join(ARMS))
    ap.add_argument("--reps", type=int, default=1)
    ap.add_argument("--model", default=ch.MODEL)
    ap.add_argument("--auth-file", type=Path, help="one secret line: sk-ant-api... = API key, else OAuth token")
    ap.add_argument("--repo", type=Path, default=rn.ROOT)
    ap.add_argument("--results", type=Path)
    ap.add_argument("--env-override", action="append", default=[], metavar="KEY=VAL")
    ap.add_argument("--prompt-file", type=Path, help="replaces TASK.md (probe run)")
    ap.add_argument("--keep", action="store_true")
    ap.add_argument("--setup-only", action="store_true", help="preflight + one dry atlas setup; no model call")
    o = ap.parse_args(argv)
    o.results = o.results or o.repo / BASE_REL / "results.jsonl"
    o.overrides = dict(kv.split("=", 1) for kv in o.env_override)
    if not o.setup_only and not o.auth_file:
        ap.error("--auth-file is required unless --setup-only")
    return o


def main(argv: list[str] | None = None) -> int:
    o = parse_args(argv)
    o.results.parent.mkdir(parents=True, exist_ok=True)
    meta_path = o.results.with_suffix(".meta.json")
    meta: dict = {"started_at": datetime.now(timezone.utc).isoformat(timespec="seconds"), "model": o.model}
    meta.update(setup_only=o.setup_only, auth_file_given=bool(o.auth_file), env_override=sorted(o.overrides))
    meta["fingerprint_before"], state_before = owner_fp(), claude_state()
    arms = o.arms.split(",")
    secret = None if o.setup_only else read_secret(o.auth_file)
    try:
        pre = preflight(o.repo)
        meta.update({k: v for k, v in pre.items() if k not in ("bin", "plugin", "model_cache")})
        if o.setup_only:
            meta["dry_setup"] = dry_setup(o.repo, pre)
        else:
            ctx = {"secret": secret, "bin": pre["bin"], "plugin": pre["plugin"], "model_cache": pre["model_cache"]}
            rows = rn.read_events(o.results)
            plan = [(t, a, r, o.model) for r in range(1, o.reps + 1) for t in o.tasks.split(",") for a in arms]
            todo = rn.pending(plan, rows)
            print(f"{len(todo)}/{len(plan)} runs pending", file=sys.stderr)
            with o.results.open("a") as fh:
                for t, arm, rep, model in todo:
                    row = run_one(o.repo, t, arm, rep, model, o, ctx)
                    fh.write(scrub(json.dumps(row), secret) + "\n")
                    fh.flush()
                    print(f"{t}/{arm}/{rep}: {row['status']} hidden_pass={row['hidden_pass']}", file=sys.stderr)
                    if row["status"] == "recall_mismatch":
                        raise BatchError(row["error"])
            meta["recall_mode"] = ctx.get("recall")
    except BatchError as e:
        meta["batch_error"] = str(e)
    meta["fingerprint_after"] = owner_fp()
    roots = [Path(tempfile.gettempdir()), o.results.parent / "runs"]
    fps = meta["fingerprint_before"], meta["fingerprint_after"]
    meta.update(ch.owner_verdict(*fps, state_before, claude_state(), roots))
    meta_path.write_text(scrub(json.dumps(meta, indent=2), secret))
    if meta["owner_changes"]:
        print(f"owner environment changed: {meta['owner_changes']}", file=sys.stderr)
    print(json.dumps({k: v for k, v in meta.items() if not k.startswith("fingerprint")}, indent=2))
    return 2 if meta["owner_changes"] or meta.get("batch_error") else 0


if __name__ == "__main__":
    sys.exit(main())
