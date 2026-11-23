"""Surface-form rules of the router (pure Python, no numpy): the form features both the trainer
(`train/router.py`, scikit-learn) and the runtime (`engine.py`) compute, the speech-act rules
(EN + pt-BR, with the question-guard tie-breakers), language detection and the text pre-processing.
`understand()` (frame.py) is the only caller at runtime.
"""

from __future__ import annotations

import re

MECHS = ("reminder", "link", "sms", "email", "schedule", "scheduled_msg", "call", "plan", "autopay")
SEND = frozenset({"reminder", "link", "sms", "email"})  # one tool (send_payment_link_reminder) for draft/preview
POLICY_SAME = frozenset({"reminder", "schedule"})  # one policy answer
ACT_TOPICS = frozenset(MECHS) | {"policy_misc"}  # topics where the act decides the mode

# --- form features: the old regex ideas as *features* (Rasa RegexFeaturizer), never decisions. EN | pt-BR. --------
_PT_IMP = (
    r"mande|manda|envie|envia|ligue|liga|telefone|telefona|ofere[cç]a|oferece|proponha|prop[oõ]e|agende|agenda|"
    r"crie|cria|mude|muda|coloque|coloca|desligue|desliga|lembre|lembra|inscreva|inscreve|programe|programa|"
    r"fa[cç]a|faz|cobre|cobra|dispare|dispara|ative|ativa|pause|pausa|parcele|parcela|passe|passa|troque|troca|"
    r"reenvie|reenvia|gere|gera|monte|monta|divida|divide|deixe|deixa|escreva|escreve|refor[cç]e|refor[cç]a|"
    r"d[eê]|d[aá] uma"
)
_F = [
    (
        "you_modal",
        r"^\s*(?:ok,?\s*|so,?\s*)?(can|could|would|will)\s+you\b"
        r"|^\s*(?:ok,?\s*)?(voc[eê]|vc)\s+(pode|poderia|consegue|conseguiria)\b",
    ),
    ("pt_bare_modal", r"^\s*(?:ok,?\s*)?(pode|poderia|consegue|conseguiria)\s+(?!ser\b)"),
    (
        "we_i_modal",
        r"^\s*(?:ok,?\s*|so,?\s*)?(can|could|may|might|shall|should)\s+(we|i)\b"
        r"|^\s*(podemos|devemos|devo|posso|dever[ií]amos|a gente (pode|deve|podia|devia|deveria)|"
        r"ser[aá] que)\b",
    ),
    ("do_we", r"^\s*(do|did|does)\s+(we|i)\b"),
    (
        "suggest",
        r"^\s*(how about|what if|what about|is it ok(ay)? if|do you think we should|would it be ok)\b"
        r"|^\s*(que tal|e se a gente|e se|d[aá] pra|d[aá] para|vale|seria o caso)\b",
    ),
    ("polite_req", r"^\s*(please|pls|kindly)\b|\bplease\b|\bpor favor\b"),
    (
        "want_req",
        r"^\s*(i'?d like|i would like|i want|i need|let'?s|let us|go ahead|why don'?t you|would you mind|time to|"
        r"do you think you can|ok(ay)?\b|alright)\b"
        r"|^\s*(quero que|preciso que|vamos|bora|manda ver|beleza,)",
    ),
    (
        "wh",
        r"^\s*(what|what'?s|how|when|which|why|who|where|is|are|does)\b"
        r"|^\s*(o que|o qu[eê]|qual|quais|quanto|quanta|quantos|quantas|como|quando|por ?qu[eê]|onde|quem|[eé]|"
        r"existe|tem|h[aá]|eles|isso|em qual|em que|a que|de quem|para quem)\b",
    ),
    ("qmark", r"\?\s*$"),
    (
        "imperative",
        r"^\s*(send|call|email|e-mail|text|sms|offer|propose|set|turn|schedule|create|remind|put|change|queue|"
        r"give|phone|ring|dial|enroll|enrol|share|switch|move|stop|pause|make|split|spread|bump|chase|nudge|"
        r"drop|get|resend|sign|invite|follow|shoot|hit|kill|go|link|auto-pay|write)\b"
        r"|^\s*(" + _PT_IMP + r")\b",
    ),
    (
        "rule_word",
        r"\b(cost|costs|price|rules?|policy|allowed|legal|consent|limit|limits|restrictions?|how often|"
        r"how many times|opted out|explain|happens if|how do|how does|how would|why would)\b"
        r"|\b(custa|custo|pre[cç]o|regras?|pol[ií]tica|permitido|proibido|consentimento|limites?|"
        r"restri[cç][aãoõ]\w*|como funciona|o que acontece|como fa[cç]o|explica|explique|quantas vezes|"
        r"com que frequ[eê]ncia|a que horas|que horas|opt-?out|legal)\b",
    ),
    (
        "time_constraint",
        r"\b(\d{1,2}\s*(am|pm)|sunday|saturday|weekend|holiday|late at night|before \d|after \d)\b"
        r"|\b(\d{1,2}\s*h(\d\d)?|s[aá]bado|domingo|fim de semana|feriado|madrugada|antes das|depois das|"
        r"de noite|[àa] noite)\b",
    ),
    (
        "two_mechs_or",
        r"\b(call|email|text|sms|reminder|plan|auto-?pay|link|firm|gentle)\w*\b.*\bor\b.*"
        r"\b(call|email|text|sms|reminder|plan|auto-?pay|link|firm|gentle|stay|go)\w*"
        r"|\b(lig|telefon|e-?mail|sms|mensagem|lembrete|plano|parcel|auto-?pay|d[eé]bito|link|firme|gentil)\w*"
        r"\b.*\bou\b.*\b(lig|telefon|e-?mail|sms|mensagem|lembrete|plano|parcel|auto-?pay|d[eé]bito|link|"
        r"firme|gentil|ficar|ir)\w*",
    ),
    (
        "worth",
        r"\b(worth|recommend|better|worried|worry|concerned|normal|risk|risky|likely|good idea|help)\b"
        r"|\b(vale a pena|recomend\w*|melhor|preocup\w*|normal|risco|arriscad\w*|prov[aá]vel|boa ideia|"
        r"faz sentido|ajuda)\b",
    ),
    ("short", r"^\W*\w+\W*$"),
    (
        "time_ref",
        r"\b(tomorrow|tonight|monday|tuesday|wednesday|thursday|friday|next week|at \d{1,2}(:\d\d)?\s*(am|pm)?|"
        r"\d{1,2}\s*(am|pm)|morning|afternoon|evening)\b"
        r"|\b(amanh[aã]|segunda|ter[cç]a|quarta|quinta|sexta|semana que vem|pr[oó]xima semana|de manh[aã]|"
        r"[àa] tarde|[àa]s \d{1,2})",
    ),
    ("call_word", r"\b(call|calls|calling|ring|phone|dial)\b|\b(lig|telefon|chamada)\w*"),
    (
        "info_imperative",
        r"^\s*(please\s+)?(tell me|explain|describe|walk me through|show me how|remind me (how|what|why)|"
        r"help me understand|give me (the|an) (overview|rundown))\b"
        r"|^\s*(me\s+)?(explica|explique|fala sobre|fale sobre|me conta|me conte|descreve|descreva|"
        r"me ajuda a entender)\b",
    ),
    (
        "decision_word",
        r"^\s*(yes|yeah|yep|no|nope|approve|approved|reject|cancel|confirm|sure|ok|okay|k)\b[\s,.!?]*"
        r"(but|then|do it|please|it)?\b"
        r"|^\s*(sim|n[aã]o|aprovar|aprovo|aprovado|rejeitar|rejeito|cancelar|cancela|confirmo|confirmar|"
        r"beleza|pode ser|t[aá] bom|blz)\b",
    ),
]
FORMS = [(n, re.compile(p, re.I)) for n, p in _F]
FORM_NAMES = [n for n, _ in _F]
_FD = dict(_F)

