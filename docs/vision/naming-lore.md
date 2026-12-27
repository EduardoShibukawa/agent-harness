# Naming Lore — A Arma Escarlate

The repos and apps are named after the Brazilian fantasy series
**A Arma Escarlate** by Renata Ventura. The series has three books, and
each book maps to one repo. Each app inside a repo maps to a person,
object, or theme from that book that matches what the app does.

Why this theme: the protagonist Hugo learns magic in a hostile school,
fights an unfair establishment, and grows by making mistakes. That is
the same loop we build for agents: learn from traces, fight slop, and
grow over time. The books are about *self-correction in a broken system*
— exactly our north star.

```
escarlate (book 1)  → agent (Elixir)
chapeleira (book 2) → deterministic layer (Rust + TS)
tempo (book 3)      → data-ml (Python)
```

---

## Why each book became a repo

Each book has a central theme that matches the repo's function. We did
not pick the books at random; each one carries the *idea* the repo
exists to serve.

### Book 1 → Repo `escarlate` (agent, Elixir)

**Theme of the book:** Hugo discovers he is a wizard and learns magic to
return and protect his family. He is an anti-hero who grows by failing.
The book is about *becoming*: a boy in a hostile school, learning to act,
making mistakes, and growing.

**Why this book for this repo:** the agent repo is where the agent
learns to act. Hugo learns magic; the agent learns to code. Both start
unskilled, both grow by making mistakes, both are shaped by the traces
they leave. The books are about *self-correction in a broken system* —
the agent does the same: it learns from its own traces and gets better
over time.

### Book 2 → Repo `chapeleira` (deterministic layer, Rust + TS)

**Theme of the book:** a truculent government commission (the Comissão
Chapeleira) invades Rio to uniformize behavior and silence dissent.
The Pixies fight it with ethics, character, and rebellion. The book is
about *fighting slop* — resisting forced uniformity and mediocrity.

**Why this book for this repo:** the deterministic layer is where
quality is enforced. Guardrails block slop. Verify checks it. Hints
suggest fixes. Docs preserve knowledge. The Pixies fight the Comissão
the same way the guardrails fight the slop. The four apps are the four
Pixies, each with a distinct role in the fight.

### Book 3 → Repo `tempo` (data-ml, Python)

**Theme of the book:** "O tempo é impiedoso" (time is relentless) and
"palavras têm poder" (words have power). Hugo goes to the Amazon. Data
and words flow through time and can lift or destroy.

**Why this book for this repo:** the data pipeline processes data over
time (bronze → silver → gold). Time is the dimension of the medallion.
Words (data) have power when they are processed well. The ETL transforms
raw words into trustworthy gold, just as Hugo transforms his raw talent
into wisdom.

---

## Repo `escarlate` — Book 1: *A Arma Escarlate*

**What it does:** agent runtime and orchestration (Elixir).
**Why this book:** the first book is about Hugo learning to be a wizard
— the agent learning to act. This is where the agent lives.

### App `hugo` — self-learning agent

- **Lore:** Hugo Escarlate, the 13-year-old from Favela Santa Marta who
  discovers he is a wizard. He is impulsive, distrustful, "cabeça
  quente". He makes terrible mistakes and hurts the people he loves.
  Over three books he grows: he learns to take responsibility and to
  think of others. Renata Ventura calls him an "anti-hero" — not a
  natural hero, but someone who grows by failing.
- **Why this name:** Hugo learns from his mistakes to become a better
  wizard. The app is the self-learning agent: it learns from its own
  traces, makes mistakes, and gets better over time. The name fits the
  full trajectory — from impulsive beginner to wise wizard.
- **Link:** Hugo = the learner. The agent = the learner.

### App `grio` — orchestrator (control plane)

- **Lore:** Griô, the wise storyteller who gives Hugo advice: "Permita
  a teu humilde servo lhe dar um conselho?" He is the advisor, the one
  who sees the bigger picture and guides Hugo with wisdom. Not a
  governor, not a bureaucrat — a guide.
- **Why this name:** the orchestrator is the control plane (Workshop): it
  runs the model loop, tools, trace, state, escalation, and the
  INTENT→SPEC→TASKS→JUDGE→VERIFIER pipeline. It is the brain of the
  system. Griô guides with wisdom; the orchestrator guides the agents
  with coordination and state.
- **Link:** Griô = the wise guide. Orchestrator = the control plane that
  guides the agents.

---

## Repo `chapeleira` — Book 2: *A Comissão Chapeleira*

**What it does:** deterministic layer (Rust + TS) — verification,
guardrails, hints, docs.
**Why this book:** the second book is about a truculent government
commission that invades Rio to uniformize behavior and silence
dissent. It is a story about fighting standardization and slop with
ethics and character. The deterministic layer is where quality is
enforced — where the Pixies fight the slop.

The four apps are the **Pixies**, the rebel group that fights the
establishment (the Anjos, the Conselho, the Comissão) to improve the
school. Renata Ventura: "Os Pixies são rebeldes com causa." Each Pixie
has a distinct personality, and each matches one guardrail app.

