uv run python - <<'PY'
import json, subprocess, sys, tempfile
from pathlib import Path
with tempfile.TemporaryDirectory(dir="/private/var/folders/j0/q2d96k952j51bw3dgdw5qf_00000gn/T/opencode") as d:
    p = Path(d) / "hook_events.jsonl"
    p.write_text('{"rule_id":"HG-X","decision":"deny"}\n{"rule_id":"HG-X","decision":"allow","shadow_of":"deny"}\n')
    r = subprocess.run([sys.executable, "-m", "harness.trigger_rates", "--events", str(p)], capture_output=True, text=True)
    print("rc:", r.returncode)
    print("stdout:", r.stdout)
    print("stderr:", repr(r.stderr))
    assert r.returncode == 0
    assert json.loads(r.stdout) == {"total": 2, "rules": {"HG-X": {"allow": 1, "deny": 1, "shadow_deny": 1}}}
PY