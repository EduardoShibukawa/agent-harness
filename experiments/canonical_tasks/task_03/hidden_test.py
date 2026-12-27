"""Hidden verifier for task_03: counterfactual compare."""
import json
import os
import shutil
import subprocess
from pathlib import Path
import tempfile


def _hkit():
    return os.environ.get("HKIT_BIN") or shutil.which("hkit") or "target/debug/hkit"


def test_counterfactual_unchanged(tmp_path):
    repo = Path(__file__).resolve().parents[3]
    base = tmp_path / "base.json"
    after = tmp_path / "after.json"
    subprocess.run([_hkit(), "run-record", "--repo", str(repo), "--acceptance", "true",
                    "--out", str(base)], check=True, capture_output=True, text=True, cwd=str(repo))
    r = subprocess.run([_hkit(), "run-record", "--repo", str(repo), "--acceptance", "true",
                        "--compare", str(base), "--out", str(after)],
                       capture_output=True, text=True, cwd=str(repo))
    assert "UNCHANGED" in (r.stdout + r.stderr), f"expected UNCHANGED, got: {r.stdout} {r.stderr}"