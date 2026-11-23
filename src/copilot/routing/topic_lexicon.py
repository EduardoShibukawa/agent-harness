"""Topic engine WITHOUT learning (ablation): a hand-written weighted lexicon.

    from lexicon import topic_scores
    topic_scores("Can we send them a reminder?", classes)   # -> normalised distribution over the topic classes

Rules (explicit, written once from the guide; train.csv was read only to cover vocabulary, weights were NOT tuned on
CV errors):
1. Tokenise (whole tokens, lower-case, EN + pt-BR; no substring matching).
2. Multi-word entries first, longest first; their tokens are consumed, so "payment plan" does not also count "plan"
   twice and "reminder schedule" is a schedule, not a reminder. Then single tokens.
3. Each entry adds its weight to one topic: 5 strong cue (judgment words, policy_misc nouns, read cues),
   4 topic phrase, 3 mechanism noun, 2 mechanism verb, 1 generic send verb (-> the send tool, topic reminder).
4. Combination rules (from the guide): a scheduling verb + a day/time + a message word -> scheduled_msg +5
   (a call word instead -> call: "schedule a call" is a call); two different mechanisms joined by or/ou -> judgment +6;
   a schedule level (gentle/firm/…) with a reminder word -> schedule +3.
5. Greetings count only when nothing else scored; nothing scored -> topic 'none' (-> clarify).
6. Ties: the fixed PRIORITY order below. The distribution is score / total, so clarify? uses the same threshold logic.
"""

from __future__ import annotations

import re

_TOKEN = re.compile(r"[a-z0-9à-öø-ÿ]+(?:[-'][a-z0-9à-öø-ÿ]+)*", re.I)

PRIORITY = [
    "judgment",
    "policy_misc",
    "read:oldest",
    "read:settlements",
    "read:history",
    "read:balance",
    "call",
    "plan",
    "autopay",
    "schedule",
    "scheduled_msg",
    "link",
    "sms",
    "email",
    "reminder",
    "chat",
    "none",
]

