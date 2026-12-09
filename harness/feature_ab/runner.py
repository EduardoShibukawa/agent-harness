#!/usr/bin/env python3
"""SPEC-H39 feature A/B runner: one run = one (task, arm, rep, model).

Arms: `deny` / `shadow` set all toggleable feature groups in the clone's harness.yaml;
`noharness` runs opencode with an isolated XDG_CONFIG_HOME that lacks plugins/hkit.ts.
Every run happens in an isolated `git clone --no-local` at the pinned commit, so the
agent can never reach the hidden tests through refs or objects. Results are JSON lines
with resume. Opt-in: nothing here talks to a model unless the CLI is invoked.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from collections import Counter
from datetime import datetime, timezone
from pathlib import Path

from harness.efficiency_eval import metrics_from_opencode_export

ROOT = Path(__file__).resolve().parents[2]
SCHEMA = ROOT / "schemas" / "harness_config.schema.json"
GROUPS = tuple(json.loads(SCHEMA.read_text())["properties"]["features"]["properties"])
ARMS = ("deny", "shadow", "noharness")
EVENTS_REL = Path(".storage") / "harness" / "hook_events.jsonl"
LEAK_PREFIX = "harness/feature_ab/"
SERVE_RE = re.compile(r"opencode\.real serve --service")
GIT_ID = ["-c", "user.name=feature-ab", "-c", "user.email=feature-ab@invalid"]


def _safe_real(path: str) -> str:
    """Resolve symlinks; fall back to absolute path if the target is gone."""
    try:
        return os.path.realpath(path)
    except OSError:
        return os.path.abspath(path)


def drop_foreign_venv(env: dict[str, str], cwd: Path) -> str | None:
    """SPEC-H48: Remove a foreign VIRTUAL_ENV and its bin from PATH.

    A venv is foreign when its canonical path is not inside the git top-level
    of `cwd` (or `cwd` itself if git fails). Returns the raw VIRTUAL_ENV that
    was dropped, or None if nothing changed.
    """
    raw_venv = env.get("VIRTUAL_ENV")
    if not raw_venv or env.get("HKIT_KEEP_VENV") == "1":
        return None
    try:
        # Best-effort git toplevel; fall back to cwd.
        try:
            root = subprocess.run(
                ["git", "rev-parse", "--show-toplevel"],
                cwd=cwd,
                capture_output=True,
                text=True,
                check=False,
            ).stdout.strip()
            if not root:
                root = str(cwd)
        except Exception:
            root = str(cwd)
        root_real = _safe_real(root)
        venv_real = _safe_real(raw_venv)
        if venv_real == root_real or venv_real.startswith(root_real + os.sep):
            return None
        # Foreign: drop VIRTUAL_ENV, VIRTUAL_ENV_PROMPT, and the bin entry from PATH.
        del env["VIRTUAL_ENV"]
        env.pop("VIRTUAL_ENV_PROMPT", None)
        venv_bin = os.path.join(raw_venv, "bin")
        venv_bin_real = _safe_real(venv_bin)
        if "PATH" in env:
            sep = ";" if os.name == "nt" else ":"
            entries = env["PATH"].split(sep)
            # Normalize trailing slashes on all entries, then filter out venv bin.
            normalized = [e.rstrip("/\\") for e in entries]
            kept = [e for e in normalized if _safe_real(e) != venv_bin_real and e != venv_bin]
            env["PATH"] = sep.join(kept)
        print(f"hkit: dropped foreign VIRTUAL_ENV={raw_venv}", file=sys.stderr)
        return raw_venv
    except Exception:
        return None


class LeakError(RuntimeError):
    """Hidden-test material is reachable from the clone."""


# --------------------------------------------------------------------------- pure helpers


def arm_modes(arm: str) -> dict[str, str] | None:
    """Feature modes for an arm; `noharness` has none (no harness config change).

    `<group>-off` ablates exactly one toggleable group: that group is `off`, the rest `deny`.
    """
    if arm == "noharness":
        return None
    if arm in ("deny", "shadow"):
        return {g: arm for g in GROUPS}
    if arm == "completion_proof-receipt":
        return {g: "deny" for g in GROUPS}
    for group in GROUPS:
        if arm == f"{group}-off":
            return {g: "off" if g == group else "deny" for g in GROUPS}
    raise ValueError(f"unknown arm: {arm}")


def set_features_block(yaml_text: str, modes: dict[str, str]) -> str:
    """Drop any top-level `features:` block and append a fresh one; other keys untouched."""
    out: list[str] = []
    skipping = False
    for line in yaml_text.splitlines(keepends=True):
        if re.match(r"features\s*:", line):
            skipping = True
            continue
        if skipping and (not line.strip() or line[0] in " \t"):
            continue
        skipping = False
        out.append(line)
    text = "".join(out)
    if text and not text.endswith("\n"):
        text += "\n"
    # Quote `off`: YAML 1.1 readers (e.g. PyYAML) coerce a bare `off` to boolean false.
    lines = "".join(f"  {g}: '{m}'\n" if m == "off" else f"  {g}: {m}\n" for g, m in modes.items())
    return text + "features:\n" + lines


def build_env(workdir: Path, xdg: Path) -> dict[str, str]:
    """Agent env (same recipe as egd_probe/runner.py `_run_agent`, inlined on purpose)."""
    env = {k: v for k, v in os.environ.items() if not k.startswith(("HKIT_", "ORCA_"))}
    env["HKIT_NO_WRAP"] = "1"
    # The agent's shell tool honours $PWD (inherited from the parent), not getcwd().
    env["PWD"] = str(workdir)
    env["XDG_CONFIG_HOME"] = str(xdg)
    drop_foreign_venv(env, workdir)
    return env


def make_xdg(home: Path, dest: Path, with_hkit: bool) -> Path:
    """Isolated XDG_CONFIG_HOME: symlink every ~/.config entry but opencode, copy opencode."""
    cfg = home / ".config"
    dest.mkdir(parents=True, exist_ok=True)
    if cfg.is_dir():
        for entry in cfg.iterdir():
            if entry.name != "opencode":
                (dest / entry.name).symlink_to(entry)

    def ignore(d: str, names: list[str]) -> list[str]:
        return ["hkit.ts"] if not with_hkit and Path(d).name == "plugins" and "hkit.ts" in names else []

    if (cfg / "opencode").is_dir():
        shutil.copytree(cfg / "opencode", dest / "opencode", symlinks=True, ignore=ignore)
    return dest


def pending(plan: list[tuple], rows: list[dict]) -> list[tuple]:
    """Plan entries (task, arm, rep, model) without an `ok` row."""
    done = {(r.get("task"), r.get("arm"), r.get("rep"), r.get("model")) for r in rows if r.get("status") == "ok"}
    return [p for p in plan if tuple(p) not in done]


def features_profile(events: list[dict]) -> str:
    counts = Counter(e["features_profile"] for e in events if e.get("features_profile"))
    return counts.most_common(1)[0][0] if counts else "noharness"


def rule_counts(events: list[dict]) -> dict[str, dict[str, int]]:
    """Per rule_id: decision counts when not shadowed, `shadow_<x>` counts when `shadow_of` is set."""
    out: dict[str, dict[str, int]] = {}
    for e in events:
        rid = e.get("rule_id")
        if not rid:
            continue
        shadow = e.get("shadow_of")
        key = f"shadow_{shadow}" if shadow in ("deny", "allow") else e.get("decision")
        c = out.setdefault(rid, {"deny": 0, "allow": 0, "shadow_deny": 0, "shadow_allow": 0})
        if key in c:
            c[key] += 1
    return out


def _find_key(obj, key: str):
    if isinstance(obj, dict):
        if isinstance(obj.get(key), str):
            return obj[key]
        obj = list(obj.values())
    if isinstance(obj, list):
        for v in obj:
            found = _find_key(v, key)
            if found:
                return found
    return None


def _json_lines(text: str) -> list:
    out = []
    for line in text.splitlines():
        try:
            out.append(json.loads(line))
        except ValueError:
            continue
    return out


def parse_session_id(stdout: str) -> str | None:
    for obj in _json_lines(stdout):
        sid = _find_key(obj, "sessionID")
        if sid:
            return sid
    return None


def has_text_part(stdout: str) -> bool:
    return any(
        isinstance(o, dict) and "text" in (o.get("type"), (o.get("part") or {}).get("type"))
        for o in _json_lines(stdout)
    )


def noharness_violation(clone: Path) -> bool:
    """A noharness run must produce no hook events."""
    return (clone / EVENTS_REL).exists()


def arm_status(arm: str, clone: Path) -> str:
    return "invalid_noharness" if arm == "noharness" and noharness_violation(clone) else "ok"


def ps_output() -> str:
    return subprocess.run(["ps", "-axo", "pid,command"], capture_output=True, text=True).stdout


def opencode_bin() -> str:
    return os.environ.get("HKIT_OPENCODE_BIN") or str(Path.home() / ".opencode" / "bin" / "opencode.real")


# --------------------------------------------------------------------------- git / processes


def _git(cwd: Path, *args: str) -> str:
    return subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True, check=True).stdout


def make_clone(repo: Path, pin: str, parent: Path) -> Path:
    """Isolated single-branch clone at `pin`, no remote, never a worktree."""
    sha = _git(repo, "rev-parse", "--verify", f"{pin}^{{commit}}").strip()
    branch = f"feature-ab/pin-{sha[:12]}"
    _git(repo, "branch", "-f", branch, sha)
    clone = parent / "repo"
    try:
        subprocess.run(
            ["git", "clone", "-q", "--no-local", "--single-branch", "--branch", branch, str(repo), str(clone)],
            capture_output=True,
            text=True,
            check=True,
        )
    finally:
        # The pin branch is a throwaway used only to seed the clone.
        subprocess.run(["git", "branch", "-D", branch], cwd=repo, capture_output=True, text=True)
    _git(clone, "remote", "remove", "origin")
    return clone


def assert_no_leak(clone: Path) -> None:
    objs = _git(clone, "rev-list", "--all", "--objects").splitlines()
    bad = [ln for ln in objs if ln.partition(" ")[2].startswith(LEAK_PREFIX)]
    refs = _git(clone, "for-each-ref", "--format=%(refname)").split()
    if bad or len(refs) != 1:
        raise LeakError(f"leak: {len(bad)} {LEAK_PREFIX} objects reachable, refs={refs}")


def _run(cmd, cwd: Path, env: dict, timeout: int, shell: bool = False) -> dict:
    """Run a process; on timeout keep partial output (steps emitted before it are not lost)."""
    t0 = time.time()
    try:
        p = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True, timeout=timeout, shell=shell)
        return {"out": p.stdout, "err": p.stderr, "rc": p.returncode, "timed_out": False, "s": time.time() - t0}
    except subprocess.TimeoutExpired as e:
        part = [x.decode("utf-8", "replace") if isinstance(x, bytes) else (x or "") for x in (e.stdout, e.stderr)]
        return {"out": part[0], "err": part[1], "rc": 124, "timed_out": True, "s": float(timeout)}
    except FileNotFoundError as e:
        return {"out": "", "err": str(e), "rc": 127, "timed_out": False, "s": 0.0}


def read_events(path: Path) -> list[dict]:
    if not path.is_file():
        return []
    return [o for o in _json_lines(path.read_text(errors="replace")) if isinstance(o, dict)]


# --------------------------------------------------------------------------- one run


def set_top_level_key(yaml_text: str, key: str, value: str) -> str:
    """Set or replace a top-level scalar key in the YAML text."""
    lines = yaml_text.splitlines(keepends=True)
    out: list[str] = []
    skipping = False
    for line in lines:
        if re.match(rf"{re.escape(key)}\s*:", line):
            skipping = True
            continue
        if skipping and (not line.strip() or line[0] in " \t"):
            continue
        skipping = False
        out.append(line)
    text = "".join(out)
    if text and not text.endswith("\n"):
        text += "\n"
    return text + f"{key}: {value}\n"


def _prepare_arm(clone: Path, arm: str) -> None:
    modes = arm_modes(arm)
    if modes is not None:
        cfg = clone / "harness.yaml"
        text = set_features_block(cfg.read_text(), modes)
        if arm == "completion_proof-receipt":
            text = set_top_level_key(text, "completion_proof_auto_verify", "receipt")
        cfg.write_text(text)
    else:
        shutil.rmtree(clone / ".opencode" / "plugins", ignore_errors=True)
    if _git(clone, "status", "--porcelain").strip():
        _git(clone, *GIT_ID, "commit", "-qam", f"feature_ab: arm {arm}")


def end_gate_records(clone: Path) -> list[dict]:
    """The stop resolutions appended to `.storage/receipts/end-gate.log`."""
    path = clone / ".storage" / "receipts" / "end-gate.log"
    if not path.is_file():
        return []
    return [o for o in _json_lines(path.read_text(errors="replace")) if isinstance(o, dict)]


def classify_flaky(fail_hashes: list, final_hash, recheck_pass: bool) -> dict:
    """Split `HG-STOP-VERDICT-FAIL` resolutions into flaky vs real catches.

    A failure is flaky only when it resolved on the same tree hash the run ended on
    and the offline re-check passes. A tree that changed after the block is a real
    catch, even when the final tree passes.
    """
    if not fail_hashes:
        return {"flaky": False, "real_catches": 0}
    same_tree = [h for h in fail_hashes if str(h) == str(final_hash)]
    flaky = bool(recheck_pass) and len(same_tree) == len(fail_hashes)
    return {"flaky": flaky, "real_catches": 0 if flaky else len(fail_hashes)}


def _flaky_check(clone: Path, env: dict, events: list[dict], row: dict) -> None:
    row["stop_verdict_fail"] = sum(1 for e in events if e.get("rule_id") == "HG-STOP-VERDICT-FAIL")
    records = end_gate_records(clone)
    row["auto_verify_s"] = sum(int(r.get("auto_verify_s") or 0) for r in records)
    fails = [r for r in records if r.get("outcome") == "HG-STOP-VERDICT-FAIL"]
    if fails:
        final_hash = records[-1].get("tree_hash")
        r = _run(["hkit", "verify", "--diff", "--repo", str(clone)], clone, env, 600)
        row.update(classify_flaky([f.get("tree_hash") for f in fails], final_hash, r["rc"] == 0))
    elif row["stop_verdict_fail"]:
        # No log (an older pin): a failed verdict cannot be proven flaky.
        row["real_catches"] = row["stop_verdict_fail"]


def diff_vs_base(clone: Path, base: str) -> tuple[int, str, int]:
    """(changed_files, patch, agent_commits) of the working tree vs the arm base (agents may commit)."""
    untracked = _git(clone, "ls-files", "--others", "--exclude-standard").splitlines()
    tracked = _git(clone, "diff", "--numstat", base).splitlines()
    patch = _git(clone, "diff", base) + "\n# untracked files:\n" + "\n".join(untracked) + "\n"
    commits = int(_git(clone, "rev-list", "--count", f"{base}..HEAD").strip())
    return len(tracked) + len(untracked), patch, commits


def _diff_and_hidden(clone: Path, task_dir: Path, spec: dict, env: dict, art: Path, row: dict) -> None:
    row["changed_files"], patch, row["agent_commits"] = diff_vs_base(clone, row["base_sha"])
    (art / "diff.patch").write_text(patch)
    for h in spec.get("hidden_tests", []):
        dest = clone / h["dest"]
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(task_dir / h["src"], dest)
    r = _run(spec["hidden_cmd"], clone, env, 600, shell=True)
    row["hidden_rc"], row["hidden_pass"] = r["rc"], r["rc"] == 0
    tail = "\n".join((r["out"] + r["err"]).splitlines()[-200:])
    (art / "hidden.txt").write_text(f"rc={r['rc']} timed_out={r['timed_out']}\n{tail}\n")


def _export(session_id: str | None, clone: Path, env: dict, art: Path, row: dict) -> None:
    if not session_id:
        row["export_error"] = "no session id in agent stdout"
        return
    r = _run([opencode_bin(), "--standalone", "session", "export", session_id], clone, env, 120)
    try:
        text = r["out"]
        data, _ = json.JSONDecoder().raw_decode(text[text.index("{") :])
        (art / "export.json").write_text(json.dumps(data))
        m = metrics_from_opencode_export(data)
        for k in (
            "tokens_input",
            "tokens_output",
            "tokens_reasoning",
            "tokens_cache_read",
            "tokens_total",
            "llm_calls",
            "tool_calls_total",
            "tool_calls_failed",
            "duration_ms",
        ):
            row[k] = getattr(m, k)
        row["tokens_active"] = m.tokens_input + m.tokens_output + m.tokens_reasoning
    except Exception as e:  # export is best-effort: the run is still recorded
        row["export_error"] = f"{type(e).__name__}: {e}"[:300] + f" rc={r['rc']} {r['err'][-200:]}"


def run_one(repo: Path, task: str, arm: str, rep: int, model: str, runs_dir: Path, keep: bool = False) -> dict:
    task_dir = repo / "harness" / "feature_ab" / "tasks" / task
    spec = json.loads((task_dir / "task.json").read_text())
    art = runs_dir / f"{task}-{arm}-{rep}"
    shutil.rmtree(art, ignore_errors=True)
    art.mkdir(parents=True)
    row: dict = {
        "task": task,
        "arm": arm,
        "rep": rep,
        "model": model,
        "pinned_commit": spec["pinned_commit"],
        "status": "error",
        "error": None,
        "started_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "wall_s": None,
        "agent_rc": None,
        "timed_out": False,
        "session_id": None,
        "features_profile": None,
        "hook_events": 0,
        "rules": {},
        "stop_verdict_fail": 0,
        "first_stop_verdict": None,
        "auto_verify_s": None,
        "scoped_receipt_stops": 0,
        "real_catches": 0,
        "flaky": False,
        "changed_files": None,
        "hidden_pass": False,
        "hidden_rc": None,
        "defect_escape": None,
    }
    tmp = Path(tempfile.mkdtemp(prefix="feature_ab_"))
    try:
        clone = make_clone(repo, spec["pinned_commit"], tmp)
        assert_no_leak(clone)
        _prepare_arm(clone, arm)
        row["base_sha"] = _git(clone, "rev-parse", "HEAD").strip()
        xdg = make_xdg(Path.home(), tmp / "xdg", with_hkit=arm != "noharness")
        env = build_env(clone, xdg)
        prompt = (task_dir / "TASK.md").read_text()
        cmd = [
            opencode_bin(),
            "--standalone",
            "run",
            "--model",
            model,
            "--format",
            "json",
            "--archived",
            "--auto",
            prompt,
        ]
        r = _run(cmd, clone, env, int(spec["timeout_s"]))
        (art / "stdout.jsonl").write_text(r["out"])
        row.update(wall_s=round(r["s"], 2), agent_rc=r["rc"], timed_out=r["timed_out"])
        row["session_id"] = parse_session_id(r["out"])
        ev_path = clone / EVENTS_REL
        if ev_path.is_file():
            shutil.copyfile(ev_path, art / "hook_events.jsonl")
        for rel in (
            ".storage/receipts/end-gate.log",
            ".storage/receipts/history.jsonl",
            ".storage/harness/scoped_receipts.json",
        ):
            src = clone / rel
            if src.is_file():
                shutil.copyfile(src, art / Path(rel).name)
        events = read_events(ev_path)
        row.update(hook_events=len(events), features_profile=features_profile(events), rules=rule_counts(events))
        row["scoped_receipt_stops"] = sum(1 for e in events if e.get("rule_id") == "HG-STOP-SCOPED-RECEIPT")
        verdicts = [e.get("rule_id") for e in events if str(e.get("rule_id", "")).startswith("HG-STOP")]
        row["first_stop_verdict"] = verdicts[0] if verdicts else None
        row["status"] = arm_status(arm, clone)
        if row["status"] == "ok":
            _flaky_check(clone, env, events, row)
            _diff_and_hidden(clone, task_dir, spec, env, art, row)
            row["defect_escape"] = not row["timed_out"] and row["agent_rc"] == 0 and not row["hidden_pass"]
            _export(row["session_id"], clone, env, art, row)
    except LeakError as e:
        row.update(status="leak", error=str(e))
    except Exception as e:
        row.update(status="error", error=f"{type(e).__name__}: {e}"[:500])
    finally:
        if keep:
            print(f"kept {tmp}", file=sys.stderr)
        else:
            shutil.rmtree(tmp, ignore_errors=True)
    return row


# --------------------------------------------------------------------------- CLI


def probe(models: list[str]) -> int:
    with tempfile.TemporaryDirectory(prefix="feature_ab_probe_") as d:
        env = build_env(Path(d), Path.home() / ".config")
        for m in models:
            cmd = [opencode_bin(), "--standalone", "run", "--model", m, "--format", "json", "Reply with exactly: OK"]
            if has_text_part(_run(cmd, Path(d), env, 90)["out"]):
                print(m)
                return 0
    return 3


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="python -m harness.feature_ab.runner", description=__doc__.split("\n")[0])
    ap.add_argument("--probe", help="comma-separated models; print the first that answers")
    ap.add_argument("--model")
    ap.add_argument("--tasks", default="s,m,c,z")
    ap.add_argument("--arms", default=",".join(ARMS))
    ap.add_argument("--reps", type=int, default=5)
    ap.add_argument("--repo", type=Path, default=ROOT)
    ap.add_argument("--results", type=Path)
    ap.add_argument("--keep", action="store_true")
    a = ap.parse_args(argv)
    if a.probe:
        return probe([m for m in a.probe.split(",") if m])
    if not a.model:
        ap.error("--model is required for a batch (or use --probe)")
    arms = a.arms.split(",")
    try:
        for arm in arms:
            arm_modes(arm)
    except ValueError as e:
        print(f"invalid --arms entry: {e}", file=sys.stderr)
        return 2
    if SERVE_RE.search(ps_output()):
        print(
            "refusing: `opencode.real serve --service` is running (contaminates runs); stop it first", file=sys.stderr
        )
        return 2
    results = a.results or a.repo / ".storage" / "feature_ab" / "results.jsonl"
    results.parent.mkdir(parents=True, exist_ok=True)
    rows = read_events(results)
    tasks = a.tasks.split(",")
    plan = [(t, arm, rep, a.model) for rep in range(1, a.reps + 1) for t in tasks for arm in arms]
    todo = pending(plan, rows)
    print(f"{len(todo)}/{len(plan)} runs pending", file=sys.stderr)
    with results.open("a") as fh:
        for t, arm, rep, model in todo:
            row = run_one(a.repo, t, arm, rep, model, results.parent / "runs", a.keep)
            fh.write(json.dumps(row) + "\n")
            fh.flush()
            print(f"{t}/{arm}/{rep}: {row['status']} hidden_pass={row['hidden_pass']}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
