#!/usr/bin/env python3
"""SPEC-H41/H42: Pi (Nvidia) host helpers for feature A/B runs.

Pi runs locally with an isolated agent dir and a copied auth.json; nothing here
touches the owner's Pi, OpenCode or shell environment.
"""

from __future__ import annotations

import json
import os
import shutil
from pathlib import Path
import subprocess
from harness.feature_ab.runner import drop_foreign_venv


def pi_bin() -> str:
    return os.environ.get("HKIT_PI_BIN") or "pi"


def pi_env(run_tmp: Path, base: dict[str, str] | None = None) -> dict[str, str]:
    (run_tmp / "home").mkdir(parents=True, exist_ok=True)
    (run_tmp / "pi").mkdir(parents=True, exist_ok=True)
    out = dict(os.environ if base is None else base)
    out["HOME"] = str(run_tmp / "home")
    out["PI_CODING_AGENT_DIR"] = str(run_tmp / "pi")
    out["HKIT_BIN"] = os.environ.get("HKIT_BIN") or str(Path.cwd() / "target" / "debug" / "hkit")
    src_auth = Path.home() / ".pi" / "agent" / "auth.json"
    if src_auth.is_file():
        (run_tmp / "pi" / "auth.json").write_text(src_auth.read_text())
    drop_foreign_venv(out, run_tmp)
    return out


def seed_auth(src_home: Path, dest_home: Path) -> bool:
    cred = src_home / ".pi" / "agent" / "auth.json"
    if not cred.is_file():
        return False
    target = dest_home / "auth.json"
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(cred, target)
    return True


def pi_cmd(prompt: str, *, model: str, provider: str = "nvidia") -> list[str]:
    return [pi_bin(), "--provider", provider, "--model", model, "--print", "--no-session", prompt]


def _json_lines(text: str) -> list:
    out = []
    for line in text.splitlines():
        try:
            out.append(json.loads(line))
        except ValueError:
            continue
    return out


def parse_pi_output(stdout: str) -> dict:
    return {"result": stdout.strip(), "session_id": None}


def run(cmd: list[str], cwd: Path, env: dict[str, str], timeout: int) -> dict:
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

    ap = argparse.ArgumentParser(prog="python -m harness.feature_ab.pi_host")
    ap.add_argument("--probe", action="store_true")
    ap.add_argument("--model", default="nvidia/nemotron-3.5-lightning-30b-a3b")
    args = ap.parse_args(argv)
    if not args.probe:
        ap.error("only --probe is wired here")
    tmp = Path("/tmp/pi_host_probe") if False else None
    import tempfile

    with tempfile.TemporaryDirectory(prefix="pi_host_probe_") as d:
        env = pi_env(Path(d))
        r = run(pi_cmd("Reply with exactly: OK", model=args.model), Path(d), env, 120)
        ok = r["rc"] == 0 and "OK" in (r["out"] or "")
        print(json.dumps({"model": args.model, "ok": ok, "rc": r["rc"]}))
        return 0 if ok else 3


if __name__ == "__main__":
    raise SystemExit(main())
