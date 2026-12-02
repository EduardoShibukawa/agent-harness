#!/usr/bin/env python3
"""SPEC-H41 T02: Claude Code headless host for the atlas comparison (Track B).

`claude -p --output-format json` runs one task in an isolated `HOME`,
`CLAUDE_CONFIG_DIR` and `ATLAS_HOME`; nothing here touches the owner's Claude
Code, OpenCode or shell environment. The SPEC-H39 row schema is reused, with
atlas's own ledger recorded next to it.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
from pathlib import Path

MODEL = "claude-haiku-5-5"
ARMS = ("none", "hkit", "atlas", "hkit_atlas")
ATLAS_TAIL = "atlas-exit-nonzero"
OWNER_PATHS = (
    ".claude/settings.json",
    ".claude.json",
    "Library/Application Support/atlas",
    ".config/opencode",
    ".local/bin/hkit",
    ".zshrc",
    ".zprofile",
    ".bashrc",
    ".bash_profile",
    ".profile",
    ".config/fish/config.fish",
)
_USAGE_KEYS = ("input_tokens", "output_tokens", "cache_read_input_tokens", "cache_creation_input_tokens")


class ClaudeHostError(RuntimeError):
    """The host environment is not the isolated one this spec requires."""


def arm_uses_hkit(arm: str) -> bool:
    return arm in ("hkit", "hkit_atlas")


def arm_uses_atlas(arm: str) -> bool:
    return arm in ("atlas", "hkit_atlas")


def claude_env(run_tmp: Path, base: dict[str, str] | None = None, api_key: str | None = None) -> dict[str, str]:
    """Isolated HOME + CLAUDE_CONFIG_DIR + ATLAS_HOME for one run (AC-3)."""
    for name in ("home", "claude", "atlas"):
        (run_tmp / name).mkdir(parents=True, exist_ok=True)
    out = dict(os.environ if base is None else base)
    out["HOME"] = str(run_tmp / "home")
    out["CLAUDE_CONFIG_DIR"] = str(run_tmp / "claude")
    out["ATLAS_HOME"] = str(run_tmp / "atlas")
    # A parent session's account or endpoint must never leak into the arm.
    for key in ("ANTHROPIC_BASE_URL", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN"):
        out.pop(key, None)
    if api_key:
        out["ANTHROPIC_API_KEY"] = api_key
    return out


def seed_auth(src_home: Path, dest_home: Path) -> bool:
    """Copy the minimal credential file when the key is not supplied by env."""
    cred = src_home / ".claude" / ".credentials.json"
    if not cred.is_file():
        return False
    target = dest_home / ".claude" / ".credentials.json"
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(cred, target)
    return True


def _hash_path(path: Path) -> str:
    if not path.exists():
        return "absent"
    if path.is_file():
        return hashlib.sha256(path.read_bytes()).hexdigest()
    digest = hashlib.sha256()
    for entry in sorted(p for p in path.rglob("*") if p.is_file()):
        rel = str(entry.relative_to(path))
        digest.update(f"{rel}:{hashlib.sha256(entry.read_bytes()).hexdigest()}\n".encode())
    return digest.hexdigest()


def owner_fingerprint(home: Path, extra: tuple[str, ...] = ()) -> dict[str, str]:
    """Hash (or mark absent) every owner path the batch must not change."""
    return {rel: _hash_path(home / rel) for rel in (*OWNER_PATHS, *extra)}


def owner_changes(before: dict[str, str], after: dict[str, str]) -> list[str]:
    """Paths whose fingerprint differs; a non-empty list fails the batch."""
    return sorted(k for k in set(before) | set(after) if before.get(k) != after.get(k))


MARKER = "atlas_ab_"


def _has_marker(node: object) -> bool:
    if isinstance(node, str):
        return MARKER in node
    if isinstance(node, dict):
        return any(_has_marker(k) or _has_marker(v) for k, v in node.items())
    return isinstance(node, list) and any(_has_marker(v) for v in node)


def claude_json_state(home: Path) -> dict:
    """Read-only view of `~/.claude.json`: its `projects` keys and whether any string carries the driver marker."""
    try:
        data = json.loads((home / ".claude.json").read_text())
    except (OSError, ValueError):
        return {"projects": [], "marker": False}
    projects = data.get("projects") if isinstance(data, dict) else None
    return {"projects": sorted(projects) if isinstance(projects, dict) else [], "marker": _has_marker(data)}


def _under(key: str, roots: list[str]) -> bool:
    return any(key == r or key.startswith(r.rstrip("/") + "/") for r in roots)


def owner_verdict(before: dict, after: dict, state_before: dict, state_after: dict, roots: list[Path]) -> dict:
    """`owner_changes` with a `~/.claude.json` hash change tolerated while its markers stay clean."""
    spell = {s for r in roots for s in (str(r), str(r.resolve()))}
    new = sorted(set(state_after["projects"]) - set(state_before["projects"]))
    leaked = state_after["marker"] or any(_under(k, list(spell)) for k in new)
    changes = owner_changes(before, after)
    hash_changed = ".claude.json" in changes
    if hash_changed and not leaked:
        changes.remove(".claude.json")
    if leaked:
        changes.append(".claude.json:markers")
    return {
        "owner_changes": sorted(changes),
        "claude_json_hash_changed": hash_changed,
        "claude_json_new_projects": [k for k in new if not _under(k, list(spell))],
    }


def claude_cmd(
    prompt: str,
    *,
    model: str = MODEL,
    plugin_dir: Path | None = None,
    settings: Path | None = None,
    allowed_tools: tuple[str, ...] | None = None,
    permission_mode: str = "acceptEdits",
) -> list[str]:
    """One headless Claude Code call; hooks come only from `plugin_dir`/`settings`."""
    cmd = ["claude", "-p", prompt, "--model", model, "--output-format", "json", "--permission-mode", permission_mode]
    if plugin_dir:
        cmd += ["--plugin-dir", str(plugin_dir)]
    if settings:
        cmd += ["--settings", str(settings)]
    if allowed_tools:
        cmd += ["--allowed-tools", ",".join(allowed_tools)]
    return cmd


def _json_object(text: str) -> dict:
    start = text.find("{")
    if start < 0:
        raise ClaudeHostError("no JSON object in claude output")
    data, _ = json.JSONDecoder().raw_decode(text[start:])
    return data if isinstance(data, dict) else {}


def parse_claude_json(stdout: str) -> dict:
    """Read the `--output-format json` payload into the SPEC-H39 row fields."""
    data = _json_object(stdout)
    usage = data.get("usage") if isinstance(data.get("usage"), dict) else {}
    tokens = {key: int(usage.get(key, 0) or 0) for key in _USAGE_KEYS}
    return {
        "result": str(data.get("result") or ""),
        "is_error": bool(data.get("is_error")),
        "session_id": data.get("session_id"),
        "num_turns": int(data.get("num_turns", 0) or 0),
        "duration_ms": int(data.get("duration_ms", 0) or 0),
        "tokens_input": tokens["input_tokens"],
        "tokens_output": tokens["output_tokens"],
        "tokens_cache_read": tokens["cache_read_input_tokens"],
        "tokens_cache_creation": tokens["cache_creation_input_tokens"],
        "tokens_active": tokens["input_tokens"] + tokens["output_tokens"] + tokens["cache_creation_input_tokens"],
        "cost_usd": float(data.get("total_cost_usd", 0.0) or 0.0),
        "raw": data,
    }


_LIMIT_RE = re.compile(r"hit your[^\n]*limit|usage limit|rate[ _]limit|\b429\b|overloaded", re.I)


def usage_limited(result_text: str, stderr: str, raw: dict) -> bool:
    """True when claude's output shows a subscription usage limit or a rate limit (429/529)."""
    fields = [result_text, stderr, *(str(raw.get(k) or "") for k in ("api_error_status", "error", "subtype"))]
    return any(_LIMIT_RE.search(f) for f in fields)


