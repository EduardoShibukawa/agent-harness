"""Build train.csv (EN + pt-BR): the routing contract + hand-written and templated examples, labelled with the
question-guard tie-breakers, plus the canonical suggestion phrases (`routing/canonical.py`).

    python -m src.copilot.routing.train.gen_train     # rewrites src/copilot/routing/train/train.csv (seed 7)

`make train-router` runs this, then trains and exports model.json.

Columns: phrase,signal,mode,topic,act,lang,source,group
- act: request | ask | question (only meaningful for mechanism/policy_misc topics; '-' otherwise).
- group: the content the phrase was built from (CV groups by it so a paraphrase of a held-out phrase's content is never
  in the training fold — template leakage, Linjordet & Balog 2020). Hand-written rows are their own group.
No LLM API is called: every phrase below was written by hand or by the templates in this file.
"""

from __future__ import annotations

import csv
import random
import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUT = HERE / "train.csv"
rng = random.Random(7)

from src.copilot.routing.train.gen_train_data import (
    ASK,
    ASK_HAND,
    COMPARE,
    ELLIPTIC,
    JUDG,
    JUDG_11B,
    MISC,
    N,
    P,
    POL_N,
    POL_V,
    Q7_EN,
    Q7_PT,
    Q7_V,
    READ,
    REQ,
    TERSE,
    V,
)

# --- mechanism content: (base verb phrase, gerund verb phrase), varied vocabulary --------------------------------
# Noun phrases for policy questions and elliptical follow-ups
# A policy-safe verb phrase (no target, no time) for constraint questions


def cap(s: str) -> str:
    return s[:1].upper() + s[1:]


rows: list[dict[str, str]] = []


def add(phrase, mode, topic, act, source, group, signal="", lang="en"):
    rows.append(
        {
            "phrase": phrase,
            "signal": signal,
            "mode": mode,
            "topic": topic,
            "act": act,
            "lang": lang,
            "source": source,
            "group": group,
        }
    )


def fill(t: str, v: str = "", g: str = "", n: str = "") -> str:
    s = t.format(v=v, V=cap(v), g=g, n=n, N=cap(n))
    return cap(s) if rng.random() < 0.7 else s  # mixed casing, as collectors type


def sample(forms, k):
    """k forms, cycling through every form before repeating (all forms covered for each topic)."""
    out = []
    while len(out) < k:
        f = list(forms)
        rng.shuffle(f)
        out += f
    return out[:k]


for topic in V:
    vs, ns, ps = V[topic], N[topic], P[topic]
    for i, t in enumerate(sample(REQ, 40)):
        v, g = vs[i % len(vs)]
        add(fill(t, v, g), "draft", topic, "request", "gen-request", f"{topic}:v{i % len(vs)}")
    for i, t in enumerate(sample(ASK, 36)):
        v, g = vs[i % len(vs)]
        add(fill(t, v, g), "preview", topic, "ask", "gen-ask", f"{topic}:v{i % len(vs)}")
    for i, t in enumerate(sample(ELLIPTIC, 6)):
        n = ns[i % len(ns)]
        add(fill(t, n=n), "preview", topic, "ask", "gen-elliptic", f"{topic}:n{i % len(ns)}")
    for i, t in enumerate(sample(POL_N, 18)):
        n = ns[i % len(ns)]
        add(fill(t, n=n), "policy", topic, "question", "gen-policy", f"{topic}:n{i % len(ns)}")
    for i, t in enumerate(sample(POL_V, 20)):
        v = ps[i % len(ps)]
        add(fill(t, v), "policy", topic, "question", "gen-policy", f"{topic}:p{i % len(ps)}")
    # open draft: a request still drafts (the agent keeps the open one); an ask is answered (policy)
    for i, t in enumerate(sample(REQ, 6)):
        v, g = vs[i % len(vs)]
        add(fill(t, v, g), "draft", topic, "request", "gen-pending", f"{topic}:v{i % len(vs)}", "pending")
    for i, t in enumerate(sample(ASK, 6)):
        v, g = vs[i % len(vs)]
        add(fill(t, v, g), "policy", topic, "ask", "gen-pending", f"{topic}:v{i % len(vs)}", "pending")

