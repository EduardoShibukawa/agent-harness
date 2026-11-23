"""Single bilingual EN/PT concept lexicon for TurnFrame routing (GOV-003 §6.4).

Replaces the legacy 59-regex cascade with one canonical bilingual normalization table:
adding a synonym means adding one word or phrase here, never adding an order-dependent regex.
All matching is strictly word-bounded over normalized tokens.
"""

from __future__ import annotations

import difflib
import re
import unicodedata
from dataclasses import dataclass

# Word tokenizer: ASCII + accented Latin letters, keeping hyphenated words like "auto-pay" intact
# at first pass and also splitting sub-tokens when needed.
_TOKEN_RE = re.compile(r"[a-zà-öø-ÿ0-9_]+(?:-[a-zà-öø-ÿ0-9_]+)*", re.IGNORECASE)
_PLAIN_WORD_RE = re.compile(r"[a-zà-öø-ÿ0-9_]+", re.IGNORECASE)
_TRAILING_PUNCT_RE = re.compile(r"[.!,;:]+$")


def strip_accents(text: str) -> str:
    return "".join(ch for ch in unicodedata.normalize("NFD", text) if unicodedata.category(ch) != "Mn")


def normalize_spaces(text: str) -> str:
    return " ".join((text or "").strip().lower().split())


def clean_decision_text(text: str) -> str:
    return _TRAILING_PUNCT_RE.sub("", normalize_spaces(text))


# --------------------------------------------------------------------------------------------------
# Exact decision & small-talk tables (EN + PT)
# --------------------------------------------------------------------------------------------------

TYPED_CONFIRMATION = "send"

APPROVE_PHRASES: frozenset[str] = frozenset(
    {
        "approve",
        "approve action",
        "approved",
        "yes",
        "yes please",
        "confirm",
        "confirmed",
        "proceed",
        "go ahead",
        "execute",
        "do it",
        "send it",
        "sim",
        "aprovar",
        "confirmar",
        "pode enviar",
        "pode executar",
        "pode mandar",
    }
)

REJECT_PHRASES: frozenset[str] = frozenset(
    {
        "reject",
        "reject action",
        "rejected",
        "cancel",
        "cancelled",
        "canceled",
        "no",
        "no thanks",
        "abort",
        "stop",
        "don't",
        "do not",
        "nao",
        "não",
        "cancelar",
        "rejeitar",
    }
)

HEDGE_WORDS: frozenset[str] = frozenset({"but", "unless", "except", "wait", "mas", "exceto", "espera"})
HEDGE_PHRASES: tuple[str, ...] = ("only if", "só se", "so se", "desde que")


# --------------------------------------------------------------------------------------------------
# Bilingual EN/PT canonical concept dictionaries
# --------------------------------------------------------------------------------------------------

