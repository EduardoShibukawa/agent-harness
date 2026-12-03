#!/usr/bin/env python3
"""SPEC-H41 T02: isolated, source-built atlas environment (never installed).

Everything atlas writes stays under `<run_tmp>/atlas` (`ATLAS_HOME`); the owner's
`~/Library/Application Support/atlas` is never touched. `atlas --setup` is never run:
the configuration is written directly with updates and model auto-download off.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import time
from pathlib import Path

ATLAS_TAG = "v0.13.0"
ATLAS_COMMIT = "427ee853892b432cb2b1db11b837a6b05a9a620a"
# `config/atlas.template.json`, pinned so the checksum is the one atlas ships.
MODEL_FILE = {
    "id": "embed",
    "file": "bge-small-en-v1.5-int8.atm",
    "url": "https://github.com/bloodfeast/atlas/releases/download/models-1/bge-small-en-v1.5-int8.atm",
    "sha256": "92b959ac76dee92c10b00566944865030e0942d2a3fe9e5bc450ec7956131671",
    "size": 34752139,
}
PLUGIN_FILES = (".claude-plugin/plugin.json", "hooks/hooks.json")


class AtlasEnvError(RuntimeError):
    """The atlas checkout or environment is not the pinned, isolated one."""


SEED_FILES = ("AGENTS.md", "CONVENTIONS.md", "ARCHITECTURE.md", "docs/adr/**/*.md")


def seed_sources(code_root: Path) -> list[dict]:
    """Config-only memory seed: the clone's rule docs as one read-only atlas source (no `--setup`)."""
    return [{"name": "rules", "root": str(code_root), "include": list(SEED_FILES)}]


def atlas_config(code_root: Path, sources: list[dict] | None = None) -> dict:
    """Minimal `atlas.json`: no setup, no updates, no auto-download, one code root, no orchestrator caps."""
    return {
        "db": "state/atlas.sqlite",
        "vaults": [{"name": "notes", "path": "vault"}],  # atlas refuses to start with none: empty, in ATLAS_HOME
        "sources": sources or [],
        "ids": [],
        "code": {"roots": [{"name": "repo", "root": str(code_root)}]},
        "models": {"auto_download": False, "files": [dict(MODEL_FILE)]},
        "update": {"enabled": False, "notify": False},
        "orchestrate": {"enabled": False},
    }


def write_config(atlas_home: Path, code_root: Path, sources: list[dict] | None = None) -> Path:
    """Write `<atlas_home>/atlas.json` (the only configuration atlas reads)."""
    (atlas_home / "vault").mkdir(parents=True, exist_ok=True)
    path = atlas_home / "atlas.json"
    path.write_text(json.dumps(atlas_config(code_root, sources), indent=2) + "\n")
    return path


def verify_model(path: Path) -> bool:
    """Size and sha256 of the pre-fetched embedding model against the pinned entry."""
    if not path.is_file() or path.stat().st_size != MODEL_FILE["size"]:
        return False
    return hashlib.sha256(path.read_bytes()).hexdigest() == MODEL_FILE["sha256"]


def install_model(atlas_home: Path, cached: Path) -> Path:
    """Copy the verified model into `<atlas_home>/models/` so recall is semantic."""
    if not verify_model(cached):
        raise AtlasEnvError(f"model {cached} fails the pinned size/sha256")
    dest = atlas_home / "models" / MODEL_FILE["file"]
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(cached, dest)
    return dest


def check_pin(src: Path) -> str:
    """Return the checkout's commit, refusing anything but the pinned `v0.13.0`."""
    out = subprocess.run(
        ["git", "-C", str(src), "rev-parse", "HEAD"], capture_output=True, text=True, check=False
    ).stdout.strip()
    if out != ATLAS_COMMIT:
        raise AtlasEnvError(f"atlas checkout is {out or 'unknown'}, pinned {ATLAS_COMMIT} ({ATLAS_TAG})")
    return out


def build(src: Path, bin_path: Path, timeout: int = 1800) -> Path:
    """Build the pinned checkout from source and copy the binary to `bin_path`."""
    check_pin(src)
    env = {k: v for k, v in os.environ.items() if k != "ATLAS_RELEASE_BUILD"}
    subprocess.run(
        ["cargo", "build", "--release", "--bin", "atlas"],
        cwd=src,
        env=env,
        capture_output=True,
        text=True,
        check=True,
        timeout=timeout,
    )
    built = src / "target" / "release" / "atlas"
    if not built.is_file():
        raise AtlasEnvError(f"cargo build produced no {built}")
    bin_path.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(built, bin_path)
    return bin_path


def stage_plugin(src: Path, bin_path: Path, dest: Path) -> Path:
    """Plugin dir whose `${CLAUDE_PLUGIN_ROOT}/bin/atlas` is the source-built binary."""
    for rel in PLUGIN_FILES:
        target = dest / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src / rel, target)
    staged_bin = dest / "bin" / "atlas"
    staged_bin.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(bin_path, staged_bin)
    if (src / "skills").is_dir():  # atlas as shipped: the plugin's skills travel with it
        shutil.copytree(src / "skills", dest / "skills", dirs_exist_ok=True)
    return dest


def no_project_settings(clone: Path) -> None:
    """A clone carrying `.claude/settings*.json` would inject hooks behind our back."""
    found = sorted(str(p.relative_to(clone)) for p in clone.glob(".claude/settings*.json"))
    if found:
        raise AtlasEnvError(f"clone carries project settings: {found}")


def env(atlas_home: Path, base: dict[str, str] | None = None) -> dict[str, str]:
    """Environment for every atlas call: `ATLAS_HOME` is both config and data dir."""
    out = dict(os.environ if base is None else base)
    out["ATLAS_HOME"] = str(atlas_home)
    return out