RULE_YOU = re.compile(_FD["you_modal"], re.I)
RULE_PT_BARE = re.compile(_FD["pt_bare_modal"], re.I)
RULE_RULEWORD = re.compile(_FD["rule_word"], re.I)
RULE_TIME = re.compile(_FD["time_constraint"], re.I)
# A day named ("tomorrow at 10", "segunda às 9h") schedules a message; an hour alone ("at 9pm", "às 21h") is a rule
# constraint. Weekend/holiday words stay constraints.
RULE_DAY = re.compile(
    r"\b(tomorrow|tonight|monday|tuesday|wednesday|thursday|friday|next week|this week)\b"
    r"|\b(amanh[aã]|segunda|ter[cç]a|quarta|quinta|sexta|semana que vem|pr[oó]xima semana)\b",
    re.I,
)
# Question-guard rule 1: the rule constraints a question can name besides a bare hour —
# time of day, business hours, frequency, consent/authorisation, "without …", "more than …". EN | pt-BR.
RULE_CONSTRAINT = re.compile(
    r"\b(outside (of )?(business|office|working|their) hours|after hours|out of hours|late at night|at night|"
    r"(early|first thing) in the morning|in the middle of the night|overnight|"
    r"twice|three times|\d+ times|again today|every day|everyday|daily|every hour|hourly|more than|more often|"
    r"over the limit|beyond the limit|without|no consent|opted[- ]out|opt[- ]out|unsubscribed|"
    r"before (8|9)|after (5|6|7|8|9|10)|after (5|6|7|8|9|10) ?pm)\b"
    r"|\b(fora do (hor[aá]rio|expediente)|depois do (hor[aá]rio|expediente)|ap[oó]s o (hor[aá]rio|expediente)|"
    r"de madrugada|de noite|[àa] noite|tarde da noite|cedo demais|"
    r"duas vezes|tr[eê]s vezes|\d+ vezes|v[aá]rias vezes|de novo hoje|outra vez hoje|mais uma vez hoje|todo dia|"
    r"todos os dias|toda hora|mais de|acima do limite|al[eé]m do limite|sem|descadastr\w*|"
    r"n[aã]o (autorizou|consentiu|deu consentimento|deu autoriza[cç][aã]o)|antes das|depois das)\b",
    re.I,
)


