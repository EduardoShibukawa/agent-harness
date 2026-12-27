"""Calculate LLM cost from data-ml/model_pricing.json.

Usage:
    from hkit_data.pricing import cost_usd
    usd = cost_usd("anthropic/claude-sonnet-4-5", tokens_in=2500, tokens_out=5700)
"""

from __future__ import annotations

import json
from pathlib import Path

_PRICING_PATH = Path(__file__).resolve().parents[2] / "model_pricing.json"
_cache: dict | None = None


def _load() -> dict:
    global _cache
    if _cache is None:
        _cache = json.loads(_PRICING_PATH.read_text())
    return _cache


def price(model: str) -> dict | None:
    """Return pricing entry for a model, or None if not found."""
    return _load()["models"].get(model)


def cost_usd(
    model: str,
    tokens_in: int = 0,
    tokens_out: int = 0,
    cached_tokens: int = 0,
    reasoning_tokens: int = 0,
) -> float:
    """Calculate cost in USD for a given model and token counts."""
    p = price(model)
    if p is None:
        return 0.0
    non_cached_input = max(0, tokens_in - cached_tokens)
    cached_cost = cached_tokens * p.get("cached_input_per_1m", 0) / 1e6
    input_cost = non_cached_input * p["input_per_1m"] / 1e6
    output_cost = tokens_out * p["output_per_1m"] / 1e6
    reasoning_cost = reasoning_tokens * p.get("reasoning_per_1m", p["output_per_1m"]) / 1e6
    return round(input_cost + cached_cost + output_cost + reasoning_cost, 6)


def list_models() -> list[str]:
    return sorted(_load()["models"].keys())