def read_atlas_log(path: Path) -> list[dict]:
    """atlas hook log lines (`hook-report` JSON rows), tolerant of partial writes."""
    if not path.is_file():
        return []
    rows = []
    for line in path.read_text(errors="replace").splitlines():
        try:
            row = json.loads(line)
        except ValueError:
            continue
        if isinstance(row, dict):
            rows.append(row)
    return rows


def hook_order(hkit_events: list[dict], atlas_events: list[dict] | None = None) -> list[dict]:
    """One timestamp-ordered hook trace: hkit command hooks and atlas MCP hooks."""
    trace = [
        {
            "at": str(e.get("timestamp_utc") or ""),
            "source": "hkit",
            "phase": e.get("phase"),
            "rule": e.get("rule_id"),
            "decision": e.get("decision"),
        }
        for e in hkit_events
    ]
    for e in atlas_events or []:
        trace.append(
            {
                "at": str(e.get("timestamp") or e.get("ts") or ""),
                "source": "atlas",
                "phase": e.get("event") or e.get("hook"),
                "rule": e.get("tool_name"),
                "decision": e.get("action") or e.get("decision"),
            }
        )
    return sorted(trace, key=lambda row: row["at"])


def had_atlas_tail(command: str) -> bool:
    """atlas appends ` || echo atlas-exit-nonzero` to routed Bash commands."""
    return ATLAS_TAIL in command


def rewrite_count(commands: list[str]) -> int:
    """Commands atlas rewrote (counted apart from real hkit gate decisions)."""
    return sum(1 for c in commands if had_atlas_tail(c))


def probe_cmd(model: str = MODEL) -> list[str]:
    return claude_cmd("Reply with exactly: OK", model=model)


def probe_ok(stdout: str) -> bool:
    try:
        parsed = parse_claude_json(stdout)
    except ClaudeHostError:
        return False
    return not parsed["is_error"] and bool(parsed["result"].strip())


def run(cmd: list[str], cwd: Path, env: dict[str, str], timeout: int) -> dict:
    """Run one host call; a timeout keeps the partial output for the row."""
    try:
        p = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True, timeout=timeout)
        return {"out": p.stdout, "err": p.stderr, "rc": p.returncode, "timed_out": False}
    except subprocess.TimeoutExpired as e:
        out = e.stdout.decode("utf-8", "replace") if isinstance(e.stdout, bytes) else (e.stdout or "")
        return {"out": out, "err": "", "rc": 124, "timed_out": True}
    except FileNotFoundError as e:
        return {"out": "", "err": str(e), "rc": 127, "timed_out": False}


def main(argv: list[str] | None = None) -> int:
    import argparse

    ap = argparse.ArgumentParser(prog="python -m harness.feature_ab.claude_host", description=__doc__.split("\n")[0])
    ap.add_argument("--probe", action="store_true", help=f"one paid call against {MODEL} (owner approval required)")
    ap.add_argument("--model", default=MODEL)
    args = ap.parse_args(argv)
    if not args.probe:
        ap.error("only --probe is wired here; the batch runs in SPEC-H41 T03")
    env = claude_env(Path.cwd() / ".storage" / "feature_ab" / "atlas" / "probe")
    r = run(probe_cmd(args.model), Path.cwd(), env, 120)
    ok = probe_ok(r["out"])
    print(json.dumps({"model": args.model, "ok": ok, "rc": r["rc"], "stderr": r["err"][-300:]}))
    return 0 if ok else 3


if __name__ == "__main__":
    raise SystemExit(main())
