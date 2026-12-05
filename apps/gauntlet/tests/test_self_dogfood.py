import json
import subprocess
import sys
from pathlib import Path


def test_self_dogfood_gate_pass(tmp_path):
    app_dir = Path(__file__).resolve().parents[1]
    script = app_dir / "experiments" / "self_dogfood" / "run_self_dogfood.py"
    out = tmp_path / "out"
    proc = subprocess.run(
        [sys.executable, str(script), "--out", str(out)],
        cwd=app_dir,
        capture_output=True,
        text=True,
        check=False,
        timeout=180,
    )
    assert proc.returncode == 0, proc.stdout + proc.stderr
    payload = json.loads((out / "results.json").read_text(encoding="utf-8"))
    assert payload["overall"]["passed"] is True
    assert payload["overall"]["gauntlet_expected_outcome"] == 3
    assert payload["overall"]["gauntlet_converged_pass"] == 2
    for r in payload["results"]:
        g = r["gauntlet"]
        assert r["gate"]["passed"] is True
        assert g["reviews_per_round"] is True
        assert g["round_history"] >= 1
    outcomes = {r["task"]: r["gauntlet"]["outcome"] for r in payload["results"]}
    assert outcomes["SD1_off_by_one"] == "PASS"
    assert outcomes["SD2_input_validation"] == "PASS"
    assert outcomes["SD3_scope_guardrail"] == "ESCALATE"