def index(atlas_home: Path, bin_path: Path, timeout: int = 1800) -> dict:
    """`--rescan` then `--code-index`, excluded from the agent's wall time."""
    e = env(atlas_home)
    stats: dict[str, object] = {}
    for flag in ("--rescan", "--code-index"):
        p = subprocess.run([str(bin_path), flag], env=e, capture_output=True, text=True, timeout=timeout)
        stats[flag] = {"rc": p.returncode, "out": p.stdout.strip()[-1500:], "err": p.stderr.strip()[-500:]}
    return stats


def token_report(bin_path: Path, atlas_home: Path, transcripts: Path | None = None) -> str:
    """Per-run atlas ledger (`--token-report --tsv`), best effort."""
    cmd = [str(bin_path), "--token-report", "--tsv"]
    if transcripts:
        cmd.append("--transcripts")
        cmd.append(str(transcripts))
    p = subprocess.run(cmd, env=env(atlas_home), capture_output=True, text=True)
    return p.stdout


def hook_report(bin_path: Path, atlas_home: Path) -> str:
    """`atlas --hook-report --rows` for one run's `ATLAS_HOME`, best effort."""
    cmd = [str(bin_path), "--hook-report", "--rows"]
    return subprocess.run(cmd, env=env(atlas_home), capture_output=True, text=True).stdout


_SECTIONS = {"hook": "injections", "gate": "gates", "row": "rows"}


def _num(text: str) -> int | float | str:
    for cast in (int, float):
        try:
            return cast(text)
        except ValueError:
            pass
    return text


def parse_hook_report(text: str) -> dict:
    """`atlas --hook-report --rows` TSV: three sections, each opened by its header line."""
    out: dict = {"injections": [], "gates": {}, "rows": []}
    section, cols = None, []
    for line in text.splitlines():
        f = line.split("\t")
        if len(f) > 1 and f[0] in _SECTIONS and f[1] in ("injected", "events", "hook"):
            section, cols = _SECTIONS[f[0]], f
            continue
        if section is None or not line.strip():
            continue
        rec = {c: _num(v) for c, v in zip(cols, f)}
        if section == "gates":
            out["gates"][f[0]] = {k: rec.get(k) for k in ("events", "p95_ms", "refused", "overruns", "overrun_open")}
        else:
            out[section].append(rec)
    return out


def hook_gate_events(atlas_home: Path) -> list[dict] | None:
    """Per-event rows of atlas's own `hook_gate` table (read-only); None when the store or table is absent."""
    import sqlite3

    db = atlas_home / "state" / "atlas.sqlite"
    if not db.is_file():
        return None
    try:
        con = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
        try:
            rows = con.execute("SELECT time, event, tool, outcome FROM hook_gate ORDER BY id").fetchall()
        finally:
            con.close()
    except sqlite3.Error:
        return None
    return [{"timestamp": t, "event": ev, "tool_name": tool, "decision": out} for t, ev, tool, out in rows]


def atlas_order_events(report: dict, gate_rows: list[dict] | None) -> tuple[list[dict], str]:
    """Timestamped atlas events for `hook_order` and the label of the sources that supplied them."""
    rows = [
        {"timestamp": r.get("time"), "event": r.get("hook"), "tool_name": r.get("key"), "decision": r.get("hit")}
        for r in report["rows"]
        if r.get("time")
    ]
    parts = [(name, evs) for name, evs in (("sqlite:hook_gate", gate_rows), ("report:rows", rows)) if evs]
    return [e for _, evs in parts for e in evs], "+".join(n for n, _ in parts) or "none"


def recall_mode(atlas_home: Path) -> str:
    """`semantic` once the pinned model file exists, else `lexical`; fixed per batch."""
    return "semantic" if (atlas_home / "models" / MODEL_FILE["file"]).is_file() else "lexical"


UNSETTLED = re.compile(r"\b(stale|pending|running|starting|failed|timed out)\b", re.I)
MEMORY_SEED = "sources:rules(" + ",".join(SEED_FILES) + "); store records empty (no --setup/MCP writes)"


def index_report(stats: dict) -> tuple[bool, str]:
    """(settled, reason): both atlas calls exited 0 and say nothing about stale/pending roots."""
    for flag, v in stats.items():
        if v["rc"] != 0:
            return False, f"{flag} rc={v['rc']}: {v['err'][-120:]}"
        hit = UNSETTLED.search(v["out"] + v["err"])
        if hit:
            return False, f"{flag} output mentions '{hit.group(1)}'"
    return True, ""


def setup(clone: Path, atlas_home: Path, bin_path: Path, model_cache: Path) -> dict:
    """Per-run atlas setup, excluded from the agent's wall time: config, model, seed, index."""
    write_config(atlas_home, clone, seed_sources(clone))
    install_model(atlas_home, model_cache)
    t0 = time.time()
    stats = index(atlas_home, bin_path)
    settled, reason = index_report(stats)
    return {
        "index_s": round(time.time() - t0, 2),
        "index_stats": stats,
        "index_settled": settled,
        "index_unsettled_reason": reason,
        "rust_scip": "scan only: rust-analyzer" not in stats["--code-index"]["out"],  # False: no SCIP refs/impls
        "recall_mode": recall_mode(atlas_home),
        "memory_seed": MEMORY_SEED,
    }


def indexer_ran_during(atlas_home: Path, since: float) -> bool:
    """A `code/<root>.ra.log` newer than the run start means rust-analyzer re-indexed inside the timed run."""
    return any(p.stat().st_mtime >= since for p in (atlas_home / "code").glob("*.ra.log"))