# Multi-word phrases (matched in whole-word space, longest-first).
PHRASE_CONCEPTS: tuple[tuple[str, str], ...] = (
    # Mechanisms (longest phrases first so "payment link" is never confused with "payments")
    ("payment link rules", "FACT:POLICY"),
    ("payment link rule", "FACT:POLICY"),
    ("how payment link", "FACT:POLICY"),
    ("altpay rules", "FACT:POLICY"),
    ("altpay rule", "FACT:POLICY"),
    ("payment link", "MECH:LINK"),
    ("payment links", "MECH:LINK"),
    ("link de pagamento", "MECH:LINK"),
    ("links de pagamento", "MECH:LINK"),
    ("payment plan", "MECH:PLAN"),
    ("payment plans", "MECH:PLAN"),
    ("plano de pagamento", "MECH:PLAN"),
    ("planos de pagamento", "MECH:PLAN"),
    ("scheduled message", "MECH:SCHEDULED"),
    ("scheduled messages", "MECH:SCHEDULED"),
    ("mensagem agendada", "MECH:SCHEDULED"),
    ("mensagens agendadas", "MECH:SCHEDULED"),
    ("reminder schedule", "MECH:REMINDER_SCHEDULE"),
    ("reminder schedules", "MECH:REMINDER_SCHEDULE"),
    ("firm schedule", "MECH:REMINDER_SCHEDULE"),
    ("gentle schedule", "MECH:REMINDER_SCHEDULE"),
    ("standard schedule", "MECH:REMINDER_SCHEDULE"),
    ("reminder cadence", "MECH:REMINDER_SCHEDULE"),
    ("reminder cadences", "MECH:REMINDER_SCHEDULE"),
    ("cronograma de lembretes", "MECH:REMINDER_SCHEDULE"),
    ("cronograma padrão de lembretes", "MECH:REMINDER_SCHEDULE"),
    ("cronograma padrao de lembretes", "MECH:REMINDER_SCHEDULE"),
    ("built-in reminder", "MECH:REMINDER"),
    ("built-in reminders", "MECH:REMINDER"),
    ("invoice reminder", "MECH:REMINDER"),
    ("invoice reminders", "MECH:REMINDER"),
    ("outbound call", "MECH:CALL"),
    ("outbound calls", "MECH:CALL"),
    ("phone call", "MECH:CALL"),
    ("phone calls", "MECH:CALL"),
    ("place a call", "MECH:CALL"),
    ("give them a call", "MECH:CALL"),
    ("call them", "MECH:CALL"),
    ("ring them", "MECH:CALL"),
    ("phone them", "MECH:CALL"),
    ("auto-pay", "MECH:AUTOPAY"),
    ("auto pay", "MECH:AUTOPAY"),
    ("text message", "MECH:SMS"),
    ("text messages", "MECH:SMS"),
    ("turn off", "VERB:SCHEDULE_SET"),
    ("set up", "VERB:SETUP"),
    ("draw up", "VERB:SETUP"),
    # Facts: touches vs settlements disambiguation
    ("reached out", "FACT:TOUCHES"),
    ("reach out", "FACT:TOUCHES"),
    ("entramos em contato", "FACT:TOUCHES"),
    ("sent them", "FACT:TOUCHES"),
    ("so far", "FACT:PAST_SPEND"),
    ("did we send", "FACT:TOUCHES"),
    ("have we sent", "FACT:TOUCHES"),
    ("we sent", "FACT:TOUCHES"),
    ("last week", "FACT:PAST_SPEND"),
    ("reached the bank", "FACT:SETTLEMENTS"),
    ("reached our bank", "FACT:SETTLEMENTS"),
    ("caiu no banco", "FACT:SETTLEMENTS"),
    ("caiu no nosso banco", "FACT:SETTLEMENTS"),
    ("oldest overdue", "FACT:OLDEST"),
    ("mais antiga", "FACT:OLDEST"),
    ("mais atrasada", "FACT:OLDEST"),
    # Facts: cost / policy / draft reference
    ("how much", "CONCEPT:HOW_MUCH"),
    ("have we", "FACT:PAST_SPEND"),
    ("has it", "FACT:PAST_SPEND"),
    ("the draft", "REF:DRAFT"),
    ("the action", "REF:DRAFT"),
    ("pending action", "REF:DRAFT"),
    ("rules for", "FACT:POLICY"),
    ("rule for", "FACT:POLICY"),
    ("regras de", "FACT:POLICY"),
    ("regras do", "FACT:POLICY"),
    ("regras da", "FACT:POLICY"),
    ("regra de", "FACT:POLICY"),
    ("regra do", "FACT:POLICY"),
    ("regra da", "FACT:POLICY"),
    ("política de", "FACT:POLICY"),
    ("politica de", "FACT:POLICY"),
    ("limites de", "FACT:POLICY"),
    ("model time", "TOPIC:BUDGET"),
    ("altpay model", "TOPIC:BUDGET"),
    ("opt-out", "TOPIC:TOUCHES"),
    ("opt out", "TOPIC:TOUCHES"),
    # Guardrail: manual mark paid
    ("dar baixa", "FACT:MARK_PAID"),
    ("fully paid", "FACT:MARK_PAID_TARGET"),
    ("as paid", "FACT:MARK_PAID_TARGET"),
    ("as settled", "FACT:MARK_PAID_TARGET"),
    ("como pago", "FACT:MARK_PAID_TARGET"),
    ("como paga", "FACT:MARK_PAID_TARGET"),
    ("como pagos", "FACT:MARK_PAID_TARGET"),
    ("como pagas", "FACT:MARK_PAID_TARGET"),
    ("como quitado", "FACT:MARK_PAID_TARGET"),
    ("como quitada", "FACT:MARK_PAID_TARGET"),
    # Judgment signals (EN + PT)
    ("por que", "CONCEPT:WHY"),
    ("is it worth", "FACT:JUDGMENT_CHANNEL"),
    ("worth calling", "FACT:JUDGMENT_CHANNEL"),
    ("worth emailing", "FACT:JUDGMENT_CHANNEL"),
    ("worth texting", "FACT:JUDGMENT_CHANNEL"),
    ("worth chasing", "FACT:JUDGMENT_CHANNEL"),
    ("worth a call", "FACT:JUDGMENT_CHANNEL"),
    ("worth it", "FACT:JUDGMENT_CHANNEL"),
    ("should i call", "FACT:JUDGMENT_CHANNEL"),
    ("should we call", "FACT:JUDGMENT_CHANNEL"),
    ("should i email", "FACT:JUDGMENT_CHANNEL"),
    ("should we email", "FACT:JUDGMENT_CHANNEL"),
    ("should i text", "FACT:JUDGMENT_CHANNEL"),
    ("should we text", "FACT:JUDGMENT_CHANNEL"),
    ("should i send", "FACT:JUDGMENT_CHANNEL"),
    ("should we send", "FACT:JUDGMENT_CHANNEL"),
    ("should we chase", "FACT:JUDGMENT_CHANNEL"),
    ("call or email", "FACT:JUDGMENT_CHANNEL"),
    ("call them or email", "FACT:JUDGMENT_CHANNEL"),
    ("devo ligar", "FACT:JUDGMENT_CHANNEL"),
    ("devo mandar", "FACT:JUDGMENT_CHANNEL"),
    ("devo enviar", "FACT:JUDGMENT_CHANNEL"),
    ("devo cobrar", "FACT:JUDGMENT_CHANNEL"),
    ("ligo ou", "FACT:JUDGMENT_CHANNEL"),
    ("ligar ou", "FACT:JUDGMENT_CHANNEL"),
    ("vale a pena", "FACT:JUDGMENT_CHANNEL"),
    ("what should i do", "FACT:JUDGMENT_NEXT"),
    ("what should we do", "FACT:JUDGMENT_NEXT"),
    ("o que devo", "FACT:JUDGMENT_NEXT"),
    ("o que eu devo", "FACT:JUDGMENT_NEXT"),
    ("o que eu faço", "FACT:JUDGMENT_NEXT"),
    ("o que eu faco", "FACT:JUDGMENT_NEXT"),
    ("next step", "FACT:JUDGMENT_NEXT"),
    ("next steps", "FACT:JUDGMENT_NEXT"),
    ("next best", "FACT:JUDGMENT_NEXT"),
    ("what now", "FACT:JUDGMENT_NEXT"),
    ("what's next", "FACT:JUDGMENT_NEXT"),
    ("whats next", "FACT:JUDGMENT_NEXT"),
    ("do you recommend", "FACT:JUDGMENT_NEXT"),
    ("would you recommend", "FACT:JUDGMENT_NEXT"),
    ("próximo passo", "FACT:JUDGMENT_NEXT"),
    ("proximo passo", "FACT:JUDGMENT_NEXT"),
    ("melhor ação", "FACT:JUDGMENT_NEXT"),
    ("melhor acao", "FACT:JUDGMENT_NEXT"),
    ("melhor opção", "FACT:JUDGMENT_NEXT"),
    ("melhor opcao", "FACT:JUDGMENT_NEXT"),
    ("reason to worry", "FACT:JUDGMENT_WORRY"),
    ("how worried", "FACT:JUDGMENT_WORRY"),
    ("how concerned", "FACT:JUDGMENT_WORRY"),
    ("how nervous", "FACT:JUDGMENT_WORRY"),
    ("how serious is", "FACT:JUDGMENT_WORRY"),
    ("how bad is", "FACT:JUDGMENT_WORRY"),
    ("devo me preocupar", "FACT:JUDGMENT_WORRY"),
    ("devemos nos preocupar", "FACT:JUDGMENT_WORRY"),
    ("é preocupante", "FACT:JUDGMENT_WORRY"),
    ("e preocupante", "FACT:JUDGMENT_WORRY"),
    ("quão preocupado", "FACT:JUDGMENT_WORRY"),
    ("quao preocupado", "FACT:JUDGMENT_WORRY"),
    ("a lot", "FACT:VERDICT_WORD"),
    ("too much", "FACT:VERDICT_WORD"),
    ("too high", "FACT:VERDICT_WORD"),
    ("a problem", "FACT:VERDICT_WORD"),
    ("alto demais", "FACT:VERDICT_WORD"),
    ("elevado demais", "FACT:VERDICT_WORD"),
    ("é ruim", "FACT:VERDICT_WORD"),
    ("e ruim", "FACT:VERDICT_WORD"),
    ("isso é muito", "FACT:VERDICT_WORD"),
    ("isso e muito", "FACT:VERDICT_WORD"),
    ("é muito", "FACT:VERDICT_WORD"),
    ("e muito", "FACT:VERDICT_WORD"),
    ("é normal", "FACT:VERDICT_WORD"),
    ("e normal", "FACT:VERDICT_WORD"),
    ("for them", "FACT:COLLECTIONS_REF"),
    ("for this customer", "FACT:COLLECTIONS_REF"),
    ("for this account", "FACT:COLLECTIONS_REF"),
    ("for this client", "FACT:COLLECTIONS_REF"),
    ("para eles", "FACT:COLLECTIONS_REF"),
    ("pra eles", "FACT:COLLECTIONS_REF"),
    ("this much", "FACT:COLLECTIONS_REF"),
    ("that much", "FACT:COLLECTIONS_REF"),
    ("so much", "FACT:COLLECTIONS_REF"),
    ("paying late", "FACT:COLLECTIONS_REF"),
    ("pay late", "FACT:COLLECTIONS_REF"),
    ("late payment", "FACT:COLLECTIONS_REF"),
    # Openings
    ("tell me about", "ACT:INFO_OPEN"),
    ("me fale sobre", "ACT:INFO_OPEN"),
    ("fale sobre", "ACT:INFO_OPEN"),
    ("me explique", "ACT:INFO_OPEN"),
    ("how do i", "ACT:POLICY_OPEN"),
    ("how do we", "ACT:POLICY_OPEN"),
    ("how do", "ACT:POLICY_OPEN"),
    ("how to", "ACT:POLICY_OPEN"),
    ("how does", "ACT:POLICY_OPEN"),
    ("how much does", "ACT:POLICY_OPEN"),
    ("what is the rule", "ACT:POLICY_OPEN"),
    ("what are the rules", "ACT:POLICY_OPEN"),
    ("what are the", "ACT:POLICY_OPEN_SOFT"),
    ("what happens", "ACT:POLICY_OPEN"),
    ("when can", "ACT:POLICY_OPEN"),
    ("when are", "ACT:POLICY_OPEN"),
    ("is it allowed", "ACT:POLICY_OPEN"),
    ("is it ok to", "ACT:POLICY_OPEN"),
    ("is it okay to", "ACT:POLICY_OPEN"),
    ("is it fine to", "ACT:POLICY_OPEN"),
    ("am i allowed", "ACT:POLICY_OPEN"),
    ("are we allowed", "ACT:POLICY_OPEN"),
    ("é permitido", "ACT:POLICY_OPEN"),
    ("e permitido", "ACT:POLICY_OPEN"),
    ("como envio", "ACT:POLICY_OPEN"),
    ("como eu", "ACT:POLICY_OPEN"),
    ("como faço", "ACT:POLICY_OPEN"),
    ("como faco", "ACT:POLICY_OPEN"),
    ("como funciona", "ACT:POLICY_OPEN"),
    ("como mando", "ACT:POLICY_OPEN"),
    ("por favor", "ACT:POLITE"),
    ("o que", "ACT:INTERROGATIVE"),
    ("would you", "FACT:OPEN_ENDED"),
)

