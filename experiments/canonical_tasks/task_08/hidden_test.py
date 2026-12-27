"""Hidden verifier for task_08: schemas count."""
from pathlib import Path

def test_schemas_count():
    root = Path(__file__).resolve().parents[3]
    schemas = list((root / "schemas").glob("*.json"))
    assert len(schemas) >= 25, f"only {len(schemas)} schemas"