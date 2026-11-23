"""Slot extractors over whole tokens (never substrings), EN + pt-BR.

invoices        InvoiceRef(kind = ids | all_open | all_overdue | oldest | previous | default, ids). 'that one' / 'it'
                / 'essa' refer to the invoices named in the previous turn (conversation state, ARCH-47); an
                expletive 'it' ("is it possible", "is it ok") and words that merely contain 'it' ('with',
                'switch') do not.
channel         'email' | 'sms' (the word the collector used), else None
contact         the contact_id of a contact named as whole tokens (full or first name)
schedule_level  off | gentle | standard | firm, only with a reminder-schedule word or topic=schedule
instalments     the number of instalments as written (2–6 is the AltPay rule; the tool validates)
send_at         the date/time words as written ("tomorrow at 10am"); never resolved here
constraint      a rule constraint the phrase names ("at 9pm", "sem consentimento", "twice") — Q7
judgment_kind   why_unpaid | channel | next_step | concern | verdict (concept lexicon)
policy_subtopic budget | touches for a general rules question (concept lexicon)
reads           the Gold reads a fact question names (several: "what do they owe and did they reply?")
mechanisms      the AltPay mechanisms named (concept lexicon): the open-draft note and the one-draft-per-turn note
period          the settlement window as written (PeriodSpec), resolved against gold's as_of by the read tool
charts          which charts the phrase asks about ("chart", "aging", "paid", …)
unsupported_mechanism  a channel AltPay does not have (WhatsApp, fax, letter …) and its nearest supported topic
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field

from src.copilot.routing.concepts import NormalizedText

_TOKEN = re.compile(r"[a-z0-9à-öø-ÿ]+(?:[-'][a-z0-9à-öø-ÿ]+)*|\?", re.I)

BALANCE = "get_gold_customer_balance_and_invoices"
OLDEST = "get_gold_oldest_overdue_invoice"
SETTLEMENTS = "get_gold_bank_settlements"
TOUCHES = "get_customer_contacts_and_touch_history"
READ_ORDER = (BALANCE, OLDEST, SETTLEMENTS, TOUCHES)


def tokens(text: str) -> list[str]:
    return [t.lower() for t in _TOKEN.findall(text or "")]


def _find(toks: list[str], phrase: str) -> list[int]:
    p = phrase.split()
    return [i for i in range(len(toks) - len(p) + 1) if toks[i : i + len(p)] == p]


def _any(toks: list[str], phrases) -> bool:
    return any(_find(toks, p) for p in phrases)


@dataclass(frozen=True)
class InvoiceRef:
    kind: str = "default"  # ids | all_open | all_overdue | oldest | previous | default
    ids: tuple[str, ...] = ()


@dataclass(frozen=True)
class PeriodSpec:
    """A settlement window as written: kind = range | prev_calendar | this_month | month | days | default."""

    kind: str = "default"
    start: str = ""
    end: str = ""
    month: int = 0
    year: int = 0
    days: int = 30
    label: str = "last 30 days"


@dataclass(frozen=True)
class Slots:
    invoices: InvoiceRef = field(default_factory=InvoiceRef)
    channel: str | None = None
    contact: str | None = None
    schedule_level: str | None = None
    instalments: int | None = None
    send_at: str | None = None
    constraint: bool = False
    judgment_kind: str | None = None
    policy_subtopic: str | None = None
    reads: tuple[str, ...] = ()
    mechanisms: frozenset[str] = frozenset()
    period: PeriodSpec = field(default_factory=PeriodSpec)
    charts: frozenset[str] = frozenset()
    unsupported_mechanism: str | None = None
    open_ended: bool = False
    requested_tools: tuple[str, ...] = ()  # the write tool each clause asks for ("a reminder … and also call them")
    overview: bool = False  # an overview of the account ("give me the lowdown", "resumo da conta"): model synthesis


# --- invoices -------------------------------------------------------------------------------------------------------
_ID = re.compile(r"^(ql-\d+|inv_[a-z0-9]+)$")
_ALL = {"all", "every", "everything", "todas", "todos", "tudo"}
_OPEN = {"open", "outstanding", "unpaid", "aberto", "abertas", "abertos", "pendentes"}
_OVERDUE = {"overdue", "late", "past-due", "vencidas", "vencidos", "atrasadas", "atrasados", "vencida"}
_OLDEST = [
    "oldest",
    "most overdue",
    "longest overdue",
    "oldest one",
    "mais antiga",
    "mais atrasada",
    "mais velha",
    "mais antigo",
]
_PREV_PHRASES = [
    "that one",
    "that invoice",
    "this one",
    "this invoice",
    "the same one",
    "same invoice",
    "essa fatura",
    "essa aí",
    "aquela fatura",
    "aquela",
    "essa mesma",
    "a mesma",
    "dessa",
    "nessa",
    "daquela",
    "dessa fatura",
    "naquela",
]
_PREP_BEFORE_IT = {"for", "about", "on", "regarding", "re", "of", "to"}
_VERB_BEFORE_IT = {"send", "resend", "email", "text", "chase", "remind", "pay", "split", "cover", "include"}


def _previous_reference(toks: list[str]) -> bool:
    if _any(toks, _PREV_PHRASES):
        return True
    for i, t in enumerate(toks):
        if t in ("it", "ela"):
            prev = toks[i - 1] if i else ""
            nxt = toks[i + 1] if i + 1 < len(toks) else ""
            if prev in ("is", "was", "isn't", "will", "would") or nxt in (
                "possible",
                "ok",
                "okay",
                "worth",
                "allowed",
                "fine",
            ):
                continue  # expletive: "is it possible", "would it be ok"
            if prev in _PREP_BEFORE_IT or prev in _VERB_BEFORE_IT:
                return True
        if t == "essa" and (i + 1 == len(toks) or toks[i + 1] in ("?", "aí", "fatura", "mesma")):
            return True
    return False


def invoice_ref(toks: list[str]) -> InvoiceRef:
    ids: list[str] = []
    for t in toks:
        if _ID.match(t):
            ref = t.upper() if t.startswith("ql-") else t
            if ref not in ids:
                ids.append(ref)
    if ids:
        return InvoiceRef("ids", tuple(ids))
    for i, t in enumerate(toks):
        if t in _ALL:
            window = set(toks[i + 1 : i + 5])
            if window & _OVERDUE:
                return InvoiceRef("all_overdue")
            if window & _OPEN or window & {"invoices", "faturas", "their", "of"} or t in ("everything", "tudo"):
                return InvoiceRef("all_open")
    if _any(toks, _OLDEST):
        return InvoiceRef("oldest")
    if _previous_reference(toks):
        return InvoiceRef("previous")
    return InvoiceRef("default")


# --- channel, contact, schedule level, instalments, send time --------------------------------------------------------
_SMS = {"sms", "text", "texts", "texting", "texted", "torpedo"}
_EMAIL = {"email", "emails", "emailing", "emailed", "e-mail", "e-mails"}


def channel(toks: list[str]) -> str | None:
    for i, t in enumerate(toks):
        if t in _SMS or (t == "mensagem" and toks[i + 1 : i + 3] == ["de", "texto"]):
            return "sms"
        if t in _EMAIL:
            return "email"
    return None


def contact(toks: list[str], contacts: tuple[tuple[str, str], ...]) -> str | None:
    """The contact_id of the first contact whose full name, or whole first name, the phrase names."""
    for contact_id, name in contacts:
        parts = tokens(name)
        if parts and (_find(toks, " ".join(parts)) or parts[0] in toks):
            return contact_id
    return None


_SCHED_WORDS = {
    "reminder",
    "reminders",
    "schedule",
    "cadence",
    "cadência",
    "cadencia",
    "cronograma",
    "régua",
    "regua",
    "lembretes",
    "lembrete",
}
_LEVELS = [
    (
        "off",
        [
            "off",
            "stop",
            "pause",
            "disable",
            "kill",
            "desligar",
            "desligue",
            "desliga",
            "pausar",
            "pausa",
            "parar",
            "desligada",
            "desligado",
            "desativada",
            "desativar",
            "desative",
        ],
    ),
    ("gentle", ["gentle", "soft", "softer", "gentil", "suave", "leve"]),
    ("standard", ["standard", "normal", "default", "padrão", "padrao"]),
    ("firm", ["firm", "firmer", "strict", "stricter", "firme", "firmes", "rígido", "rigido"]),
]


def schedule_level(toks: list[str], topic: str | None = None) -> str | None:
    if topic != "schedule" and not (set(toks) & _SCHED_WORDS):
        return None
    for level, words in _LEVELS:
        if set(toks) & set(words) or (level == "off" and _any(toks, ["turn off", "switch off", "turn them off"])):
            return level
    return None


_NUM = {
    "two": 2,
    "three": 3,
    "four": 4,
    "five": 5,
    "six": 6,
    "seven": 7,
    "eight": 8,
    "duas": 2,
    "dois": 2,
    "três": 3,
    "tres": 3,
    "quatro": 4,
    "cinco": 5,
    "seis": 6,
    "sete": 7,
    "oito": 8,
}
_INST = {
    "instalment",
    "instalments",
    "installment",
    "installments",
    "payments",
    "parts",
    "parcelas",
    "vezes",
    "x",
    "pieces",
    "chunks",
}
_N_INST = re.compile(r"^(\d+)(?:-(?:instalment|installment|payment|part)s?|x)$")


def instalments(toks: list[str]) -> int | None:
    for i, t in enumerate(toks):
        m = _N_INST.match(t)
        if m:
            return int(m.group(1))
        n = int(t) if t.isdigit() else _NUM.get(t)
        if n is None:
            continue
        nxt = toks[i + 1] if i + 1 < len(toks) else ""
        prev = toks[i - 1] if i else ""
        if nxt in _INST or (
            prev in ("in", "into", "over", "em") and nxt in ("", "?", "months", "meses", "vezes", "parcelas")
        ):
            return n
    return None


_DAYS = {
    "tomorrow",
    "tonight",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "amanhã",
    "amanha",
    "segunda",
    "terça",
    "terca",
    "quarta",
    "quinta",
    "sexta",
    "sábado",
    "sabado",
    "domingo",
    "segunda-feira",
    "terça-feira",
    "quarta-feira",
    "quinta-feira",
    "sexta-feira",
}
_DAYPART = {"morning", "afternoon", "evening", "manhã", "manha", "tarde", "noite"}
_TIME = re.compile(r"^(\d{1,2}(:\d\d)?(am|pm|h|h\d\d)?|\d{1,2}h\d{0,2})$")
_SPAN_GLUE = {"at", "next", "this", "às", "as", "de", "à", "próxima", "proxima"}
_RELATIVE = {"within", "in", "em", "dentro"}


def send_at(text: str) -> str | None:
    """The date/time words as written: from the first to the last time word, gluing small connectives."""
    raw = [(m.group(0), m.start(), m.end()) for m in _TOKEN.finditer(text or "")]
    low = [r[0].lower() for r in raw]
    hits = []
    for i, t in enumerate(low):
        is_time = (
            t in _DAYS
            or t in _DAYPART
            or bool(_TIME.match(t) and (re.search(r"[a-z:]", t) or (i and low[i - 1] in ("at", "às", "as"))))
        )
        if t == "week" and i and low[i - 1] in ("next", "this"):
            is_time = True
        if t == "vem" and i > 1 and low[i - 2] == "semana":
            is_time = True
        if t == "semana" and i and low[i - 1] in ("próxima", "proxima"):
            is_time = True
        if t in ("days", "hours", "dias", "horas") and i > 1 and low[i - 1].isdigit() and low[i - 2] in _RELATIVE:
            hits.extend((i - 2, i))  # a relative delay: "within 3 days", "em 2 dias"
            continue
        if is_time:
            hits.append(i)
    if not hits:
        return None
    a, b = min(hits), max(hits)
    while a > 0 and low[a - 1] in _SPAN_GLUE:
        a -= 1
    if b + 2 < len(low) and low[b + 1] == "their" and low[b + 2] == "time":
        b += 2
    return (text or "")[raw[a][1] : raw[b][2]]


# --- concept-lexicon slots: judgment kind, policy subtopic, reads, mechanisms -----------------------------------------
def judgment_kind(norm: NormalizedText) -> str | None:
    c = norm.concepts
    if "FACT:JUDGMENT_WHY" in c:
        return "why_unpaid"
    if "FACT:JUDGMENT_CHANNEL" in c:
        return "channel"
    if "FACT:JUDGMENT_NEXT" in c:
        return "next_step"
    if "FACT:JUDGMENT_WORRY" in c or "FACT:WORRY_WORD" in c:
        return "concern"
    if "FACT:VERDICT_WORD" in c and "FACT:COLLECTIONS_REF" in c:
        return "verdict"
    return None


def policy_subtopic(norm: NormalizedText) -> str | None:
    c = norm.concepts
    if "TOPIC:BUDGET" in c:
        return "budget"
    if "TOPIC:TOUCHES" in c or "FACT:POLICY" in c:
        return "touches"
    return None


def reads(norm: NormalizedText) -> tuple[str, ...]:
    c = norm.concepts
    selected: set[str] = set()
    asks_oldest = "FACT:OLDEST" in c
    if "FACT:BALANCE" in c or ("FACT:INVOICE" in c and not asks_oldest):
        selected.add(BALANCE)
    if asks_oldest:
        selected.add(OLDEST)
    if "FACT:SETTLEMENTS" in c or "FACT:PAYMENT_SYN" in c:
        selected.add(SETTLEMENTS)
    if "FACT:TOUCHES" in c:
        selected.add(TOUCHES)
    return tuple(name for name in READ_ORDER if name in selected)


# --- settlement window ------------------------------------------------------------------------------------------------
_MONTHS = {
    "january": 1,
    "jan": 1,
    "janeiro": 1,
    "february": 2,
    "feb": 2,
    "fevereiro": 2,
    "fev": 2,
    "march": 3,
    "mar": 3,
    "março": 3,
    "marco": 3,
    "april": 4,
    "apr": 4,
    "abril": 4,
    "abr": 4,
    "may": 5,
    "maio": 5,
    "mai": 5,
    "june": 6,
    "jun": 6,
    "junho": 6,
    "july": 7,
    "jul": 7,
    "julho": 7,
    "august": 8,
    "aug": 8,
    "agosto": 8,
    "ago": 8,
    "september": 9,
    "sep": 9,
    "sept": 9,
    "setembro": 9,
    "set": 9,
    "october": 10,
    "oct": 10,
    "outubro": 10,
    "out": 10,
    "november": 11,
    "nov": 11,
    "novembro": 11,
    "december": 12,
    "dec": 12,
    "dezembro": 12,
    "dez": 12,
}
_MONTH_RE = re.compile(
    r"\b(" + "|".join(sorted((re.escape(k) for k in _MONTHS), key=len, reverse=True)) + r")\b(?:\s+(?:de\s+)?(\d{4}))?"
)
_RANGE_RE = re.compile(
    r"(\d{4}-\d{2}-\d{2})\s*(?:to|until|through|thru|and|a|até|ate|e|-|–|\.\.)\s*(\d{4}-\d{2}-\d{2})"
)


def period(text: str) -> PeriodSpec:
    """The settlement window the phrase names, as written (the read tool anchors it to gold's as_of)."""
    msg = " ".join((text or "").lower().split())
    rng = _RANGE_RE.search(msg)
    if rng:
        return PeriodSpec("range", start=rng.group(1), end=rng.group(2))
    if any(
        k in msg
        for k in (
            "previous calendar month",
            "last calendar month",
            "mês calendário anterior",
            "mes calendario anterior",
        )
    ):
        return PeriodSpec("prev_calendar")
    if any(
        k in msg
        for k in ("this month", "calendar month", "este mês", "este mes", "mês atual", "mes atual", "mês corrente")
    ):
        return PeriodSpec("this_month")
    for m in _MONTH_RE.finditer(msg):
        token, year_txt = m.group(1), m.group(2)
        # Short tokens that are also common words only count with a year ("may 2031", "set 2031").
        if len(token) <= 3 and token in {"mar", "may", "set", "out", "ago", "dez", "mai", "abr"} and not year_txt:
            continue
        return PeriodSpec("month", month=_MONTHS[token], year=int(year_txt) if year_txt else 0)
    if any(k in msg for k in ("6 month", "six month", "180 day", "6 mes", "seis mes", "180 dia")):
        return PeriodSpec("days", days=180, label="last 6 months")
    if any(
        k in msg
        for k in ("3 month", "three month", "90 day", "quarter", "3 mes", "tres mes", "três mes", "90 dia", "trimestre")
    ):
        return PeriodSpec("days", days=90, label="last 90 days")
    if any(
        k in msg
        for k in ("12 month", "twelve month", "last year", "365 day", "12 mes", "ultimo ano", "último ano", "365 dia")
    ):
        return PeriodSpec("days", days=365, label="last 12 months")
    if any(
        k in msg
        for k in (
            "last month",
            "past month",
            "mês passado",
            "mes passado",
            "último mês",
            "ultimo mes",
            "30 day",
            "30 dia",
        )
    ):
        return PeriodSpec("days", days=30, label='last 30 days ("last month")')
    return PeriodSpec()


# --- chart hints ------------------------------------------------------------------------------------------------------
_CHART_EXPLICIT = ("chart", "graph", "gráfico", "grafico", "visual", "breakdown")
_CHART_AGING = (
    "owe",
    "overdue",
    "aging",
    "balance",
    "oldest",
    "invoice",
    "vencid",
    "atrasad",
    "fatura",
    "saldo",
    "devendo",
)
_CHART_SETTLEMENT = (
    "paid",
    "bank",
    "settled",
    "payout",
    "fee",
    "last month",
    "pago",
    "pagou",
    "banco",
    "liquidado",
    "taxa",
    "meses",
)
_CHART_OUTREACH = ("sent", "respond", "outreach", "touches", "enviado", "enviamos", "toque")


def chart_hints(text: str) -> frozenset[str]:
    msg = (text or "").lower()
    out = set()
    for name, keys in (
        ("explicit", _CHART_EXPLICIT),
        ("aging", _CHART_AGING),
        ("settlement", _CHART_SETTLEMENT),
        ("outreach", _CHART_OUTREACH),
    ):
        if any(k in msg for k in keys):
            out.add(name)
    return frozenset(out)


# --- a second action in a later clause ---------------------------------------------------------------------------------
_CLAUSE_JOIN = {"also", "then", "plus", "também", "tambem", "depois"}
_AND = {"and", "e"}
_MECH_TOOL = {
    "MECH:EMAIL": "send_payment_link_reminder",
    "MECH:SMS": "send_payment_link_reminder",
    "MECH:LINK": "send_payment_link_reminder",
    "MECH:REMINDER": "send_payment_link_reminder",
    "MECH:CALL": "place_outbound_call",
    "MECH:SCHEDULED": "schedule_message",
    "MECH:PLAN": "propose_payment_plan",
    "MECH:AUTOPAY": "offer_autopay",
    "MECH:REMINDER_SCHEDULE": "set_reminder_schedule",
}


# A word inside a multi-word mechanism ("reminder" in "reminder schedule") takes the phrase's mechanism.
_MECH_PRIORITY = (
    "MECH:REMINDER_SCHEDULE",
    "MECH:SCHEDULED",
    "MECH:PLAN",
    "MECH:LINK",
    "MECH:AUTOPAY",
    "MECH:CALL",
    "MECH:SMS",
    "MECH:EMAIL",
    "MECH:REMINDER",
)


def requested_tools(norm: NormalizedText) -> tuple[str, ...]:
    """The write tool named first in each clause ("Send a reminder and also call them" -> reminder, call).

    A clause starts at "also/then/também/depois", or at "and/e" followed by a verb; within it, the first word that
    names a mechanism decides (whole words, concept lexicon). One draft per turn: the card says what was skipped."""
    words, per_word = norm.corrected_words, norm.word_concepts
    starts = [0]
    for i, w in enumerate(words[1:], start=1):
        nxt = per_word[i + 1] if i + 1 < len(words) else frozenset()
        if w in _CLAUSE_JOIN or (w in _AND and any(t.startswith("VERB:") for t in nxt)):
            if i - starts[-1] > 1:
                starts.append(i)
    out: list[str] = []
    for a, b in zip(starts, starts[1:] + [len(words)]):
        for k in range(a, b):
            tool = next((_MECH_TOOL[t] for t in _MECH_PRIORITY if t in per_word[k]), None)
            if tool:
                if tool not in out:
                    out.append(tool)
                break
    return tuple(out)


_OVERVIEW = [
    "lowdown",
    "rundown",
    "overview",
    "summary",
    "summarise",
    "summarize",
    "sum up",
    "full picture",
    "big picture",
    "where things stand",
    "where we stand",
    "tell me about this account",
    "tell me about the account",
    "tell me about them",
    "status of the account",
    "account status",
    "resumo",
    "resuma",
    "resume a conta",
    "panorama",
    "visão geral",
    "visao geral",
    "me conta sobre",
    "como está a conta",
    "situação da conta",
]


def overview(toks: list[str]) -> bool:
    """An overview of the whole account (synthesis): answered by the model when one is configured."""
    return _any(toks, _OVERVIEW)