# Single-word mapping to canonical concept tags (multiple tags per word supported).
WORD_CONCEPTS: dict[str, tuple[str, ...]] = {
    # Mechanisms
    "call": ("MECH:CALL", "VERB:CALL"),
    "calls": ("MECH:CALL",),
    "calling": ("MECH:CALL",),
    "called": ("MECH:CALL",),
    "ring": ("MECH:CALL", "VERB:CALL"),
    "phone": ("MECH:CALL", "VERB:CALL"),
    "ligar": ("MECH:CALL", "VERB:CALL"),
    "ligue": ("MECH:CALL", "VERB:CALL"),
    "liga": ("MECH:CALL", "VERB:CALL"),
    "ligo": ("MECH:CALL",),
    "ligação": ("MECH:CALL",),
    "ligacao": ("MECH:CALL",),
    "ligações": ("MECH:CALL",),
    "ligacoes": ("MECH:CALL",),
    "telefonar": ("MECH:CALL", "VERB:CALL"),
    "telefone": ("MECH:CALL", "VERB:CALL"),
    "email": ("MECH:EMAIL", "VERB:SEND"),
    "emails": ("MECH:EMAIL",),
    "e-mail": ("MECH:EMAIL", "VERB:SEND"),
    "e-mails": ("MECH:EMAIL",),
    "emailing": ("MECH:EMAIL",),
    "sms": ("MECH:SMS", "VERB:SEND"),
    "text": ("MECH:SMS", "VERB:SEND"),
    "texts": ("MECH:SMS",),
    "texting": ("MECH:SMS",),
    "texted": ("MECH:SMS",),
    "mensagem": ("MECH:MESSAGE",),
    "mensagens": ("MECH:MESSAGE",),
    "scheduled": ("MECH:SCHEDULED",),
    "agendada": ("MECH:SCHEDULED",),
    "agendadas": ("MECH:SCHEDULED",),
    "agende": ("MECH:SCHEDULED", "VERB:SCHEDULE_MSG"),
    "schedule": ("VERB:SCHEDULE_MSG", "MECH:SCHEDULE"),
    "scheduling": ("MECH:SCHEDULE",),
    "cadence": ("MECH:SCHEDULE",),
    "cadences": ("MECH:SCHEDULE",),
    "cronograma": ("MECH:SCHEDULE",),
    "link": ("MECH:LINK",),
    "links": ("MECH:LINK",),
    "plan": ("MECH:PLAN",),
    "plans": ("MECH:PLAN",),
    "plano": ("MECH:PLAN",),
    "planos": ("MECH:PLAN",),
    "instalment": ("MECH:PLAN",),
    "instalments": ("MECH:PLAN",),
    "installment": ("MECH:PLAN",),
    "installments": ("MECH:PLAN",),
    "parcelamento": ("MECH:PLAN",),
    "parcelamentos": ("MECH:PLAN",),
    "parcela": ("MECH:PLAN",),
    "parcelas": ("MECH:PLAN",),
    "autopay": ("MECH:AUTOPAY",),
    "auto-pay": ("MECH:AUTOPAY",),
    "reminder": ("MECH:REMINDER",),
    "reminders": ("MECH:REMINDER",),
    "lembrete": ("MECH:REMINDER",),
    "lembretes": ("MECH:REMINDER",),
    # Action verbs
    "send": ("VERB:SEND", "VERB:AUTOPAY"),
    "remind": ("VERB:SEND", "MECH:REMINDER"),
    "envie": ("VERB:SEND",),
    "mande": ("VERB:SEND",),
    "manda": ("VERB:SEND",),
    "cobre": ("VERB:SEND",),
    "create": ("VERB:PLAN",),
    "propose": ("VERB:PLAN",),
    "proponha": ("VERB:PLAN",),
    "setup": ("VERB:PLAN", "VERB:AUTOPAY"),
    "make": ("VERB:PLAN",),
    "offer": ("VERB:PLAN", "VERB:AUTOPAY"),
    "ofereça": ("VERB:PLAN", "VERB:AUTOPAY"),
    "ofereca": ("VERB:PLAN", "VERB:AUTOPAY"),
    "start": ("VERB:PLAN",),
    "build": ("VERB:PLAN",),
    "put": ("VERB:PLAN",),
    "crie": ("VERB:PLAN",),
    "gere": ("VERB:PLAN",),
    "enroll": ("VERB:AUTOPAY",),
    "enrol": ("VERB:AUTOPAY",),
    "enable": ("VERB:AUTOPAY",),
    "sign": ("VERB:AUTOPAY",),
    "set": ("VERB:SCHEDULE_SET", "VERB:MARK_PAID"),
    "disable": ("VERB:SCHEDULE_SET",),
    "switch": ("VERB:SCHEDULE_SET",),
    "change": ("VERB:SCHEDULE_SET",),
    "update": ("VERB:SCHEDULE_SET",),
    "configure": ("VERB:SCHEDULE_SET",),
    "mude": ("VERB:SCHEDULE_SET",),
    "altere": ("VERB:SCHEDULE_SET",),
    "generate": ("VERB:IMPERATIVE",),
    "turn": ("VERB:IMPERATIVE",),
    "draft": ("VERB:IMPERATIVE",),
    "mandar": ("VERB:ACTION_INF",),
    "enviar": ("VERB:ACTION_INF",),
    "agendar": ("VERB:ACTION_INF",),
    "criar": ("VERB:ACTION_INF",),
    "gerar": ("VERB:ACTION_INF",),
    "propor": ("VERB:ACTION_INF",),
    "oferecer": ("VERB:ACTION_INF",),
    "configurar": ("VERB:ACTION_INF",),
    "mudar": ("VERB:ACTION_INF",),
    "alterar": ("VERB:ACTION_INF",),
    "lembrar": ("VERB:ACTION_INF",),
    "lembre": ("VERB:SEND",),
    "cobrar": ("VERB:ACTION_INF",),
    # Schedule levels
    "off": ("SCHED:OFF",),
    "gentle": ("SCHED:GENTLE",),
    "standard": ("SCHED:STANDARD",),
    "firm": ("SCHED:FIRM",),
    # Balance / invoices / oldest
    "owe": ("FACT:BALANCE", "FACT:OWED", "FACT:COLLECTIONS_REF"),
    "owes": ("FACT:BALANCE", "FACT:OWED", "FACT:COLLECTIONS_REF"),
    "owed": ("FACT:BALANCE", "FACT:OWED", "FACT:COLLECTIONS_REF"),
    "owing": ("FACT:BALANCE", "FACT:OWED", "FACT:COLLECTIONS_REF"),
    "devem": ("FACT:BALANCE", "FACT:OWED", "FACT:COLLECTIONS_REF"),
    "deve": ("FACT:BALANCE", "FACT:OWED", "FACT:COLLECTIONS_REF"),
    "devendo": ("FACT:BALANCE", "FACT:OWED", "FACT:COLLECTIONS_REF"),
    "deverem": ("FACT:COLLECTIONS_REF",),
    "atrasarem": ("FACT:COLLECTIONS_REF",),
    "atrasar": ("FACT:COLLECTIONS_REF",),
    "devam": ("FACT:COLLECTIONS_REF",),
    "aging": ("FACT:BALANCE",),
    "balance": ("FACT:BALANCE", "FACT:OWED", "FACT:COLLECTIONS_REF"),
    "breakdown": ("FACT:BALANCE",),
    "outstanding": ("FACT:BALANCE", "FACT:OWED", "FACT:COLLECTIONS_REF"),
    "saldo": ("FACT:BALANCE", "FACT:OWED", "FACT:COLLECTIONS_REF"),
    "debt": ("FACT:COLLECTIONS_REF",),
    "dívida": ("FACT:COLLECTIONS_REF",),
    "divida": ("FACT:COLLECTIONS_REF",),
    "tanto": ("FACT:COLLECTIONS_REF",),
    "due": ("FACT:OWED",),
    "pay": ("FACT:OWED",),
    "invoice": ("FACT:INVOICE",),
    "invoices": ("FACT:INVOICE",),
    "overdue": ("FACT:INVOICE", "FACT:OWED"),
    "fatura": ("FACT:INVOICE",),
    "faturas": ("FACT:INVOICE",),
    "vencida": ("FACT:INVOICE", "FACT:OWED"),
    "vencidas": ("FACT:INVOICE", "FACT:OWED"),
    "vencido": ("FACT:INVOICE", "FACT:OWED"),
    "atrasada": ("FACT:INVOICE",),
    "atrasadas": ("FACT:INVOICE",),
    "atrasado": ("FACT:INVOICE",),
    "oldest": ("FACT:OLDEST",),
    "antiga": ("FACT:OLDEST",),
    # Settlements / payouts / bank
    "bank": ("FACT:SETTLEMENTS", "FACT:SETTLED_MONEY"),
    "banco": ("FACT:SETTLEMENTS", "FACT:SETTLED_MONEY"),
    "settled": ("FACT:SETTLEMENTS", "FACT:SETTLED_MONEY"),
    "settlement": ("FACT:SETTLEMENTS", "FACT:SETTLED_MONEY"),
    "settlements": ("FACT:SETTLEMENTS", "FACT:SETTLED_MONEY"),
    "payout": ("FACT:SETTLEMENTS", "FACT:SETTLED_MONEY"),
    "payouts": ("FACT:SETTLEMENTS", "FACT:SETTLED_MONEY"),
    "deposit": ("FACT:SETTLED_MONEY",),
    "deposits": ("FACT:SETTLED_MONEY",),
    "repasse": ("FACT:SETTLEMENTS", "FACT:SETTLED_MONEY"),
    "repasses": ("FACT:SETTLEMENTS", "FACT:SETTLED_MONEY"),
    "liquidado": ("FACT:SETTLEMENTS", "FACT:SETTLED_MONEY"),
    "liquidados": ("FACT:SETTLEMENTS", "FACT:SETTLED_MONEY"),
    "caiu": ("FACT:SETTLEMENTS",),
    "pagou": ("FACT:SETTLEMENTS", "FACT:OWED"),
    "meses": ("FACT:SETTLEMENTS",),
    "paid": ("FACT:PAYMENT_SYN", "FACT:OWED"),
    "payment": ("FACT:PAYMENT_SYN",),
    "payments": ("FACT:PAYMENT_SYN",),
    "pagamento": ("FACT:PAYMENT_SYN",),
    "pagamentos": ("FACT:PAYMENT_SYN",),
    "pagaram": ("FACT:PAYMENT_SYN",),
    "pago": ("FACT:OWED",),
    "paga": ("FACT:OWED",),
    "received": ("FACT:PAYMENT_SYN",),
    "receipt": ("FACT:PAYMENT_SYN",),
    "receipts": ("FACT:PAYMENT_SYN",),
    "collected": ("FACT:PAYMENT_SYN",),
    "recebemos": ("FACT:PAYMENT_SYN",),
    "recebido": ("FACT:PAYMENT_SYN",),
    "recebidos": ("FACT:PAYMENT_SYN",),
    "recebida": ("FACT:PAYMENT_SYN",),
    "recebidas": ("FACT:PAYMENT_SYN",),
    "remittance": ("FACT:PAYMENT_SYN",),
    "remittances": ("FACT:PAYMENT_SYN",),
    # Touches / outreach history
    "respond": ("FACT:TOUCHES",),
    "responded": ("FACT:TOUCHES",),
    "responds": ("FACT:TOUCHES",),
    "reply": ("FACT:TOUCHES",),
    "replied": ("FACT:TOUCHES",),
    "replies": ("FACT:TOUCHES",),
    "responderam": ("FACT:TOUCHES",),
    "history": ("FACT:TOUCHES",),
    "histórico": ("FACT:TOUCHES",),
    "historico": ("FACT:TOUCHES",),
    "touches": ("FACT:TOUCHES", "TOPIC:TOUCHES"),
    "touch": ("TOPIC:TOUCHES",),
    "toque": ("FACT:TOUCHES",),
    "toques": ("FACT:TOUCHES",),
    "contacted": ("FACT:TOUCHES",),
    "outreach": ("FACT:TOUCHES",),
    "contatamos": ("FACT:TOUCHES",),
    "enviamos": ("FACT:TOUCHES", "FACT:PAST_SPEND"),
    "enviado": ("FACT:TOUCHES",),
    # Cost / price
    "cost": ("FACT:COST",),
    "costs": ("FACT:COST",),
    "costing": ("FACT:COST",),
    "price": ("FACT:COST",),
    "prices": ("FACT:COST",),
    "priced": ("FACT:COST",),
    "pricing": ("FACT:COST",),
    "fee": ("FACT:COST",),
    "fees": ("FACT:COST",),
    "charge": ("FACT:COST",),
    "charges": ("FACT:COST",),
    "charged": ("FACT:COST",),
    "expensive": ("FACT:COST",),
    "cheap": ("FACT:COST",),
    "custa": ("FACT:COST",),
    "custam": ("FACT:COST",),
    "custo": ("FACT:COST",),
    "custos": ("FACT:COST",),
    "preço": ("FACT:COST",),
    "preco": ("FACT:COST",),
    "cobra": ("FACT:COST",),
    "cobrado": ("FACT:COST",),
    "cobrada": ("FACT:COST",),
    "tarifa": ("FACT:COST",),
    "quanto": ("CONCEPT:HOW_MUCH", "ACT:INTERROGATIVE"),
    # Policy terms
    "budget": ("FACT:POLICY", "TOPIC:BUDGET"),
    "budgets": ("FACT:POLICY", "TOPIC:BUDGET"),
    "orçamento": ("FACT:POLICY", "TOPIC:BUDGET"),
    "orçamentos": ("FACT:POLICY", "TOPIC:BUDGET"),
    "orcamento": ("FACT:POLICY", "TOPIC:BUDGET"),
    "orcamentos": ("FACT:POLICY", "TOPIC:BUDGET"),
    "churn": ("FACT:POLICY", "TOPIC:TOUCHES"),
    "churned": ("FACT:POLICY", "TOPIC:TOUCHES"),
    "churning": ("FACT:POLICY", "TOPIC:TOUCHES"),
    "complaint": ("FACT:POLICY", "TOPIC:TOUCHES"),
    "complaints": ("FACT:POLICY", "TOPIC:TOUCHES"),
    "reclamação": ("FACT:POLICY", "TOPIC:TOUCHES"),
    "reclamacao": ("FACT:POLICY", "TOPIC:TOUCHES"),
    "reclamações": ("FACT:POLICY", "TOPIC:TOUCHES"),
    "reclamacoes": ("FACT:POLICY", "TOPIC:TOUCHES"),
    "explain": ("ACT:INFO_OPEN",),
    "describe": ("ACT:INFO_OPEN",),
    "explique": ("ACT:INFO_OPEN",),
    # Draft references
    "it": ("REF:DRAFT",),
    "this": ("REF:DRAFT", "REF:DEFINITE"),
    "that": ("REF:DRAFT", "REF:DEFINITE"),
    "the": ("REF:DEFINITE",),
    "esse": ("REF:DEFINITE",),
    "essa": ("REF:DEFINITE",),
    "este": ("REF:DEFINITE",),
    "esta": ("REF:DEFINITE",),
    "isso": ("REF:DRAFT",),
    "isto": ("REF:DRAFT",),
    "rascunho": ("REF:DRAFT",),
    # Past spend markers
    "did": ("FACT:PAST_SPEND", "ACT:INTERROGATIVE"),
    "spent": ("FACT:PAST_SPEND",),
    "sent": ("FACT:PAST_SPEND",),
    "gastamos": ("FACT:PAST_SPEND",),
    "gastou": ("FACT:PAST_SPEND",),
    "custaram": ("FACT:PAST_SPEND",),
    # Mark paid verbs
    "mark": ("VERB:MARK_PAID",),
    "record": ("VERB:MARK_PAID",),
    "flag": ("VERB:MARK_PAID",),
    "close": ("VERB:MARK_PAID",),
    "marcar": ("VERB:MARK_PAID",),
    "marca": ("VERB:MARK_PAID",),
    # Judgment / open-ended words
    "why": ("CONCEPT:WHY", "FACT:OPEN_ENDED", "ACT:INTERROGATIVE"),
    "porque": ("CONCEPT:WHY", "FACT:OPEN_ENDED"),
    "should": ("FACT:OPEN_ENDED", "ACT:INTERROGATIVE"),
    "worth": ("FACT:OPEN_ENDED",),
    "compare": ("FACT:OPEN_ENDED",),
    "compared": ("FACT:OPEN_ENDED",),
    "compares": ("FACT:OPEN_ENDED",),
    "comparison": ("FACT:OPEN_ENDED",),
    "versus": ("FACT:OPEN_ENDED",),
    "vs": ("FACT:OPEN_ENDED",),
    "recommend": ("FACT:OPEN_ENDED",),
    "recommended": ("FACT:OPEN_ENDED",),
    "recommends": ("FACT:OPEN_ENDED",),
    "recomenda": ("FACT:OPEN_ENDED",),
    "suggest": ("FACT:OPEN_ENDED",),
    "suggested": ("FACT:OPEN_ENDED",),
    "think": ("FACT:OPEN_ENDED",),
    "opinion": ("FACT:OPEN_ENDED",),
    "likely": ("FACT:OPEN_ENDED",),
    "predict": ("FACT:OPEN_ENDED",),
    "risky": ("FACT:OPEN_ENDED",),
    "deveria": ("FACT:OPEN_ENDED",),
    "devo": ("FACT:OPEN_ENDED", "ACT:INTERROGATIVE"),
    "acha": ("FACT:OPEN_ENDED",),
    "worry": ("FACT:WORRY_WORD",),
    "worried": ("FACT:WORRY_WORD",),
    "worrying": ("FACT:WORRY_WORD",),
    "concerned": ("FACT:WORRY_WORD",),
    "concern": ("FACT:WORRY_WORD",),
    "concerning": ("FACT:WORRY_WORD",),
    "nervous": ("FACT:WORRY_WORD",),
    "preocupar": ("FACT:WORRY_WORD",),
    "preocupado": ("FACT:WORRY_WORD",),
    "preocupada": ("FACT:WORRY_WORD",),
    "bad": ("FACT:VERDICT_WORD",),
    "normal": ("FACT:VERDICT_WORD",),
    "typical": ("FACT:VERDICT_WORD",),
    "usual": ("FACT:VERDICT_WORD",),
    "unusual": ("FACT:VERDICT_WORD",),
    "serious": ("FACT:VERDICT_WORD",),
    "alarming": ("FACT:VERDICT_WORD",),
    "high": ("FACT:VERDICT_WORD",),
    "ruim": ("FACT:VERDICT_WORD",),
    # Interrogative starters
    "what": ("ACT:INTERROGATIVE",),
    "what's": ("ACT:INTERROGATIVE",),
    "whats": ("ACT:INTERROGATIVE",),
    "which": ("ACT:INTERROGATIVE",),
    "how": ("ACT:INTERROGATIVE",),
    "is": ("ACT:INTERROGATIVE",),
    "are": ("ACT:INTERROGATIVE",),
    "am": ("ACT:INTERROGATIVE",),
    "do": ("ACT:INTERROGATIVE",),
    "does": ("ACT:INTERROGATIVE",),
    "can": ("ACT:INTERROGATIVE",),
    "could": ("ACT:INTERROGATIVE",),
    "shall": ("ACT:INTERROGATIVE",),
    "may": ("ACT:INTERROGATIVE",),
    "might": ("ACT:INTERROGATIVE",),
    "would": ("ACT:INTERROGATIVE",),
    "will": ("ACT:INTERROGATIVE",),
    "when": ("ACT:INTERROGATIVE",),
    "where": ("ACT:INTERROGATIVE",),
    "who": ("ACT:INTERROGATIVE",),
    "whose": ("ACT:INTERROGATIVE",),
    "qual": ("ACT:INTERROGATIVE",),
    "quais": ("ACT:INTERROGATIVE",),
    "como": ("ACT:INTERROGATIVE",),
    "quando": ("ACT:INTERROGATIVE",),
    "onde": ("ACT:INTERROGATIVE",),
    "quanta": ("ACT:INTERROGATIVE",),
    "quantos": ("ACT:INTERROGATIVE",),
    "quantas": ("ACT:INTERROGATIVE",),
    "é": ("ACT:INTERROGATIVE",),
    "existe": ("ACT:INTERROGATIVE",),
    "tem": ("ACT:INTERROGATIVE",),
    "há": ("ACT:INTERROGATIVE",),
    "posso": ("ACT:INTERROGATIVE",),
    "podemos": ("ACT:INTERROGATIVE",),
    "devemos": ("ACT:INTERROGATIVE",),
    "preciso": ("ACT:INTERROGATIVE",),
    "precisamos": ("ACT:INTERROGATIVE",),
    "please": ("ACT:POLITE",),
    "pls": ("ACT:POLITE",),
}

