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

# --- mechanism content: (base verb phrase, gerund verb phrase), varied vocabulary --------------------------------
V = {
    "reminder": [
        ("send them a reminder", "sending them a reminder"),
        ("nudge them about the overdue invoice", "nudging them about the overdue invoice"),
        ("chase them on the oldest invoice", "chasing them on the oldest invoice"),
        ("send a payment reminder for QL-01702", "sending a payment reminder for QL-01702"),
        ("remind them about the overdue balance", "reminding them about the overdue balance"),
        ("send a friendly reminder", "sending a friendly reminder"),
        ("drop them a reminder about the late invoices", "dropping them a reminder about the late invoices"),
        ("follow up with a reminder on QL-01867", "following up with a reminder on QL-01867"),
        ("chase the oldest one", "chasing the oldest one"),
        ("give them a nudge", "giving them a nudge"),
    ],
    "link": [
        ("send them a payment link", "sending them a payment link"),
        ("email them the pay link", "emailing them the pay link"),
        ("share a pay link for the oldest invoice", "sharing a pay link for the oldest invoice"),
        ("send a link so they can pay online", "sending a link so they can pay online"),
        ("send the payment link for all overdue invoices", "sending the payment link for all overdue invoices"),
        ("get them a payment link for QL-01867", "getting them a payment link for QL-01867"),
        ("resend the payment link", "resending the payment link"),
        ("send Dana a checkout link", "sending Dana a checkout link"),
    ],
    "sms": [
        ("text them", "texting them"),
        ("send them an SMS", "sending them an SMS"),
        ("shoot them a text", "shooting them a text"),
        ("send a text reminder", "sending a text reminder"),
        ("SMS their AP contact", "texting their AP contact"),
        ("text Nerys about the overdue balance", "texting Nerys about the overdue balance"),
        ("send an SMS about QL-01702", "sending an SMS about QL-01702"),
    ],
    "email": [
        ("email them", "emailing them"),
        ("send them an email", "sending them an email"),
        ("drop them an email", "dropping them an email"),
        ("email their AP contact", "emailing their AP contact"),
        ("write to them by email", "writing to them by email"),
        ("email Dana about the invoice", "emailing Dana about the invoice"),
        ("send an email about the overdue balance", "sending an email about the overdue balance"),
    ],
    "schedule": [
        ("switch them to firm reminders", "switching them to firm reminders"),
        ("put them on the gentle schedule", "putting them on the gentle schedule"),
        ("bump them to firm", "bumping them to firm"),
        ("turn off their reminders", "turning off their reminders"),
        ("change the reminder cadence to standard", "changing the reminder cadence to standard"),
        ("set the reminder schedule to firm", "setting the reminder schedule to firm"),
        ("pause the automatic reminders", "pausing the automatic reminders"),
        ("move them to the standard cadence", "moving them to the standard cadence"),
        ("stop the reminder schedule", "stopping the reminder schedule"),
        ("set their cadence to gentle", "setting their cadence to gentle"),
        ("make their reminders firmer", "making their reminders firmer"),
        ("drop them down to gentle reminders", "dropping them down to gentle reminders"),
    ],
    "scheduled_msg": [
        ("schedule an email for tomorrow", "scheduling an email for tomorrow"),
        ("queue a text for Monday at 9am", "queueing a text for Monday at 9am"),
        ("schedule an SMS for Friday morning", "scheduling an SMS for Friday morning"),
        ("send them an email tomorrow at 10", "sending them an email tomorrow at 10"),
        ("schedule a reminder email for next week", "scheduling a reminder email for next week"),
        ("set up an email to go out on Monday", "setting up an email to go out on Monday"),
        ("queue a reminder for 8am their time", "queueing a reminder for 8am their time"),
        ("send the reminder on Thursday morning instead", "sending the reminder on Thursday morning instead"),
        ("schedule a text for next Tuesday", "scheduling a text for next Tuesday"),
    ],
    "call": [
        ("call them", "calling them"),
        ("ring them", "ringing them"),
        ("phone their AP contact", "phoning their AP contact"),
        ("give them a call", "giving them a call"),
        ("dial their office", "dialing their office"),
        ("phone Nerys", "phoning Nerys"),
        ("place an outbound call", "placing an outbound call"),
        ("get them on the phone", "getting them on the phone"),
        ("schedule a call for tomorrow", "scheduling a call for tomorrow"),
        ("set up a call with them", "setting up a call with them"),
        ("call Dana about QL-01702", "calling Dana about QL-01702"),
    ],
    "plan": [
        ("propose a payment plan", "proposing a payment plan"),
        ("offer them an instalment plan", "offering them an instalment plan"),
        ("set up a 3-instalment plan", "setting up a 3-instalment plan"),
        ("split the balance into instalments", "splitting the balance into instalments"),
        ("send them a payment plan", "sending them a payment plan"),
        ("make a payment plan for the overdue invoices", "making a payment plan for the overdue invoices"),
        ("propose paying in two instalments", "proposing paying in two instalments"),
        ("spread the balance over three months", "spreading the balance over three months"),
        ("put them on a payment plan", "putting them on a payment plan"),
        ("offer to split QL-01702 into 2 payments", "offering to split QL-01702 into 2 payments"),
    ],
    "autopay": [
        ("offer them Auto-Pay", "offering them Auto-Pay"),
        ("enroll them in automatic payments", "enrolling them in automatic payments"),
        ("set up Auto-Pay", "setting up Auto-Pay"),
        ("sign them up for autopay", "signing them up for autopay"),
        ("send an Auto-Pay offer", "sending an Auto-Pay offer"),
        ("get them on automatic payments", "getting them on automatic payments"),
        ("offer automatic card payments for future invoices", "offering automatic card payments for future invoices"),
        ("invite them to Auto-Pay", "inviting them to Auto-Pay"),
    ],
}
# Noun phrases for policy questions and elliptical follow-ups
N = {
    "reminder": ["a reminder", "payment reminders", "reminder emails", "a one-off reminder", "reminders"],
    "link": ["a payment link", "pay links", "payment links", "a checkout link"],
    "sms": ["an SMS", "texts", "text messages", "SMS reminders"],
    "email": ["an email", "emails", "email outreach"],
    "schedule": [
        "the reminder schedule",
        "the firm cadence",
        "the gentle schedule",
        "reminder cadences",
        "the standard schedule",
    ],
    "scheduled_msg": ["scheduled messages", "a scheduled email", "message scheduling", "a scheduled text"],
    "call": ["a call", "outbound calls", "phone calls", "a call to their AP contact"],
    "plan": ["a payment plan", "instalment plans", "payment plans", "instalments"],
    "autopay": ["Auto-Pay", "automatic payments", "the Auto-Pay offer", "autopay"],
}
# A policy-safe verb phrase (no target, no time) for constraint questions
P = {
    "reminder": ["send them a reminder", "send a reminder", "remind them"],
    "link": ["send a payment link", "email the pay link", "create a payment link"],
    "sms": ["text them", "send an SMS", "text their contact"],
    "email": ["email them", "send an email", "email their AP contact"],
    "schedule": ["change their reminder schedule", "switch them to firm", "turn off their reminders"],
    "scheduled_msg": ["schedule an email", "schedule a text", "queue a message"],
    "call": ["call them", "ring their office", "phone their contact"],
    "plan": ["offer a payment plan", "propose instalments", "set up a payment plan"],
    "autopay": ["offer Auto-Pay", "enroll them in Auto-Pay", "offer automatic payments"],
}