class _RuleQ:
    """A rule word, or a time constraint that is not a scheduled day; `wide` adds the question-guard constraints."""

    def __init__(self, wide: bool) -> None:
        self.wide = wide

    def search(self, t: str):
        return (
            RULE_RULEWORD.search(t)
            or (self.wide and RULE_CONSTRAINT.search(t))
            or (RULE_TIME.search(t) and not RULE_DAY.search(t))
        )


RULE_Q_BASE = _RuleQ(wide=False)  # any sentence: "Send them an SMS at 9pm" asks the rule
RULE_Q = _RuleQ(wide=True)  # questions only: "Você pode mandar sem o link?" asks the rule (Q7 rule 1)
RULE_ASK = re.compile(
    _FD["we_i_modal"]
    + "|"
    + _FD["suggest"]
    + r"|^\s*(and|maybe|is it possible|are we able|do we|do i)\b|^\s*(e|talvez)\b",
    re.I,
)
RULE_WH = re.compile(_FD["wh"], re.I)
RULE_REQ = re.compile(_FD["polite_req"] + "|" + _FD["want_req"] + "|" + _FD["imperative"], re.I)
RULE_INFO = re.compile(_FD["info_imperative"], re.I)
RULE_WANT = re.compile(_FD["polite_req"] + "|" + _FD["want_req"], re.I)
RULE_WANT_START = re.compile(
    r"^\s*(why don'?t you|would you mind|let'?s|let us|i'?d like|i would like|i want|i need you|"
    r"go ahead|please)\b|^\s*(por favor|quero que|preciso que|vamos|bora|manda ver)\b",
    re.I,
)
RULE_DECIDE = re.compile(
    r"^\s*(yes|yeah|yep|no|nope|not now|approve|approved|reject|cancel|confirm|sure|ok|okay|k)\b"
    r"[\s,.!?]*($|but\b|then\b|do it\b|please\b|it\b|approve\b)"
    r"|^\s*(sim|n[aã]o|agora n[aã]o|aprovar|aprovo|aprovado|rejeitar|rejeito|cancelar|cancela|confirmo|"
    r"confirmar|beleza|pode ser|t[aá] bom|ok|manda ver|pode mandar|vai)\b[\s,.!?]*($|mas\b|ent[aã]o\b|pode\b|"
    r"por favor\b)",
    re.I,
)
_COST = re.compile(r"\b(cost|price|explain|confirm how|rules?|custa|custo|pre[cç]o|regras?|explica)\b", re.I)