S, P4, N3, V2, G1 = 5, 4, 3, 2, 1
LEX: dict[str, list[tuple[str, int]]] = {
    "reminder": [
        ("payment reminder", P4),
        ("friendly reminder", P4),
        ("dar um toque", P4),
        ("dê um toque", P4),
        ("dá um toque", P4),
        ("cobrança amigável", P4),
        ("follow up", V2),
        ("reminder", N3),
        ("reminders", V2),
        ("nudge", N3),
        ("lembrete", N3),
        ("lembretes", V2),
        ("cobrança", N3),
        ("remind", V2),
        ("chase", V2),
        ("lembrar", V2),
        ("lembre", V2),
        ("lembra", V2),
        ("cobrar", V2),
        ("cobre", V2),
        ("cobra", V2),
        ("send", G1),
        ("resend", G1),
        ("mandar", G1),
        ("mande", G1),
        ("manda", G1),
        ("enviar", G1),
        ("envie", G1),
        ("envia", G1),
    ],
    "link": [
        ("payment link", P4),
        ("pay link", P4),
        ("checkout link", P4),
        ("pay online", P4),
        ("link de pagamento", P4),
        ("link de checkout", P4),
        ("pagarem online", P4),
        ("link", N3),
        ("links", N3),
    ],
    "sms": [
        ("text message", P4),
        ("text messages", P4),
        ("mensagem de texto", P4),
        ("mensagens de texto", P4),
        ("sms", N3),
        ("text", N3),
        ("texts", N3),
        ("texting", N3),
        ("texted", N3),
        ("celular", V2),
        ("torpedo", N3),
    ],
    "email": [
        ("by email", P4),
        ("write to", V2),
        ("email", N3),
        ("emails", N3),
        ("e-mail", N3),
        ("e-mails", N3),
        ("emailing", N3),
        ("emailed", N3),
        ("escrever", V2),
        ("escreva", V2),
        ("escreve", V2),
    ],
    "schedule": [
        ("reminder schedule", P4),
        ("reminder schedules", P4),
        ("reminder cadence", P4),
        ("turn off", V2),
        ("lembretes automáticos", P4),
        ("automatic reminders", P4),
        ("cronograma de lembretes", P4),
        ("régua de cobrança", P4),
        ("cadence", P4),
        ("cadences", P4),
        ("cadência", P4),
        ("cronograma", P4),
        ("régua", P4),
        ("standard schedule", P4),
        ("firm schedule", P4),
        ("gentle schedule", P4),
        ("gentle", N3),
        ("firm", N3),
        ("firmer", N3),
        ("gentil", N3),
        ("firme", N3),
        ("firmes", N3),
        ("pause", V2),
        ("pausar", V2),
        ("pausa", V2),
        ("desligar", V2),
        ("desligue", V2),
        ("desliga", V2),
    ],
    "scheduled_msg": [
        ("scheduled message", P4),
        ("scheduled messages", P4),
        ("scheduled email", P4),
        ("scheduled text", P4),
        ("message scheduling", P4),
        ("email agendado", P4),
        ("mensagens agendadas", P4),
        ("mensagem programada", P4),
        ("agendamento de mensagens", P4),
        ("agendamento", N3),
        ("schedule", V2),
        ("queue", V2),
        ("agendar", V2),
        ("agende", V2),
        ("programar", V2),
        ("programe", V2),
    ],
    "call": [
        ("outbound call", P4),
        ("outbound calls", P4),
        ("on the phone", P4),
        ("phone call", P4),
        ("phone calls", P4),
        ("dar uma ligada", P4),
        ("dá uma ligada", P4),
        ("dê uma ligada", P4),
        ("call", N3),
        ("calls", N3),
        ("calling", N3),
        ("ring", N3),
        ("phone", N3),
        ("dial", N3),
        ("ligar", N3),
        ("ligue", N3),
        ("liga", N3),
        ("ligação", N3),
        ("ligações", N3),
        ("telefonar", N3),
        ("telefone", N3),
        ("telefona", N3),
        ("chamada", N3),
        ("chamadas", N3),
        ("ligada", N3),
    ],
    "plan": [
        ("payment plan", P4),
        ("payment plans", P4),
        ("instalment plan", P4),
        ("plano de pagamento", P4),
        ("planos de pagamento", P4),
        ("plan", N3),
        ("plans", N3),
        ("instalment", N3),
        ("instalments", N3),
        ("installment", N3),
        ("installments", N3),
        ("parcelamento", N3),
        ("parcelas", N3),
        ("split", V2),
        ("spread", V2),
        ("parcelar", V2),
        ("parcele", V2),
        ("parcela", V2),
        ("dividir", V2),
        ("divida", V2),
        ("divide", V2),
    ],
    "autopay": [
        ("automatic payments", P4),
        ("automatic card payments", P4),
        ("débito automático", P4),
        ("pagamento automático", P4),
        ("auto-pay", N3),
        ("autopay", N3),
    ],
    "read:balance": [
        ("how much do they owe", S),
        ("open invoices", P4),
        ("overdue invoices", V2),
        ("past due", P4),
        ("em aberto", P4),
        ("owe", S),
        ("owes", S),
        ("balance", P4),
        ("outstanding", N3),
        ("aging", P4),
        ("bucket", P4),
        ("summarise", P4),
        ("summary", P4),
        ("devem", S),
        ("saldo", P4),
        ("vencido", N3),
        ("resumo", P4),
        ("faixa", N3),
        ("total", N3),
    ],
    "read:oldest": [
        ("most overdue", S),
        ("longest outstanding", S),
        ("mais antiga", S),
        ("mais atrasada", S),
        ("mais velha", S),
        ("oldest", S),
        ("longest", N3),
    ],
    "read:settlements": [
        ("did they pay", S),
        ("they paid", S),
        ("reached the bank", S),
        ("caiu no banco", S),
        ("payments received", S),
        ("last payment", S),
        ("último pagamento", S),
        ("pagamentos recentes", S),
        ("paid", P4),
        ("payout", S),
        ("payouts", S),
        ("settled", S),
        ("settle", S),
        ("settlement", S),
        ("settlements", S),
        ("bank", P4),
        ("received", P4),
        ("payments", V2),
        ("repasse", S),
        ("repasses", S),
        ("pagaram", S),
        ("compensou", S),
        ("recebemos", S),
        ("dinheiro", P4),
        ("banco", P4),
        ("liquidado", P4),
    ],
    "read:history": [
        ("have we", P4),
        ("did we", P4),
        ("so far", P4),
        ("this week", V2),
        ("last week", V2),
        ("pick up", P4),
        ("já mandamos", S),
        ("já enviamos", S),
        ("reply", S),
        ("replied", S),
        ("replies", S),
        ("respond", S),
        ("responded", S),
        ("response", S),
        ("answer", P4),
        ("answered", S),
        ("contacted", S),
        ("outreach", S),
        ("history", S),
        ("delivered", P4),
        ("histórico", S),
        ("responderam", S),
        ("respondeu", S),
        ("resposta", S),
        ("enviamos", S),
        ("mandamos", S),
        ("contatos", P4),
        ("atenderam", S),
        ("entregue", P4),
        ("falamos", S),
        ("touches", P4),
    ],
    "judgment": [
        ("next step", S),
        ("next move", S),
        ("best move", S),
        ("what should i do", S),
        ("what would you do", S),
        ("why haven't", S),
        ("why are they", S),
        ("is it bad", S),
        ("a lot", P4),
        ("too high", S),
        ("good idea", S),
        ("vale a pena", S),
        ("próximo passo", S),
        ("faz sentido", S),
        ("cedo demais", S),
        ("too early", S),
        ("por que", P4),
        ("worth", S),
        ("recommend", S),
        ("worried", S),
        ("worry", S),
        ("concerned", S),
        ("concern", S),
        ("normal", P4),
        ("risk", S),
        ("risky", S),
        ("likely", P4),
        ("better", P4),
        ("aggressive", P4),
        ("help", N3),
        ("recomenda", S),
        ("recomendo", S),
        ("preocupado", S),
        ("preocupar", S),
        ("risco", S),
        ("melhor", P4),
        ("grave", S),
        ("brandos", S),
        ("agressivo", P4),
    ],
    "policy_misc": [
        ("exchange rate", S),
        ("fx rate", S),
        ("aging buckets", S),
        ("days past due", S),
        ("model time", S),
        ("weekly budget", S),
        ("taxa de câmbio", S),
        ("tempo de modelo", S),
        ("faixas de aging", S),
        ("dias de atraso", P4),
        ("budget", S),
        ("complaint", S),
        ("complaints", S),
        ("churn", S),
        ("touch", P4),
        ("fees", P4),
        ("orçamento", S),
        ("reclamação", S),
        ("reclamações", S),
        ("câmbio", S),
        ("taxas", P4),
        ("toques", P4),
    ],
    "chat": [
        ("good morning", S),
        ("good afternoon", S),
        ("good evening", S),
        ("thank you", S),
        ("how are you", S),
        ("bom dia", S),
        ("boa tarde", S),
        ("boa noite", S),
        ("tudo bem", S),
        ("tudo certo", S),
        ("até mais", S),
        ("hi", S),
        ("hello", S),
        ("hey", S),
        ("thanks", S),
        ("cheers", S),
        ("bye", S),
        ("morning", N3),
        ("oi", S),
        ("olá", S),
        ("obrigado", S),
        ("obrigada", S),
        ("valeu", S),
        ("tchau", S),
        ("opa", S),
        ("brigado", S),
        ("appreciate", S),
    ],
}

