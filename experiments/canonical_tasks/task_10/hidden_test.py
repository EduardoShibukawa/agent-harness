"""Hidden verifier for task_10: schema validation."""
import json
import subprocess
from pathlib import Path
import jsonschema

def test_record_validates_schema(tmp_path):
    repo = Path(__file__).resolve().parents[3]
    out = tmp_path / "r.json"
    hkit = "hkit"
    subprocess.run([hkit, "run-record", "--repo", str(repo), "--acceptance", "true",
                    "--out", str(out)], check=True, capture_output=True, text=True, cwd=str(repo))
    schema = json.loads((repo / "schemas" / "run_record.schema.json").read_text())
    record = json.loads(out.read_text())
    jsonschema.Draft202012Validator(schema).validate(record)