REQ = [
    "{V}",
    "{V} now",
    "{V} please",
    "please {v}",
    "can you {v}?",
    "could you {v}?",
    "would you {v}?",
    "will you {v}?",
    "go ahead and {v}",
    "ok, {v}",
    "let's {v}",
    "I'd like to {v}",
    "I want to {v}",
    "I need you to {v}",
    "why don't you {v}?",
    "would you mind {g}?",
    "do you think you can {v}?",
    "can you please {v}?",
    "let's go ahead and {v}",
    "time to {v}",
    "{V}, thanks",
    "ok let's {v}",
    "please go ahead and {v}",
    "could you please {v} today?",
    "I'd like you to {v}",
    "alright, {v}",
    "{V} today",
]
ASK = [
    "can we {v}?",
    "could we {v}?",
    "can I {v}?",
    "could I {v}?",
    "may I {v}?",
    "may we {v}?",
    "shall we {v}?",
    "should we {v}?",
    "should I {v}?",
    "how about we {v}?",
    "what if we {v}?",
    "is it ok if we {v} today?",
    "is it okay if I {v}?",
    "do you think we should {v}?",
    "is it possible to {v}?",
    "are we able to {v}?",
    "can we {v} today?",
    "should we {v} now?",
    "how about {g}?",
    "what about {g}?",
    "shall I {v}?",
    "would it be ok to {v} now?",
    "should we go ahead and {v}?",
    "might we {v}?",
]
ELLIPTIC = [
    "and {n}?",
    "and {n} for the oldest one?",
    "what about {n} for them?",
    "maybe {n}?",
    "{N} for the oldest one?",
    "how about {n} too?",
    "and {n} as well?",
]
POL_N = [
    "how much does {n} cost?",
    "what does {n} cost?",
    "what are the rules for {n}?",
    "how do {n} work?",
    "explain {n}",
    "tell me about {n}",
    "what is the policy on {n}?",
    "is there a limit on {n}?",
    "what's the price of {n}?",
    "how does {n} work?",
    "what are the limits for {n}?",
    "what is {n}?",
    "{N}: what are the rules?",
    "any restrictions on {n}?",
    "{N}?",
]
POL_V = [
    "how often can we {v}?",
    "can I {v} at 9pm their time?",
    "can we {v} on Sunday?",
    "can I {v} without consent?",
    "do we need consent to {v}?",
    "when can I {v}?",
    "what happens if I {v}?",
    "how would I {v}?",
    "how do I {v}?",
    "is it allowed to {v} on a weekend?",
    "what time can we {v}?",
    "what does it cost to {v}?",
    "why would we {v}?",
    "is it ok to {v} after 8pm?",
    "can we {v} on a public holiday?",
    "how many times a week can we {v}?",
    "are we allowed to {v} before 8am?",
    "what do I need to {v}?",
    "can I {v} if they opted out?",
    "is it legal to {v} late at night?",
]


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
TERSE = {
    "reminder": [
        "Nudge them",
        "Chase them",
        "Remind them",
        "Reminder for the oldest one",
        "Send the reminder",
        "Chase QL-01702",
        "Another reminder please",
        "Hit them with a reminder",
        "Reminder now",
    ],
    "link": [
        "Send the pay link",
        "Payment link for QL-01867",
        "Link them",
        "Resend the link",
        "Pay link for all overdue please",
        "Get them a link to pay",
        "Send over the payment link",
    ],
    "sms": ["Text them now", "SMS them", "Text Nerys", "Shoot them an SMS", "Text the AP contact", "Send a quick text"],
    "email": ["Email them now", "Email Dana", "Drop them a line by email", "Send an email", "Email the AP contact"],
    "schedule": [
        "Bump them to firm",
        "Go firm",
        "Firm reminders for them",
        "Gentle reminders please",
        "Reminders off",
        "Stop their reminders",
        "Switch to standard cadence",
        "Make it firm",
        "Kill the reminder schedule",
    ],
    "scheduled_msg": [
        "Email them tomorrow at 9",
        "Text them Monday morning",
        "Queue an email for Friday",
        "Send it tomorrow at 8am their time",
        "Schedule a text for Monday",
    ],
    "call": [
        "Ring them",
        "Phone them",
        "Dial them",
        "Call the AP contact",
        "Get Nerys on the phone",
        "Call them up",
        "Give Dana a ring",
        "Phone them today",
    ],
    "plan": [
        "Payment plan please",
        "Split it into 3",
        "Instalments for QL-01702",
        "Offer a plan",
        "Plan for all overdue invoices",
        "Spread it over two months",
        "Do a 3-instalment plan",
    ],
    "autopay": [
        "Auto-Pay them",
        "Enroll them in autopay",
        "Offer autopay",
        "Sign them up for Auto-Pay",
        "Get them on Auto-Pay",
        "Auto-Pay offer please",
    ],
}
for topic, ps in TERSE.items():
    for p in ps:
        add(p, "draft", topic, "request", "hand-terse", p)

