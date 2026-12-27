"""Hidden verifier for task_03: counterfactual compare."""
import json
import subprocess
from pathlib import Path

HKIT = __import__("shutil").which("hkit") or "target/debug/hkit"


def test_counterfactual_unchanged(tmp_path):
    repo = Path(__file__).resolve().parents[3]
    base = tmp_path / "base.json"
    after = tmp_path / "after.json"
    subprocess.run([HKIT, "run-record", "--repo", str(repo), "--acceptance", "true",
                    "--out", str(base)], check=True, capture_output=True, text=True, cwd=str(repo))
    r = subprocess.run([HKIT, "run-record", "--repo", str(repo), "--acceptance", "true",
                        "--compare", str(base), "--out", str(after)],
                       capture_output=True, text=True, cwd=str(repo))
    assert "UNCHANGED" in (r.stdout + r.stderr)