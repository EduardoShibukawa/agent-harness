"""ADR-003 zero-math guard: every money figure a model writes is recognised, in EN or PT formatting.

The guard used to see only two-decimal en-US amounts, so "$1,250", "$10,000" and "R$ 12.000,00" in
model prose escaped `unsupported_figures` (found by the ADR-008 SLM holdout audit). A false positive only
replaces the prose with the deterministic gold answer, so the guard errs on the side of recognising.
"""

from __future__ import annotations

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

from src.copilot.llm_turn import money_figures, unsupported_figures


@pytest.mark.parametrize(
    ("text", "expected"),
    [
        ("They owe $3,779.06 USD in total.", [("$3,779.06", 377906)]),
        ("3779.06 USD", [("3779.06", 377906)]),
        ("C$1,200.00", [("C$1,200.00", 120000)]),
        ("Deve US$ 3.779,06 no total.", [("US$ 3.779,06", 377906)]),
        ("vencido: 1.893,81", [("1.893,81", 189381)]),
        ("R$ 12.000,00", [("R$ 12.000,00", 1200000)]),
        ("Brindlecove Dental owes a total of $1,250.", [("$1,250", 125000)]),
        ("The weekly AltPay budget is $10,000.", [("$10,000", 1000000)]),
        ("US$ 500", [("US$ 500", 50000)]),
        ("R$ 12.000", [("R$ 12.000", 1200000)]),
        ("£2,345.00", [("£2,345.00", 234500)]),
        ("500 USD", [("500", 50000)]),
        ("500 reais", [("500", 50000)]),
        ("Email $0.01, SMS $0.05, call $2.00, $0.50/15s", [("$0.01", 1), ("$0.05", 5), ("$2.00", 200), ("$0.50", 50)]),
    ],
)
def test_money_figures_are_recognised_in_en_and_pt(text: str, expected: list[tuple[str, int]]) -> None:
    assert money_figures(text) == expected


@pytest.mark.parametrize(
    "text",
    [
        "1,250 invoices",
        "QL-01702 is 98 days past due",
        "due 2031-03-22, as of 31/03/2031",
        "on 20.04.2024",
        "invoice 12345",
        "12,50% interest",
        "a 12.50% fee",
        "3 invoices, 2 overdue, bucket 1-30",
    ],
)
def test_unmarked_whole_numbers_dates_and_percentages_are_not_money(text: str) -> None:
    assert money_figures(text) == []


def _en(cents: int) -> str:
    return f"{cents // 100:,}.{cents % 100:02d}"


def _pt(cents: int) -> str:
    return f"{cents // 100:,}".replace(",", ".") + f",{cents % 100:02d}"


@settings(max_examples=400, deadline=None)
@given(cents=st.integers(min_value=0, max_value=10**11), lead=st.sampled_from(["Total: ", "deve ", "(", ""]))
def test_any_amount_round_trips_in_every_spelling(cents: int, lead: str) -> None:
    spellings = [f"${_en(cents)}", f"{_en(cents)} USD", f"US$ {_pt(cents)}", f"R${_pt(cents)}", _pt(cents)]
    if cents % 100 == 0:
        spellings += [f"${cents // 100:,}", f"R$ {_pt(cents)[:-3]}", f"{cents // 100} dollars"]
    for spelling in spellings:
        figures = money_figures(f"{lead}{spelling}.")
        assert [c for _, c in figures] == [cents], spelling


def test_unsupported_figures_flags_invented_whole_and_pt_amounts_but_keeps_gold_ones() -> None:
    gold = {"get_gold_customer_balance_and_invoices": {"outstanding_cents": 377906, "overdue_cents": 317221}}
    prose = "Devem US$ 3.779,06 (US$ 3.172,21 vencido); o orçamento semanal é $10,000 e a conta deve $1,250."
    assert unsupported_figures(prose, gold, budget_remaining_cents=49550) == ["$10,000", "$1,250"]
    assert unsupported_figures("The weekly budget is $500 and $495.50 is left.", {}, 49550) == []


# --- ARCH-05 end to end: the chat endpoint replaces such prose with the deterministic gold answer -----
LOWDOWN = "Give me the lowdown on this account."


def _keyed_chat(chat_app_factory, content):
    from src.copilot.llm_client import LLMCallResult

    client = chat_app_factory(llm_mode="auto", llm_api_key="test-key")
    calls: list[str] = []

    def model(*, messages, tools=None, timeout_seconds=20.0):
        calls.append(messages[-1]["content"])
        return LLMCallResult(output={"content": content, "tool_calls": []}, elapsed_seconds=0.4)

    client.app.state.collections_agent._llm.complete_with_tools = model  # never the network
    body = client.post(
        "/chat", headers={"X-Customer-Id": "cus_iufrdrca"}, json={"message": LOWDOWN, "conversation_id": "conv_money"}
    ).json()
    return body, calls


@pytest.mark.parametrize(
    "invented",
    [
        "Brindlecove Dental owes a total of $1,250.",  # whole dollars (ADR-008 SLM holdout)
        "The weekly AltPay budget is $10,000.",  # a policy figure the model made up
        "Eles devem R$ 12.000,00 no total.",  # pt-BR formatting
    ],
)
def test_chat_replaces_model_prose_with_whole_or_pt_figures_not_in_gold(chat_app_factory, invented) -> None:
    body, calls = _keyed_chat(chat_app_factory, invented)
    assert calls == [LOWDOWN] and body["answer"] != invented
    assert body["llm_provider"] == "deterministic" and "3,779.06" in body["answer"]
    assert body["model_cost_cents"] == 50  # the call happened, so it is billed


def test_chat_keeps_model_prose_citing_a_gold_figure_in_pt_formatting(chat_app_factory) -> None:
    body, _calls = _keyed_chat(chat_app_factory, "Eles devem US$ 3.779,06 no total.")
    assert body["llm_provider"].startswith("remote:") and body["answer"] == "Eles devem US$ 3.779,06 no total."
