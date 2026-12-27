"""Hidden verifier for task_09: pricing entry."""
import json
from pathlib import Path

def test_pricing_has_gpt4o():
    root = Path(__file__).resolve().parents[3]
    data = json.loads((root / "data-ml" / "model_pricing.json").read_text())
    models = data.get("models", data)
    assert "openai/gpt-4o" in models, "missing openai/gpt-4o"
    p = models["openai/gpt-4o"]
    assert p.get("input_per_1m", 0) > 0
    assert p.get("output_per_1m", 0) > 0