# A bare mechanism noun asked as a question ("Reminder schedule?", "Um SMS?") asks what it is: a question, not a
# proposal (a proposal names a target or a verb: "Auto-Pay pra eles?", "Phone them?", "Mando SMS?").
_BARE_NOUNS = frozenset(
    {
        "reminder",
        "reminders",
        "schedule",
        "cadence",
        "sms",
        "text",
        "email",
        "e-mail",
        "call",
        "calls",
        "link",
        "payment",
        "plan",
        "auto-pay",
        "autopay",
        "scheduled",
        "message",
        "firm",
        "gentle",
        "standard",
        "lembrete",
        "lembretes",
        "régua",
        "regua",
        "cronograma",
        "cadência",
        "ligação",
        "parcelamento",
        "plano",
        "débito",
        "automático",
        "mensagem",
        "agendada",
        "de",
        "pagamento",
        "a",
        "an",
        "the",
        "um",
        "uma",
        "o",
    }
)
_WORDS = re.compile(r"[\w'-]+", re.U)


def is_bare_noun_question(t: str) -> bool:
    words = [w.lower() for w in _WORDS.findall(t)]
    return t.strip().endswith("?") and 0 < len(words) <= 3 and all(w in _BARE_NOUNS for w in words)


_PRICE_ONLY = frozenset({"cost", "costs", "price", "custa", "custo", "preço", "preco"})
RULE_IMPERATIVE_START = re.compile(_FD["imperative"] + "|" + _FD["polite_req"], re.I)


def _price_only_request(t: str) -> bool:
    """ "Send them a reminder, how much will it cost?": an imperative whose only rule word asks the price of the
    action itself is still a request (the draft card shows the cost); a real constraint never is."""
    if (
        not RULE_IMPERATIVE_START.search(t)
        or RULE_CONSTRAINT.search(t)
        or (RULE_TIME.search(t) and not RULE_DAY.search(t))
    ):
        return False
    words = {m.group(0).lower() for m in RULE_RULEWORD.finditer(t)}
    return bool(words) and words <= _PRICE_ONLY


def is_question_form(t: str) -> bool:
    """Interrogative surface form: a '?', a wh-/modal opening ("can you", "should we", "você pode", "pode …")."""
    return bool(
        t.strip().endswith("?")
        or RULE_YOU.search(t)
        or RULE_PT_BARE.search(t)
        or RULE_ASK.search(t)
        or RULE_WH.search(t)
    )


def has_rule_constraint(t: str) -> bool:
    return bool(RULE_Q.search(t))