### App `capi` — guardrails

- **Lore:** Ítalo Twice Xavier, "Capi". A "poço de bondade" (well of
  kindness), the author calls him a "unicórnio humano" and her "ideal
  de pessoa". A pacifist with a strong moral compass. He never stops
  believing in doing what is right.
- **Why this name:** Capi is the moral force — the rules that protect.
  Guardrails are the ethical boundary of the system: they block what
  is wrong and protect the codebase. Capi's force moral = the guardrail
  rule set. The objective: keep the codebase clean and ethical.
- **Link:** Capi = the moral boundary. Guardrails = the moral boundary.

### App `viny` — hints

- **Lore:** Vinícius Y-Piranga, "Viny". Radical, ufano (proud of
  Brazil), rebel. He questions the status quo and pushes the group to
  act. The author calls him "meu lado rebelde".
- **Why this name:** Viny challenges and suggests. Hints are
  deterministic suggestions that point at a problem and a fix —
  metric + value + threshold + pattern. Viny's rebellion = the
  suggestion to change. The objective: guide developers to better code.
- **Link:** Viny = the questioner. Hints = the questioning suggestion.

### App `caimana` — verify

- **Lore:** Caimana Ipanema. A blonde elf, surfer, "moleca" (tomboy).
  The author calls her "meu lado moleca". She is adaptive and flows
  like water; she is the one who comforts Hugo ("Ser bruxo não é
  pecado"). In one scene she explains how a system that trains children
  by fear of punishment self-destructs when authority disappears.
- **Why this name:** verify tests in different environments and flows
  across them. Caimana adapts and flows; verify verifies in any stack.
  The objective: prove that the code works in real conditions.
- **Link:** Caimana = adaptive/flowing. Verify = cross-environment
  verification.

### App `índio` — docs

- **Lore:** Virgílio OuroPreto, "Índio". The studious one; "conservador"
  but still in the Pixies. The author calls him "meu lado estudioso".
  He carries knowledge and tradition.
- **Why this name:** docs are the generated reference — the knowledge
  of the system. Índio keeps knowledge; docs keep the reference. Docs
  are generated views (not hand-written), like Índio preserving tradition.
  The objective: preserve and share knowledge of the codebase.
- **Link:** Índio = the keeper of knowledge. Docs = the generated
  knowledge of the codebase.

---

## Repo `tempo` — Book 3: *O Dono do Tempo*

**What it does:** data-ml (Python) — ETL, medallion, verifiers.
**Why this book:** the third book is about time and words. "O tempo é
impiedoso" (time is relentless). "Palavras têm poder" (words have
power). Data flows through time (bronze → silver → gold); words and data
have power when they are processed well.

### App `mefisto` — ETL / medallion

- **Lore:** Mefisto Brofonte, a major antagonist of the third book who
  threatens Hugo and the school. A corrupter.
- **Why this name:** ETL transforms raw data and can corrupt it if not
  done right. Mefisto corrupts; the ETL must not. The app guards the
  transformations of the medallion. The objective: transform raw data
  into trustworthy gold without corruption.
- **Link:** Mefisto = corruption. ETL = the place where corruption
  must be prevented.

### App `saci` — verifiers

- **Lore:** Saci Peteca, a mystical Amazon character in the third book.
  The Amazon is where "todos os gritos são abafados" (all cries are
  muffled).
- **Why this name:** verifiers listen to the data and check it in the
  deep forest of the pipeline — they make sure nothing is lost or
  muffled. The objective: ensure data quality and catch errors.
- **Link:** Saci = the mystical check in the deep forest. Verifiers =
  the check in the pipeline.

### App `palavras` — data / ETL core

- **Lore:** "Palavras têm poder. Elas podem reerguer uma pessoa ou
  atingi-la com a força de mil feitiços." Words have power.
- **Why this name:** data are the "words" of the system. They can lift
  a decision or destroy it. The medallion turns raw words into
  trustworthy gold. The objective: make data trustworthy and powerful.
- **Link:** Palavras = data. Data = the words that carry power.

---

## Villains and background

- **Os Anjos** — conservative students, rivals of the Pixies. They
  represent the status quo, legacy code, and the slop the Pixies fight.
- **A Comissão Chapeleira** — the government commission from book 2
  that uniformizes and silences. The slop that enforces conformity.
- **O Conselho** — the school council (the establishment, supports the
  Anjos). Not used as a repo or app name.
- **Zoroasta** — the chaotic headmistress; the unmanaged state.
- **Favela Santa Marta** — Hugo's origin; the raw, unprocessed source
  (bronze).
- **Korkovado** — the magic school hidden in Corcovado; the environment
  where the agent learns.

## Naming rules

- Repos are named after the three books: `escarlate`, `chapeleira`,
  `tempo`.
- Apps are named after people, objects, or themes from their book.
- Each app name must map to its function with a clear reason.
- When a repo holds more than one app, the repo keeps the book name and
  the apps carry the lore names (e.g. `escarlate/hugo` and
  `escarlate/grio`).
- All names are lowercase, no accents, no spaces.