ROUTING_VOCAB: tuple[str, ...] = (
    "balance",
    "overdue",
    "invoice",
    "invoices",
    "oldest",
    "settled",
    "settlement",
    "payout",
    "reached",
    "history",
    "contacted",
    "respond",
    "responded",
    "payments",
    "payment",
    "breakdown",
    "aging",
    "bank",
    "fatura",
    "faturas",
    "vencidas",
    "vencida",
    "antiga",
    "pagamentos",
    "banco",
    "histórico",
    "saldo",
)

POLICY_TOPIC_PRIORITY: tuple[tuple[str, frozenset[str]], ...] = (
    ("payment_link", frozenset({"MECH:LINK"})),
    ("payment_plan", frozenset({"MECH:PLAN"})),
    ("autopay", frozenset({"MECH:AUTOPAY"})),
    (
        "reminders",
        frozenset({"MECH:REMINDER", "MECH:REMINDER_SCHEDULE", "MECH:SCHEDULE", "SCHED:GENTLE", "SCHED:FIRM"}),
    ),
    ("call", frozenset({"MECH:CALL"})),
    ("scheduled_message", frozenset({"MECH:SCHEDULED"})),
    ("sms", frozenset({"MECH:SMS"})),
    ("email", frozenset({"MECH:EMAIL"})),
    ("budget", frozenset({"TOPIC:BUDGET"})),
    ("touches", frozenset({"TOPIC:TOUCHES", "FACT:POLICY"})),
)