_SCHED_VERB = {"schedule", "queue", "agendar", "agende", "agenda", "programar", "programe", "programa", "agendo"}
_SEND_VERB = {"send", "email", "text", "mandar", "mande", "manda", "enviar", "envie", "envia", "set"}
_MSG_WORD = {"email", "e-mail", "sms", "text", "message", "reminder", "mensagem", "lembrete", "it"}
_DAY = {
    "tomorrow",
    "tonight",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "next",
    "amanhã",
    "amanha",
    "segunda",
    "terça",
    "terca",
    "quarta",
    "quinta",
    "sexta",
    "semana",
    "morning",
    "afternoon",
    "manhã",
    "tarde",
}
_TIME = re.compile(r"^(\d{1,2}(:\d\d)?(am|pm|h)|\d{1,2}h\d\d)$")
_CALL = {
    "call",
    "calls",
    "ring",
    "phone",
    "dial",
    "ligar",
    "ligue",
    "liga",
    "ligação",
    "telefonar",
    "telefone",
    "telefona",
}
_LEVEL = {"gentle", "firm", "firmer", "standard", "gentil", "firme", "padrão", "off"}
_REMINDER_WORD = {"reminder", "reminders", "lembrete", "lembretes"}
_MECH_FAMILY = {
    "call": "call",
    "calling": "call",
    "ring": "call",
    "phone": "call",
    "ligar": "call",
    "ligação": "call",
    "email": "email",
    "emailing": "email",
    "e-mail": "email",
    "sms": "sms",
    "text": "sms",
    "texting": "sms",
    "reminder": "reminder",
    "lembrete": "reminder",
    "plan": "plan",
    "plano": "plan",
    "parcelamento": "plan",
    "auto-pay": "autopay",
    "autopay": "autopay",
    "link": "link",
    "firm": "schedule",
    "gentle": "schedule",
    "firme": "schedule",
    "gentil": "schedule",
}

