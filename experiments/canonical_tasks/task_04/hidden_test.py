"""Hidden verifier for task_04: parent link."""
import json
import os
import subprocess
from pathlib import Path

def _bin():
    return os.getenv("HKIT_BIN", "hkit")


def test_parent_link(tmp_path):
    repo = Path(__file__).resolve().parents[3]
    out = tmp_path / "child.json"
    subprocess.run([_bin(), "run-record", "--repo", str(repo), "--acceptance", "true",
                    "--parent", "run-abc1234-1", "--out", str(out)],
                   check=True, capture_output=True, text=True, cwd=str(repo))
    data = json.loads(out.read_text())
    assert data["parent_record_id"] == "run-abc1234-1"