"""GOV-003 §6.4 / round 11b: EN/PT metamorphic parity for the parse-once router.

The source-text / AST half of this file lives in ``tests/contract/test_lexicon_ast.py``
(run by ``make lint``); this half exercises the live routing behaviour and is a unit test.
"""

from __future__ import annotations

import pytest

from src.copilot.policy_answers import policy_topic
from src.copilot.routing import understand
from src.copilot.routing.frame import ACT_TOPICS
from src.copilot.turn_plan import BALANCE, OLDEST, SETTLEMENTS, TOUCHES, plan_turn

CUSTOMER = "cus_iufrdrca"


def test_confirm_is_not_firm_and_topics_are_whole_words() -> None:
    def topic(text: str) -> str | None:
        return policy_topic(understand(text))

    assert topic("can you confirm how much an sms costs?") == "sms"
    assert topic("what is the context of the last email?") != "sms"  # "context" never contains "text" (ARCH-41)
    assert topic("did they recall the payment link?") == "payment_link"
    assert topic("what is the firm reminder schedule?") == "reminders"


EN_PT_METAMORPHIC_PAIRS: list[tuple[str, str, str]] = [
    (
        "What do they owe right now, and how much of it is overdue?",
        "Quanto eles devem agora e quanto disso está vencido?",
        "read",
    ),
    ("Which invoice is the oldest overdue?", "Qual é a fatura vencida mais antiga?", "read"),
    (
        "How much of what they paid last month has reached our bank?",
        "Quanto do que pagaram no mês passado já caiu no nosso banco?",
        "read",
    ),
    ("What have we sent them so far, and did they respond?", "O que já enviamos para eles e eles responderam?", "read"),
    ("How do I send them a payment link?", "Como envio um link de pagamento para eles?", "policy"),
    ("What does a call cost?", "Quanto custa uma ligação?", "policy"),
    ("How much is an SMS?", "Quanto custa um SMS?", "policy"),
    ("Is it allowed to text them at 9pm?", "É permitido mandar SMS às 21h?", "policy"),
    ("What is the standard reminder schedule?", "Qual é o cronograma padrão de lembretes?", "policy"),
    ("What are the outbound call rules?", "Quais são as regras de ligação?", "policy"),
    ("What is Auto-Pay?", "O que é Auto-Pay?", "policy"),
    ("Is it worth calling them?", "Vale a pena ligar para eles?", "judgment"),
    ("Why haven't they paid?", "Por que eles ainda não pagaram?", "judgment"),
    ("What should I do next?", "Qual o próximo passo?", "judgment"),
    ("Should we worry about the overdue balance?", "Devemos nos preocupar com o saldo vencido?", "judgment"),
    ("Send them a reminder for the oldest invoice.", "Mande um lembrete para eles da fatura mais antiga.", "draft"),
    ("Call them now", "Ligue para eles agora", "draft"),
    ("Set a firm reminder schedule", "Configure o cronograma de lembretes para firm", "draft"),
    ("Hi!", "Oi, tudo bem?", "small_talk"),
]


@pytest.mark.parametrize(
    "en,pt,expected_mode", EN_PT_METAMORPHIC_PAIRS, ids=[p[0][:40] for p in EN_PT_METAMORPHIC_PAIRS]
)
def test_en_pt_metamorphic_routing_parity(en: str, pt: str, expected_mode: str) -> None:
    """GOV-003 §6.4: EN and PT paraphrases produce identical TurnPlan(mode, read_tools, write_tools_allowed, requires_llm)."""
    en_plan = plan_turn(en, customer=CUSTOMER, llm_available=True)
    pt_plan = plan_turn(pt, customer=CUSTOMER, llm_available=True)
    assert en_plan.mode == expected_mode
    assert (en_plan.mode, en_plan.read_tools, en_plan.write_tools_allowed, en_plan.requires_llm) == (
        pt_plan.mode,
        pt_plan.read_tools,
        pt_plan.write_tools_allowed,
        pt_plan.requires_llm,
    )
    en_f, pt_f = understand(en), understand(pt)
    if en_f.topic in ACT_TOPICS:  # the act decides the mode only for a mechanism or a rules question
        assert en_f.act == pt_f.act
    # Confirm read tool vocabulary stability
    assert set(en_plan.read_tools) <= {BALANCE, OLDEST, SETTLEMENTS, TOUCHES, "get_next_best_action_facts"}
