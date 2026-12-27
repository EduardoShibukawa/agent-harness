"""Hidden verifier for task_05: cache off."""
import os
import shutil
import subprocess
from pathlib import Path


def _hkit():
    return os.environ.get("HKIT_BIN") or shutil.which("hkit") or "target/debug/hkit"


def test_cache_off(tmp_path):
    repo = Path(__file__).resolve().parents[3]
    out = tmp_path / "r.json"
    env = dict(os.environ)
    env["HKIT_CACHE"] = "off"
    r = subprocess.run([_hkit(), "run-record", "--repo", str(repo), "--acceptance", "true",
                        "--out", str(out)], capture_output=True, text=True, cwd=str(repo), env=env)
    assert r.returncode == 0, r.stderr