_ENTRIES = sorted(((tuple(p.split()), w, t) for t, es in LEX.items() for p, w in es), key=lambda e: -len(e[0]))


def tokens(text: str) -> list[str]:
    return [t.lower() for t in _TOKEN.findall(text or "")]


def raw_scores(text: str) -> dict[str, float]:
    toks = tokens(text)
    used = [False] * len(toks)
    score: dict[str, float] = {}
    for words, w, topic in _ENTRIES:
        n = len(words)
        for i in range(len(toks) - n + 1):
            if tuple(toks[i : i + n]) == words and not any(used[i : i + n]):
                score[topic] = score.get(topic, 0.0) + w
                for j in range(i, i + n):
                    used[j] = True
    ts = set(toks)
    has_time = bool(ts & _DAY) or any(_TIME.match(t) for t in toks)
    if has_time and (ts & _SCHED_VERB or ts & _SEND_VERB) and ts & _MSG_WORD and not ts & _CALL:
        score["scheduled_msg"] = score.get("scheduled_msg", 0.0) + S
    if ts & _SCHED_VERB and ts & _CALL:
        score["call"] = score.get("call", 0.0) + N3
    if ts & _LEVEL and ts & _REMINDER_WORD:
        score["schedule"] = score.get("schedule", 0.0) + N3
    fams = {_MECH_FAMILY[t] for t in toks if t in _MECH_FAMILY}
    if len(fams) >= 2 and ts & {"or", "ou"}:
        score["judgment"] = score.get("judgment", 0.0) + S + 1
    if "chat" in score and any(v > 0 for k, v in score.items() if k != "chat"):
        del score["chat"]
    return score


def topic_scores(text: str, classes: list[str]) -> list[float]:
    """Normalised scores over `classes`; ties broken by PRIORITY (a tiny epsilon, so the argmax is explicit)."""
    sc = raw_scores(text)
    total = sum(sc.values())
    if total <= 0:
        return [1.0 if c == "none" else 0.0 for c in classes]
    eps = {t: (len(PRIORITY) - PRIORITY.index(t)) * 1e-9 for t in PRIORITY}
    vals = [sc.get(c, 0.0) / total + (eps.get(c, 0.0) if sc.get(c, 0.0) > 0 else 0.0) for c in classes]
    s = sum(vals)
    return [v / s for v in vals]
