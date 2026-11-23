"""LLM load evidence must count a real remote provider, not a billed fallback."""

from scripts.http_load import classify_llm_response, llm_profile_passes


def test_billed_deterministic_fallback_fails_remote_hit_gate() -> None:
    fake_response = {
        "llm_provider": "deterministic",
        "turn_plan": {"mode": "read"},
        "model_cost_cents": 50,
        "model_calls": [{"kind": "llm", "seconds": 0.013, "cost_cents": 50}],
        "budget_degraded": False,
    }

    classified = classify_llm_response(fake_response)

    assert classified["model_cost_cents"] == 50
    assert classified["deterministic_fallback"] is True
    assert classified["remote_model_hit"] is False
    assert llm_profile_passes([classified]) is False


def test_remote_provider_counts_as_real_model_turn() -> None:
    classified = classify_llm_response(
        {
            "llm_provider": "remote:mlx-community/Qwen3-8B-4bit",
            "turn_plan": {"mode": "read"},
            "model_cost_cents": 50,
            "model_calls": [{"kind": "llm", "seconds": 7.8, "cost_cents": 50}],
            "budget_degraded": False,
        }
    )

    assert classified["remote_model_hit"] is True
    assert classified["turn_mode"] == "read"
    assert llm_profile_passes([classified]) is True