def rules_act(t: str) -> str:
    """Deterministic speech-act parser from surface form (EN + pt-BR): the forms and question-guard tie-breakers.

    1. A question that names a rule constraint is a question (-> policy) before any request form, even "can you … at
       9pm?" / "você pode … no domingo?" (Q7 rule 1).
    2. "can/could/would you …", "você pode / consegue / poderia …" ask the assistant: request (-> draft).
    3. A bare PT modal without a subject ("Pode ligar para eles?") is ambiguous between "can you?" and "is it ok?":
       ask (-> preview, one click from the draft) — the safe side (Q7 rule 2b).
    """
    if _price_only_request(t):
        return "request"
    if is_question_form(t) and RULE_Q.search(t):
        return "question"
    if is_bare_noun_question(t):
        return "question"
    if RULE_YOU.search(t):
        return "question" if _COST.search(t) else "request"
    if RULE_DECIDE.search(t):
        return "ask"  # decision words with no open draft never draft (the topic head sends them to clarify)
    if RULE_PT_BARE.search(t):
        return "question" if _COST.search(t) else ("ask" if t.strip().endswith("?") else "request")
    if RULE_WANT_START.search(t) and not RULE_Q_BASE.search(t):
        return "request"  # "why don't you …", "let's …", "vamos …", "quero que você …"
    if RULE_Q_BASE.search(t) or RULE_INFO.search(t):
        return "question"
    if RULE_ASK.search(t):
        return "ask"
    if RULE_WH.search(t):
        return "question"
    if t.strip().endswith("?") and not RULE_WANT.search(t):
        return "ask"  # an imperative turned into a question ("Phone them?", "Mando o link?") proposes
    if RULE_REQ.search(t):
        return "request"
    return "ask" if t.strip().endswith("?") else "request"


# --- language -------------------------------------------------------------------------------------------------------
_PT_W = re.compile(
    r"[ãõçáéêíóúâàô]|\b(eles|elas|para|pra|pro|um|uma|que|n[aã]o|com|da|do|das|dos|de|os|as|voc[eê]|vc|"
    r"pode|podemos|devemos|posso|devo|qual|quais|quanto|como|quando|mande|manda|envie|ligue|liga|"
    r"lembrete|fatura|faturas|obrigad\w*|oi|tudo|bem|bom|boa|dia|vale|sim|valeu|hoje|amanh[aã]|eu|"
    r"a gente|agora|isso|esse|essa|mais|tem|foi|est[aá]|s[aã]o|ser|seria|ent[aã]o|talvez|tchau|hein|"
    r"depois|beleza|opa|aprovar|rejeitar|cancela|confirmo|aprovo|saldo|cobra|parcela\w*|sobre|explica|fala|mostra|"
    r"mando|ativa|oferece|reenvia|em|no|na|nos|nas|ou|algum|alguma|ontem|aberto|repasses?|taxas|"
    r"vencidas?|cad[eê]ncia|parcelamento|agendad\w*|mensage\w*|cobran\w*|divide|vamos|firme|gentil|"
    r"d[eé]bito|autom[aá]tico|liga|telefona|lembretes|pagamento|pagamentos|dias|atraso|mandar|custa|sem|"
    r"respondeu|ligar|brigado|outro|rejeito)\b",
    re.I,
)
_EN_W = re.compile(
    r"\b(the|them|they|their|to|an|is|are|what|how|can|could|should|we|you|send|call|please|do|does|"
    r"for|of|and|it|this|that|hi|hello|thanks|yes|approve|reject|cancel|hmm|show|list|which|who|why|"
    r"when|will|would|i|my|now|today|tomorrow|go|let's|let|set|turn|offer|text|ring|did|have|"
    r"has|been|was|any|our|us|be|more|again|bye|good|morning|cheers)\b",
    re.I,
)


def detect_lang(t: str) -> str:
    """Simple deterministic detector: pt-BR function words/diacritics vs English ones; ties go to English."""
    pt, en = len(_PT_W.findall(t or "")), len(_EN_W.findall(t or ""))
    return "pt" if pt > en else "en"


# --- pre-processing and form vector ---------------------------------------------------------------------------------
_WS = re.compile(r"\s+")


def prep(text: str) -> str:
    t = (text or "").replace("’", "'").strip().lower()
    t = _WS.sub(" ", t)
    return f"xxbos {t}" + (" xxq" if t.endswith("?") else "")


def form_vector(text: str, w: float) -> list[float]:
    return [1.0 * w if rx.search(text or "") else 0.0 for _, rx in FORMS]
