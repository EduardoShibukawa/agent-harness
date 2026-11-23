"""Partial coverage: "I understood X; we don't have Y" (item 8a, after NVIDIA auto-ontology `kb_coverage`).

A channel AltPay does not have (WhatsApp, Telegram, push, fax, a letter, a voicemail drop…) is a slot extracted
from whole tokens against the data list below, EN + pt-BR. It takes precedence in the decision table (D07): a request
or a question that names one never becomes a draft; the answer names the missing channel and offers the nearest
supported ones as canonical chips. AltPay's real mechanisms: email, SMS, call, payment link, Auto-Pay, the reminder
schedule (and a scheduled email/SMS, a payment plan).
"""

from __future__ import annotations

from dataclasses import dataclass

# phrase (whole tokens) -> (name as shown, nearest supported topic). Longest phrases first.
UNSUPPORTED: dict[str, tuple[str, str]] = {
    "push notification": ("push notifications", "sms"),
    "push notifications": ("push notifications", "sms"),
    "notificação push": ("push notifications", "sms"),
    "notificações push": ("push notifications", "sms"),
    "facebook messenger": ("Facebook Messenger", "sms"),
    "voice mail": ("voicemail drops", "call"),
    "voice message": ("voice messages", "call"),
    "mensagem de voz": ("voice messages", "call"),
    "correio de voz": ("voicemail drops", "call"),
    "snail mail": ("postal mail", "email"),
    "postal mail": ("postal mail", "email"),
    "by post": ("postal mail", "email"),
    "pelo correio": ("postal mail", "email"),
    "por correio": ("postal mail", "email"),
    "certified mail": ("postal mail", "email"),
    "whatsapp": ("WhatsApp", "sms"),
    "zap": ("WhatsApp", "sms"),  # pt-BR slang for WhatsApp
    "wpp": ("WhatsApp", "sms"),
    "zapzap": ("WhatsApp", "sms"),
    "telegram": ("Telegram", "sms"),
    "imessage": ("iMessage", "sms"),
    "messenger": ("Facebook Messenger", "sms"),
    "wechat": ("WeChat", "sms"),
    "viber": ("Viber", "sms"),
    "linkedin": ("LinkedIn", "email"),
    "voicemail": ("voicemail drops", "call"),
    "fax": ("fax", "email"),
    "faxes": ("fax", "email"),
    "letter": ("letters", "email"),
    "letters": ("letters", "email"),
    "carta": ("letters", "email"),
    "cartas": ("letters", "email"),
    "telegrama": ("telegrams", "email"),
}
# The nearest supported topic, then a second option for the "X or Y?" chips.
CHIPS: dict[str, tuple[str, str]] = {"sms": ("sms", "email"), "email": ("email", "sms"), "call": ("call", "sms")}
_BY_LEN = sorted(((tuple(k.split()), v) for k, v in UNSUPPORTED.items()), key=lambda e: -len(e[0]))


@dataclass(frozen=True)
class Unsupported:
    name: str  # the channel as the answer names it ("WhatsApp")
    nearest: str  # the nearest supported topic ("sms")

    @property
    def chips(self) -> tuple[str, str]:
        return CHIPS[self.nearest]


def unsupported_mechanism(toks: list[str]) -> Unsupported | None:
    """The first unsupported channel the phrase names (whole tokens), or None."""
    for words, (name, nearest) in _BY_LEN:
        n = len(words)
        for i in range(len(toks) - n + 1):
            if tuple(toks[i : i + n]) == words:
                return Unsupported(name, nearest)
    return None