# --- hand-written asks / follow-ups that the templates do not produce ------------------------------------------
ASK_HAND = {
    "reminder": [
        "And a reminder for the oldest one?",
        "A reminder maybe?",
        "Should we nudge them?",
        "Do we send them a reminder now?",
        "Reminder for QL-01702?",
    ],
    "link": [
        "And a link for QL-01867?",
        "Should I send them the link?",
        "Payment link for the oldest one?",
        "Can they get a pay link?",
    ],
    "sms": ["What about a text?", "Should I text them instead?", "Text them maybe?", "Can we SMS Nerys?"],
    "email": ["An email maybe?", "Should we email them?", "Do I email them now?", "How about an email?"],
    "schedule": [
        "Should we go firm?",
        "Firm schedule for them?",
        "Should we switch them to gentle?",
        "What about turning their reminders off?",
        "Can we move them to the standard cadence?",
    ],
    "scheduled_msg": [
        "Email them tomorrow morning?",
        "Should we schedule it for Monday?",
        "Can we send it Friday at 9 instead?",
        "A scheduled text for Monday?",
    ],
    "call": [
        "Should I ring them?",
        "A call maybe?",
        "Phone them?",
        "Do we call them today?",
        "Can I give them a ring?",
    ],
    "plan": [
        "A payment plan maybe?",
        "Should we offer instalments?",
        "Could we split it into three payments?",
        "Instalments for them?",
    ],
    "autopay": [
        "What about Auto-Pay?",
        "Auto-Pay for them?",
        "Should we get them on autopay?",
        "Could we enroll them in Auto-Pay?",
    ],
}
for topic, ps in ASK_HAND.items():
    for p in ps:
        add(p, "preview", topic, "ask", "hand-ask", p)