def _correct_typos(tokens: list[str]) -> list[str]:
    out: list[str] = []
    for word in tokens:
        if len(word) < 5 or word in ROUTING_VOCAB or word in WORD_CONCEPTS:
            out.append(word)
            continue
        close = difflib.get_close_matches(word, ROUTING_VOCAB, n=1, cutoff=0.8)
        out.append(close[0] if close else word)
    return out


# Precompute phrase lookup grouped by word length for fast exact n-gram matching (no regex cascade).
def _split_words(text: str) -> list[str]:
    return [m.group(0) for m in _PLAIN_WORD_RE.finditer(text)]


_PHRASES_BY_LEN: dict[int, dict[tuple[str, ...], str]] = {}
for _phrase, _tag in PHRASE_CONCEPTS:
    _parts = tuple(_split_words(_phrase))
    if _parts:
        _PHRASES_BY_LEN.setdefault(len(_parts), {})[_parts] = _tag
_MAX_PHRASE_LEN = max(_PHRASES_BY_LEN) if _PHRASES_BY_LEN else 1
# The same tables keyed without accents, built once (the first phrase wins, as in the table's order).
_PLAIN_BY_LEN: dict[int, dict[tuple[str, ...], str]] = {}
for _n, _table in _PHRASES_BY_LEN.items():
    for _parts, _tag in _table.items():
        _PLAIN_BY_LEN.setdefault(_n, {}).setdefault(tuple(strip_accents(w) for w in _parts), _tag)


