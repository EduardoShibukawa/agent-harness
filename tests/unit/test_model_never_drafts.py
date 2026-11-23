"""ARCH-44: the model never proposes an action. No model plan carries a write tool, the model turn has no path
that stages one, and a write call a misbehaving model emits is answered from the policy, never drafted."""

from __future__ import annotations

from pathlib import Path

import pytest

from src.copilot.llm_client import LLMCallResult
from src.copilot.turn_plan import plan_turn
from tests.unit.test_routing import ACTIONS, QUESTION_OPENERS, REQUEST_OPENERS
from tests.unit.test_routing import GOLDEN

CUSTOMER = "cus_iufrdrca"
LLM_TURN = Path(__file__).resolve().parents[2] / "src" / "copilot" / "llm_turn.py"


def test_no_model_plan_carries_a_write_tool() -> None:
    phrases = [p for p, *_ in GOLDEN] + [o.format(a) for o in QUESTION_OPENERS + REQUEST_OPENERS for a in ACTIONS]
    phrases += ["Walk me through where things stand with them?", "Compare this month with the last", "hmm?"]
    for phrase in phrases:
        plan = plan_turn(phrase, None, None, CUSTOMER, llm_available=True)
        assert not (plan.requires_llm and plan.write_tools_allowed), phrase


def test_the_model_turn_has_no_staging_path() -> None:
    source = LLM_TURN.read_text(encoding="utf-8")
    assert "stage_write_tool" not in source and "write_tools_schema" not in source


@pytest.mark.parametrize("tool", ["send_payment_link_reminder", "place_outbound_call", "offer_autopay"])
def test_a_write_call_from_the_model_is_never_staged(chat_app_factory, tool: str) -> None:
    client = chat_app_factory(llm_mode="remote", llm_api_key="test-key")
    seen: list[list[str]] = []

    def model(*, messages, tools=None, timeout_seconds=20.0):
        seen.append([t["function"]["name"] for t in (tools or [])])
        return LLMCallResult(
            output={"content": "", "tool_calls": [{"function": {"name": tool, "arguments": "{}"}}]}, elapsed_seconds=0.2
        )

    client.app.state.collections_agent._llm.complete_with_tools = model
    body = client.post(
        "/chat", headers={"X-Customer-Id": CUSTOMER}, json={"message": "Walk me through where things stand with them?"}
    ).json()
    assert seen and all(tool not in names for names in seen)
    assert body["pending_approval"] is None and body["actions"] == []
    assert client.get("/altpay/budget").json()["spent_cents"] == 50  # only the model turn