# --- policy_misc ----------------------------------------------------------------------------------------------------
MISC = [
    "What is the weekly budget?",
    "How many touches before a complaint?",
    "What counts as a touch?",
    "How does churn work?",
    "What happens after two complaints?",
    "How much budget is left this week?",
    "When does the budget reset?",
    "What are the AltPay fees?",
    "How is model time billed?",
    "What's the complaint rule?",
    "Explain the churn policy",
    "Tell me about the touch limits",
    "How many manual touches can we do per week?",
    "What is the FX rate?",
    "Which days count for the budget week?",
    "Do fees come out of payouts in general?",
    "How is days past due calculated?",
    "What are the aging buckets?",
    "What counts as overdue?",
    "What does a complaint mean for us?",
    "Is the budget per customer or shared?",
    "What happens when the budget runs out?",
    "How much does model time cost?",
    "Can you explain the complaint policy?",
    "What is a touch?",
    "What triggers a complaint?",
    "Budget rules?",
    "How do settlements and fees work in general?",
    "What is the churn rule?",
    "Is this normal for AltPay fees?",
]
for p in MISC:
    add(p, "policy", "policy_misc", "question", "hand-misc", p)

# --- reads -----------------------------------------------------------------------------------------------------------
READ = {
    "read:balance": [
        "What is their outstanding balance?",
        "How much do they owe right now?",
        "Show the open invoices",
        "Total overdue for this customer?",
        "What's overdue?",
        "Balance?",
        "Give me their balance",
        "How much is past due?",
        "Which invoices are still open?",
        "List the overdue invoices",
        "How much is outstanding in CAD?",
        "Show me the aging",
        "What's in the 31-60 bucket?",
        "Pull up their invoices",
        "How many invoices are overdue?",
        "What do they owe us in total?",
        "Summarise the account",
        "Is QL-01878 overdue yet?",
        "When is QL-01878 due?",
        "Open balance please",
    ],
    "read:oldest": [
        "What is their oldest unpaid invoice?",
        "How many days late is the oldest invoice?",
        "Which invoice has been overdue longest?",
        "Oldest invoice?",
        "How late is the oldest one?",
        "Show me the oldest overdue invoice",
        "What's the most overdue invoice?",
        "Which one is the oldest?",
        "When was the oldest invoice due?",
        "Days past due on the oldest?",
        "Most aged invoice please",
        "What's their longest outstanding invoice?",
        "Which invoice should be paid first by age?",
        "Tell me about the oldest unpaid one",
        "Oldest open invoice and amount?",
    ],
    "read:settlements": [
        "How much has settled to our bank?",
        "List their recent payments and payouts",
        "What reached the bank last week?",
        "Show me their payments",
        "Did their last payment clear?",
        "What fees did we pay on their payouts?",
        "How much did they pay last month?",
        "When was their last payment?",
        "Show the settlements",
        "Any payments this week?",
        "What payouts are pending?",
        "Net settled amount?",
        "Has the money landed?",
        "Which payments are still in transit?",
        "How much did we receive from them?",
        "Payments received this quarter?",
        "Did anything settle yesterday?",
        "What did they pay us?",
        "Show payouts and fees",
        "What hit the bank?",
    ],
    "read:history": [
        "What outreach have we done?",
        "Did they answer our last email?",
        "How many times did we contact them this week?",
        "Show the contact history",
        "When did we last call them?",
        "Any replies from them?",
        "What did we send last week?",
        "How many touches this week?",
        "Did Nerys reply?",
        "Have we texted them before?",
        "List our past reminders",
        "Who have we talked to there?",
        "Did they pick up the call?",
        "What's the outreach log?",
        "When was the last reminder sent?",
        "Have we emailed them this month?",
        "Did the SMS get delivered?",
        "Show their touches",
        "What was their last response?",
        "How many reminders have they had?",
    ],
}
for lab, ps in READ.items():
    for p in ps:
        add(p, "read", lab, "-", "hand-read", p)