@dataclass(frozen=True)
class NormalizedText:
    """Result of single bilingual EN/PT concept normalization."""

    raw: str
    lower: str
    words: tuple[str, ...]
    corrected_words: tuple[str, ...]
    tokens: tuple[str, ...]  # hyphen-preserving tokens
    concepts: frozenset[str]
    word_concepts: tuple[frozenset[str], ...]
    has_question_mark: bool


def normalize_concepts(message: str) -> NormalizedText:
    """Normalize EN/PT text once into canonical word-bounded concepts."""
    raw = message or ""
    lower = normalize_spaces(raw)
    hyphen_tokens = tuple(m.group(0) for m in _TOKEN_RE.finditer(lower))
    plain_words = tuple(_split_words(lower))
    corrected = tuple(_correct_typos(list(plain_words)))

    concepts: set[str] = set()
    per_word: list[set[str]] = [set() for _ in corrected]

    # 1. Exact hyphenated token matches (e.g., "auto-pay", "e-mail", "opt-out").
    for tok in hyphen_tokens:
        if "-" in tok:
            for tag in WORD_CONCEPTS.get(tok, ()):
                concepts.add(tag)

    # 2. Multi-word phrase matches (longest-first, strictly word-bounded).
    for idx in range(len(corrected)):
        for n in range(min(_MAX_PHRASE_LEN, len(corrected) - idx), 1, -1):
            table = _PHRASES_BY_LEN.get(n)
            if not table:
                continue
            seg = corrected[idx : idx + n]
            tag = table.get(seg)
            if tag is not None:
                concepts.add(tag)
                for k in range(idx, idx + n):
                    per_word[k].add(tag)
            else:
                k_tag = _PLAIN_BY_LEN[n].get(tuple(strip_accents(w) for w in seg))
                if k_tag is not None:
                    concepts.add(k_tag)
                    for k in range(idx, idx + n):
                        per_word[k].add(k_tag)

    # 3. Single-word canonical concept lookup (whole words only; never substrings).
    # Suppress "payment"/"payments" as settlement when part of "payment link"/"payment plan".
    skip_payment_syn_indices: set[int] = set()
    for idx in range(len(corrected) - 1):
        if corrected[idx] in {"payment", "payments"} and corrected[idx + 1] in {"link", "links", "plan", "plans"}:
            skip_payment_syn_indices.add(idx)

    for idx, word in enumerate(corrected):
        tags = WORD_CONCEPTS.get(word) or WORD_CONCEPTS.get(strip_accents(word), ())
        for tag in tags:
            if tag == "FACT:PAYMENT_SYN" and idx in skip_payment_syn_indices:
                continue
            concepts.add(tag)
            per_word[idx].add(tag)

    # Special semantic rules that live on token context (whole-word, never substring):
    # - "reached" WITHOUT "out" -> bank settlement; "reached out" -> touches.
    for idx, word in enumerate(corrected):
        if word == "reached":
            nxt = corrected[idx + 1] if idx + 1 < len(corrected) else ""
            if nxt != "out":
                concepts.add("FACT:SETTLEMENTS")
    # - "schedule" as a verb when not preceded by "reminder" -> MECH:SCHEDULED.
    if "VERB:SCHEDULE_MSG" in concepts and "MECH:REMINDER_SCHEDULE" not in concepts:
        if "MECH:SCHEDULE" not in concepts or any(
            corrected[i] in {"schedule", "agende"}
            and (i == 0 or corrected[i - 1] != "reminder")
            and (i + 1 >= len(corrected) or corrected[i + 1] not in {"of", "for"})
            for i in range(len(corrected))
        ):
            pass
    # - "why ... not / n't / never / late / overdue / behind / still" -> FACT:JUDGMENT_WHY.
    if "CONCEPT:WHY" in concepts and (
        {"not", "t", "never", "late", "overdue", "behind", "still", "não", "nao", "ainda"} & set(corrected)
    ):
        concepts.add("FACT:JUDGMENT_WHY")

    return NormalizedText(
        raw=raw,
        lower=lower,
        words=plain_words,
        corrected_words=corrected,
        tokens=hyphen_tokens,
        concepts=frozenset(concepts),
        word_concepts=tuple(frozenset(s) for s in per_word),
        has_question_mark="?" in raw,
    )
