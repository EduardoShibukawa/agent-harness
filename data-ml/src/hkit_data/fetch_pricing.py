"""Fetch model pricing from LiteLLM and update data-ml/model_pricing.json.

Usage:
    python3 data-ml/scripts/fetch_pricing.py [--dry-run]

Reads the list of models from schemas/models_config.json and data-ml/model_pricing.json,
fetches current pricing from LiteLLM's public JSON, and updates only the models
we use. Local models (cost 0) are preserved.
"""

from __future__ import annotations

import json
import sys
import urllib.request
from datetime import date
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
PRICING_FILE = REPO / "data-ml" / "model_pricing.json"
LITELLM_URL = (
    "https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json"
)


def fetch_litellm_pricing() -> dict:
    req = urllib.request.Request(LITELLM_URL, headers={"User-Agent": "agent-harness"})
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read())


def main() -> int:
    dry_run = "--dry-run" in sys.argv

    pricing = json.loads(PRICING_FILE.read_text())
    try:
        litellm = fetch_litellm_pricing()
    except Exception as e:
        print(f"ERROR: could not fetch LiteLLM pricing: {e}")
        return 1

    updated = 0
    for model_key, entry in pricing["models"].items():
        # Skip local models (cost 0 by definition)
        if model_key.startswith("local/"):
            continue
        # LiteLLM uses "provider/model" format
        litellm_entry = litellm.get(model_key)
        if not litellm_entry:
            # Try without provider prefix
            short = model_key.split("/")[-1]
            for k, v in litellm.items():
                if k.endswith(short) and isinstance(v, dict):
                    litellm_entry = v
                    break
        if not litellm_entry:
            print(f"  SKIP {model_key}: not found in LiteLLM")
            continue
        new_input = litellm_entry.get("input_cost_per_token", 0) * 1e6
        new_output = litellm_entry.get("output_cost_per_token", 0) * 1e6
        new_cached = litellm_entry.get("cache_read_input_token_cost", 0) * 1e6
        old_input = entry["input_per_1m"]
        old_output = entry["output_per_1m"]
        if new_input != old_input or new_output != old_output:
            print(f"  UPDATE {model_key}: {old_input}->{new_input}, {old_output}->{new_output}")
            entry["input_per_1m"] = round(new_input, 6)
            entry["output_per_1m"] = round(new_output, 6)
            entry["cached_input_per_1m"] = round(new_cached, 6)
            updated += 1
        else:
            print(f"  OK {model_key}: no change")

    if updated > 0:
        pricing["updated_at"] = date.today().isoformat()
        if dry_run:
            print(f"\nDRY RUN: {updated} models would be updated. No file written.")
        else:
            PRICING_FILE.write_text(json.dumps(pricing, indent=2) + "\n")
            print(f"\nUpdated {updated} models. Written to {PRICING_FILE}")
    else:
        print("\nNo changes needed.")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