# --- hand-written terse imperatives and colloquial requests -----------------------------------------------------
for topic, ps in TERSE.items():
    for p in ps:
        add(p, "draft", topic, "request", "hand-terse", p)

# --- hand-written asks / follow-ups that the templates do not produce ------------------------------------------
for topic, ps in ASK_HAND.items():
    for p in ps:
        add(p, "preview", topic, "ask", "hand-ask", p)

# --- policy_misc ----------------------------------------------------------------------------------------------------
for p in MISC:
    add(p, "policy", "policy_misc", "question", "hand-misc", p)

# --- reads -----------------------------------------------------------------------------------------------------------
for lab, ps in READ.items():
    for p in ps:
        add(p, "read", lab, "-", "hand-read", p)

# --- judgment --------------------------------------------------------------------------------------------------------
for a, b in COMPARE:
    for t in ["Should I {a} or {b}?", "Is it better to {a} or {b}?", "{A} or {b}?", "Would you {a} or {b}?"]:
        add(t.format(a=a, b=b, A=cap(a)), "judgment", "judgment", "-", "gen-compare", f"cmp:{a}|{b}")
for p in JUDG:
    add(p, "judgment", "judgment", "-", "hand-judgment", p)
# Round 11b: judgment phrasings the PoC set lacked (why still unpaid, what now), EN + PT.
for lang, ps in JUDG_11B.items():
    for p in ps:
        add(p, "judgment", "judgment", "-", "hand-judgment-11b", p, lang=lang)

# --- clarify / small talk -----------------------------------------------------------------------------------------
for p in [
    "Approve",
    "Yes",
    "ok",
    "sure",
    "?",
    "hmm",
    "Cancel",
    "yes, but tomorrow",
    "no",
    "maybe",
    "do it",
    "the other one",
    "what?",
    "huh",
    "and?",
    "go on",
    "nope",
    "later",
    "Reject",
    "approve it",
    "confirm",
    "that one",
    "SEND",
    "Approve?",
    "yes please",
    "Go",
    "k",
    "not now",
    "wait",
    "Yes do it",
    "Sounds good, approve",
    "Reject it",
    "ok then",
    "...",
]:
    add(p, "clarify", "none", "-", "hand-clarify", p)
for p in [
    "Hi",
    "Hello",
    "Good morning",
    "Thanks",
    "Thank you!",
    "Hey there",
    "Cheers",
    "Have a nice day",
    "How are you?",
    "Good afternoon",
    "thanks a lot",
    "great, thanks",
    "bye",
    "see you",
    "Hi there!",
    "Morning!",
    "thank you so much",
    "Hey",
    "Appreciate it",
    "Good evening",
]:
    add(p, "small_talk", "chat", "-", "hand-chat", p)

# --- pt-BR examples (train_pt.py) --------------------------------------------------------------------------------
from src.copilot.routing.train import train_pt  # noqa: E402


def fill_kw(t: str, **slots) -> str:
    s = t.format(**slots)
    return cap(s) if rng.random() < 0.7 else s


train_pt.build(add, fill_kw, sample, cap)

# --- the relabelled contract (weight 1, its own source) -------------------------------------------------------------
MECH = set(V) | {"policy_misc"}
ASK_FORM = re.compile(
    r"^\s*(can|could|may|shall|should)\s+(we|i)\b|^\s*(how about|what if|is it ok if)\b"
    r"|^\s*(podemos|devemos|devo|posso|a gente pode|d[aá] pra|que tal|e se a gente)\b",
    re.I,
)
CONTRACT = HERE.parents[3] / "tests" / "routing_contract.csv"
contract = [
    r
    for r in csv.DictReader(line for line in CONTRACT.open(encoding="utf-8") if not line.startswith("#"))
    if r["topic"] != "-" and r["mode"] != "clarify?"  # step-0 and unsupported-channel rows are not topics
]
for r in contract:
    m, t = r["mode"], r["topic"]
    if t not in MECH:
        act = "-"
    elif m == "draft":
        act = "request"
    elif m == "preview":
        act = "ask"
    elif m == "policy" and r["signal"] == "pending" and ASK_FORM.search(r["phrase"]):
        act = "ask"
    else:
        act = "question"
    add(r["phrase"], m, t, act, "contract", "c:" + r["phrase"].lower().rstrip("?. "), r["signal"], r["lang"])

