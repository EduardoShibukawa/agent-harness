"""Canonical messages behind the UI's suggestion buttons: "Draft it" on a preview, and the
"X or Y?" chips of a clarify turn. Each button sends one of these phrases as the collector's next message, and every
phrase routes deterministically to the route it names (`tests/unit/test_routing.py`), so a click never depends
on the classifier's mood. EN and pt-BR.
"""

from __future__ import annotations

LABELS: dict[str, tuple[str, str]] = {  # topic -> (EN, PT)
    "reminder": ("Reminder", "Lembrete"),
    "link": ("Payment link", "Link de pagamento"),
    "sms": ("SMS", "SMS"),
    "email": ("Email", "E-mail"),
    "schedule": ("Reminder schedule", "Régua de lembretes"),
    "scheduled_msg": ("Scheduled message", "Mensagem agendada"),
    "call": ("Call", "Ligação"),
    "plan": ("Payment plan", "Plano de pagamento"),
    "autopay": ("Auto-Pay", "Auto-Pay"),
    "read:balance": ("Balance", "Saldo"),
    "read:oldest": ("Oldest invoice", "Fatura mais antiga"),
    "read:settlements": ("Payments received", "Pagamentos recebidos"),
    "read:history": ("Outreach history", "Histórico de contato"),
    "judgment": ("What to do next", "Próximo passo"),
    "policy_misc": ("Account rules", "Regras da conta"),
}
LEVELS = ("gentle", "standard", "firm", "off")
_PT_LEVEL = {"gentle": "gentil", "standard": "padrão", "firm": "firme", "off": "desligada"}


def label(topic: str, lang: str = "en") -> str:
    en, pt = LABELS.get(topic, (topic, topic))
    return pt if lang == "pt" else en


def _for(invoices: list[str], lang: str) -> str:
    if not invoices:
        return ""
    joined = " and ".join(invoices) if lang == "en" else " e ".join(invoices)
    return (
        f" for {joined}"
        if lang == "en"
        else (f" da fatura {joined}" if len(invoices) == 1 else f" das faturas {joined}")
    )


def draft_message(
    topic: str,
    lang: str = "en",
    *,
    invoices: list[str] | None = None,
    channel: str | None = None,
    level: str | None = None,
    instalments: int | None = None,
    send_at: str | None = None,
) -> str:
    """The request that drafts `topic` (the "Draft it" button and a clarify chip after a request)."""
    inv = list(invoices or [])
    pt = lang == "pt"
    if topic in ("reminder", "sms", "email", "link"):
        what = (
            ("um link de pagamento" if topic == "link" else "um lembrete")
            if pt
            else ("a payment link" if topic == "link" else "a reminder")
        )
        chan = channel or ("sms" if topic == "sms" else "email" if topic == "email" else None)
        by = (
            (" por SMS" if chan == "sms" else " por e-mail" if chan == "email" else "")
            if pt
            else (" by SMS" if chan == "sms" else " by email" if chan == "email" else "")
        )
        return f"Mande {what}{_for(inv, lang)}{by}" if pt else f"Send them {what}{_for(inv, lang)}{by}"
    if topic == "call":
        about = (" sobre a fatura " + " e ".join(inv)) if pt and inv else (" about " + " and ".join(inv)) if inv else ""
        return f"Ligue para eles{about}" if pt else f"Call them{about}"
    if topic == "plan":
        n = (
            f" em {instalments} parcelas"
            if pt and instalments
            else f" in {instalments} instalments"
            if instalments
            else ""
        )
        return (
            f"Proponha um plano de pagamento{_for(inv, lang)}{n}"
            if pt
            else f"Propose a payment plan{_for(inv, lang)}{n}"
        )
    if topic == "autopay":
        return "Ofereça Auto-Pay para eles" if pt else "Offer them Auto-Pay"
    if topic == "schedule":
        lvl = level or "standard"
        return f"Mude a régua de lembretes para {_PT_LEVEL[lvl]}" if pt else f"Set their reminder schedule to {lvl}"
    if topic == "scheduled_msg":
        what = ("um SMS" if channel == "sms" else "um e-mail") if pt else ("an SMS" if channel == "sms" else "an email")
        when = (
            f" para {send_at}"
            if pt and send_at
            else f" for {send_at}"
            if send_at
            else (" para amanhã às 10h" if pt else " for tomorrow at 10am")
        )
        return f"Agende {what}{_for(inv, lang)}{when}" if pt else f"Schedule {what}{_for(inv, lang)}{when}"
    raise ValueError(f"no draft for topic {topic!r}")


def preview_message(topic: str, lang: str = "en") -> str:
    """The proposal that previews `topic` (a clarify chip after a proposal)."""
    pt = lang == "pt"
    return {
        "reminder": ("Podemos mandar um lembrete para eles?", "Can we send them a reminder?"),
        "link": ("Podemos mandar um link de pagamento para eles?", "Can we send them a payment link?"),
        "sms": ("Podemos mandar um SMS para eles?", "Can we send them an SMS?"),
        "email": ("Podemos mandar um e-mail para eles?", "Can we email them?"),
        "schedule": ("Devemos mudar a régua de lembretes deles?", "Should we change their reminder schedule?"),
        "scheduled_msg": ("Podemos agendar uma mensagem para eles?", "Can we schedule a message for them?"),
        "call": ("Podemos ligar para eles?", "Can we call them?"),
        "plan": ("Podemos oferecer um plano de pagamento?", "Can we offer them a payment plan?"),
        "autopay": ("Podemos oferecer Auto-Pay para eles?", "Can we offer them Auto-Pay?"),
    }[topic][0 if pt else 1]


def question_message(topic: str, lang: str = "en") -> str:
    """The question that answers `topic` (a clarify chip after a question, and for reads, judgment and rules)."""
    pt = lang == "pt"
    return {
        "reminder": ("Como funcionam os lembretes?", "How do reminders work?"),
        "link": ("Como funciona o link de pagamento?", "How do payment links work?"),
        "sms": ("Quais são as regras de SMS?", "What are the SMS rules?"),
        "email": ("Quais são as regras de e-mail?", "What are the email rules?"),
        "schedule": ("Qual é o cronograma padrão de lembretes?", "What is the standard reminder schedule?"),
        "scheduled_msg": ("Como funcionam as mensagens agendadas?", "How do scheduled messages work?"),
        "call": ("Quais são as regras de ligação?", "What are the call rules?"),
        "plan": ("Como funciona um plano de pagamento?", "How do payment plans work?"),
        "autopay": ("O que é Auto-Pay?", "What is Auto-Pay?"),
        "read:balance": ("Quanto eles devem?", "How much do they owe?"),
        "read:oldest": ("Qual é a fatura vencida mais antiga?", "Which invoice is the oldest overdue?"),
        "read:settlements": ("Quanto do que pagaram já caiu no banco?", "What have they paid recently?"),
        "read:history": ("O que já enviamos para eles?", "What have we sent them so far?"),
        "judgment": ("Qual o próximo passo?", "What should I do next?"),
        "policy_misc": ("Quanto do orçamento semanal sobrou?", "How much of the weekly budget is left?"),
    }[topic][0 if pt else 1]


def chip_message(topic: str, act: str, lang: str = "en") -> str:
    """The chip for one candidate topic of an "X or Y?" turn, in the form the collector used."""
    from src.copilot.routing.frame import MECHANISM_TOPICS

    if topic in MECHANISM_TOPICS:
        if act == "request":
            return draft_message(topic, lang)
        if act == "ask":
            return preview_message(topic, lang)
    return question_message(topic, lang)
