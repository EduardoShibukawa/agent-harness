"""Hidden verifier for task_04: parent link."""
import json
import os
import shutil
import subprocess
from pathlib import Path


def _hkit():
    return os.environ.get("HKIT_BIN") or shutil.which("hkit") or "target/debug/hkit"


def test_parent_link(tmp_path):
    repo = Path(__file__).resolve().parents[3]
    out = tmp_path / "child.json"
    subprocess.run([_hkit(), "run-record", "--repo", str(repo), "--acceptance", "true",
                    "--parent", "run-abc1234-1", "--out", str(out)],
                   check=True, capture_output=True, text=True, cwd=str(repo))
    d = json.loads(out.read_text())
    assert d["parent_record_id"] == "run-abc1234-1"