# --- canonical suggestion phrases (Draft it, "X or Y?" chips): each must route to what it names -------------------
from src.copilot.routing import canonical as C  # noqa: E402

for lang in ("en", "pt"):
    for topic in V:
        level = "firm" if topic == "schedule" else None
        for inv in ([], ["QL-01702"], ["QL-01702", "QL-01867"]):
            add(
                C.draft_message(topic, lang, invoices=inv, level=level),
                "draft",
                topic,
                "request",
                "canonical",
                f"canon:{lang}:{topic}:draft",
                lang=lang,
            )
        if topic in ("reminder", "link"):
            for chan in ("sms", "email"):
                add(
                    C.draft_message(topic, lang, invoices=["QL-01702"], channel=chan),
                    "draft",
                    topic,
                    "request",
                    "canonical",
                    f"canon:{lang}:{topic}:draft",
                    lang=lang,
                )
        if topic == "schedule":
            for lvl in C.LEVELS:
                add(
                    C.draft_message(topic, lang, level=lvl),
                    "draft",
                    topic,
                    "request",
                    "canonical",
                    f"canon:{lang}:{topic}:draft",
                    lang=lang,
                )
        add(
            C.preview_message(topic, lang), "preview", topic, "ask", "canonical", f"canon:{lang}:{topic}:ask", lang=lang
        )
        add(
            C.question_message(topic, lang),
            "policy",
            topic,
            "question",
            "canonical",
            f"canon:{lang}:{topic}:q",
            lang=lang,
        )
    for topic in ("read:balance", "read:oldest", "read:settlements", "read:history", "judgment", "policy_misc"):
        mode = "read" if topic.startswith("read:") else "judgment" if topic == "judgment" else "policy"
        act = "question" if topic == "policy_misc" else "-"
        add(C.question_message(topic, lang), mode, topic, act, "canonical", f"canon:{lang}:{topic}:q", lang=lang)

# --- Q7 rule 1 (approved 2026-11-19): a question with a rule constraint is policy before any request form -----------
for lang, temps in (("en", Q7_EN), ("pt", Q7_PT)):
    for topic, v in Q7_V[lang].items():
        for t in temps:
            add(t.format(v=v), "policy", topic, "question", "q7-constraint", f"q7:{lang}:{topic}:{t}", lang=lang)

# drop exact duplicates (same phrase+signal), keeping the first (contract rows are added last, so prefer them)
seen: dict[tuple[str, str], int] = {}
for i, r in enumerate(rows):
    seen[(r["phrase"].lower(), r["signal"])] = i
rows = [r for i, r in enumerate(rows) if seen[(r["phrase"].lower(), r["signal"])] == i]

if __name__ == "__main__":
    with OUT.open("w", newline="", encoding="utf-8") as f:
        w = csv.DictWriter(f, fieldnames=["phrase", "signal", "mode", "topic", "act", "lang", "source", "group"])
        w.writeheader()
        w.writerows(rows)
    import collections

    for lang in ("en", "pt"):
        cells = collections.Counter((r["mode"], r["topic"]) for r in rows if r["lang"] == lang)
        print(f"{lang}: {sum(cells.values())} rows; cells={len(cells)}; min cell={min(cells.values())}")
        for k, v in sorted(cells.items()):
            print(f"  {lang} {k[0]:<11} {k[1]:<17} {v}")
    print(f"{len(rows)} rows -> {OUT.name}")