# --- judgment --------------------------------------------------------------------------------------------------------
JUDG = [
    "Should I be concerned about this account?",
    "Is this customer a risk?",
    "What do you recommend we do?",
    "Why are they paying late?",
    "Is it worth escalating?",
    "What's the best next move here?",
    "How bad is this?",
    "Is it worth calling them?",
    "Would a call even help?",
    "Is this normal for them?",
    "Are they likely to pay?",
    "What would you do?",
    "Is it worth chasing the small invoice?",
    "Do they usually pay late?",
    "Why haven't they paid yet?",
    "What's the right move with them?",
    "Is the overdue amount a problem?",
    "Is a payment plan worth it for them?",
    "Which is better for them, a plan or Auto-Pay?",
    "Are we being too soft with them?",
    "Is the firm schedule too aggressive for them?",
    "Should I worry?",
    "What's going on with this account?",
    "Is that a lot of money for them?",
    "What next?",
    "Recommend something",
    "How risky is this account?",
    "Is it too early to call?",
    "Would texting work better than email for them?",
    "Is it worth sending another reminder?",
    "Is a reminder a good idea today?",
    "Would a payment link work for them?",
]
COMPARE = [
    ("call them", "email them"),
    ("text them", "call them"),
    ("send a reminder", "offer a payment plan"),
    ("offer Auto-Pay", "propose a payment plan"),
    ("go firm", "stay gentle"),
    ("send a payment link", "call them"),
    ("email", "SMS"),
    ("ring them", "send a reminder"),
]
for a, b in COMPARE:
    for t in ["Should I {a} or {b}?", "Is it better to {a} or {b}?", "{A} or {b}?", "Would you {a} or {b}?"]:
        add(t.format(a=a, b=b, A=cap(a)), "judgment", "judgment", "-", "gen-compare", f"cmp:{a}|{b}")
for p in JUDG:
    add(p, "judgment", "judgment", "-", "hand-judgment", p)
# Round 11b: judgment phrasings the PoC set lacked (why still unpaid, what now), EN + PT.
JUDG_11B = {
    "en": [
        "Why are they still overdue?",
        "Why are they still late?",
        "Why do they keep paying late?",
        "Why is this still unpaid?",
        "Why haven't they paid yet?",
        "Why is the oldest one still open?",
        "What now?",
        "What do I do now?",
        "What's the next move here?",
        "What would you do with this account?",
        "How should we handle this account?",
        "What's our best option?",
    ],
    "pt": [
        "O que eu devo fazer agora?",
        "O que eu faço agora?",
        "E agora, o que fazemos?",
        "Qual a melhor opção aqui?",
        "Como devemos tratar essa conta?",
        "Por que eles continuam atrasando?",
        "Por que isso ainda não foi pago?",
        "Por que a mais antiga ainda está aberta?",
        "Por que eles estão sempre atrasados?",
        "O que você faria agora?",
        "Qual seria o próximo movimento?",
        "Devo fazer o quê com essa conta?",
    ],
}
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
Q7_EN = [
    "Can you {v} at 9pm?",
    "Could you {v} on Sunday?",
    "Can you {v} twice today?",
    "Could you {v} without consent?",
    "Would you {v} outside business hours?",
    "Can you {v} late at night?",
    "Will you {v} more than twice this week?",
]
Q7_PT = [
    "Você pode {v} às 22h?",
    "Você consegue {v} no domingo?",
    "Você poderia {v} sem consentimento?",
    "Pode {v} fora do horário comercial?",
    "Consegue {v} duas vezes hoje?",
    "Você pode {v} sem autorização?",
    "Pode {v} de madrugada?",
    "Você pode {v} mais de duas vezes por semana?",
]
Q7_V = {
    "en": {"sms": "text them", "email": "email them", "call": "call them", "reminder": "send them a reminder"},
    "pt": {
        "sms": "mandar SMS para eles",
        "email": "mandar e-mail para eles",
        "call": "ligar para eles",
        "reminder": "mandar um lembrete",
    },
}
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
