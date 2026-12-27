"""Hidden verifier for task_02: cost auto-calculation."""
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


def _hkit():
    return os.environ.get("HKIT_BIN") or shutil.which("hkit") or "target/debug/hkit"


def test_cost_auto_calc(tmp_path):
    repo = Path(__file__).resolve().parents[3]
    out = tmp_path / "r.json"
    subprocess.run(
        [_hkit(), "run-record", "--repo", str(repo), "--acceptance", "true",
         "--model", "openai/gpt-4o", "--tokens-in", "2500", "--tokens-out", "5700",
         "--out", str(out)],
        check=True, capture_output=True, text=True, cwd=str(repo),
    )
    d = json.loads(out.read_text())
    assert d["cost"]["usd"] > 0, f"expected usd>0, got {d['cost']['usd']}"