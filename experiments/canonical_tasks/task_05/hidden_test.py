"""Hidden verifier for task_05: cache off."""
import os
import subprocess
from pathlib import Path

def test_cache_off(tmp_path):
    repo = Path(__file__).resolve().parents[3]
    out = tmp_path / "r.json"
    env = dict(os.environ, HKIT_CACHE="off")
    hkit = os.environ.get("HKIT_BIN", "hkit")
    r = subprocess.run([hkit, "run-record", "--repo", str(repo), "--acceptance", "true",
                        "--out", str(out)], capture_output=True, text=True, cwd=str(repo), env=env)
    assert r.returncode == 0, r.stderr