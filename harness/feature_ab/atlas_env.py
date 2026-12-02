#!/usr/bin/env python3
"""SPEC-H41 T02: isolated, source-built atlas environment (never installed).

Everything atlas writes stays under `<run_tmp>/atlas` (`ATLAS_HOME`); the owner's
`~/Library/Application Support/atlas` is never touched. `atlas --setup` is never run:
the configuration is written directly with updates and model auto-download off.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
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


def atlas_config(code_root: Path) -> dict:
    """Minimal `atlas.json`: no setup, no updates, no auto-download, one code root."""
    return {
        "db": "state/atlas.sqlite",
        "vaults": [],
        "sources": [],
        "ids": [],
        "code": {"roots": [{"name": "repo", "root": str(code_root)}]},
        "models": {"auto_download": False, "files": [dict(MODEL_FILE)]},
        "update": {"enabled": False, "notify": False},
    }


def write_config(atlas_home: Path, code_root: Path) -> Path:
    """Write `<atlas_home>/atlas.json` (the only configuration atlas reads)."""
    atlas_home.mkdir(parents=True, exist_ok=True)
    path = atlas_home / "atlas.json"
    path.write_text(json.dumps(atlas_config(code_root), indent=2) + "\n")
    return path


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
        stats[flag] = {"rc": p.returncode, "out": p.stdout.strip()[-500:], "err": p.stderr.strip()[-500:]}
    return stats


def token_report(bin_path: Path, atlas_home: Path, transcripts: Path | None = None) -> str:
    """Per-run atlas ledger (`--token-report --tsv`), best effort."""
    cmd = [str(bin_path), "--token-report", "--tsv"]
    if transcripts:
        cmd.append("--transcripts")
        cmd.append(str(transcripts))
    p = subprocess.run(cmd, env=env(atlas_home), capture_output=True, text=True)
    return p.stdout


def recall_mode(atlas_home: Path) -> str:
    """`semantic` once the pinned model file exists, else `lexical`; fixed per batch."""
    return "semantic" if (atlas_home / "models" / MODEL_FILE["file"]).is_file() else "lexical"
