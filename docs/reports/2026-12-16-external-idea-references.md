---
type: Report
title: External Idea References — Agent Harnesses, Docs, Memory and Orchestration
date: 2026-12-16
status: reference
related:
  - docs/INDEX.md
  - docs/reports/2026-12-01-atlas-idea-map.md
  - docs/specs/SPEC-H41-atlas-evaluation.md
---

# External idea references

Read-only survey of six repositories suggested by the owner on 2026-12-16. Sources are
the public README and GitHub pages; nothing was cloned, installed or benchmarked. No
adoption decision is made here — the goal is to keep the sources citable before any spec.

## 1. AIGNE DocSmith

- **Source:** <https://github.com/AIGNE-io/aigne-doc-smith> — Elastic-2.0, Node.js/ESM,
  built on the AIGNE framework, v0.9.11 at the time of reading.
- **What it does:** AI documentation generator. It analyses the workspace, infers target
  audience, use case and doc focus, shows a planned document tree, and only generates
  after the user confirms the structure. Supports multi-language docs, image generation,
  publishing and an independent docs workspace with multiple sources.
- **Mechanism worth noting:** intent confirmation plus structure confirmation before any
  content is written; documents live under `.aigne/doc-smith/` (intent, planning, docs,
  cache).
- **Relation to hkit:** docs and spec sprawl are gated by invariant 4 and
  `CONVENTIONS.md`. The confirm-before-write flow could model a future `hkit docs` skill
  or a doc-drift gate, but the generator itself is a companion tool, not a core module.

## 2. Strands Agents

- **Source:** <https://github.com/strands-agents> — main repo
  <https://github.com/strands-agents/harness-sdk> (formerly `sdk-python`), Apache-2.0,
  Python 3.10+ and TypeScript.
- **What it does:** model-agnostic agent harness and SDK. One SDK covers the agent loop,
  lifecycle controls (turn limits, token budgets, cancellation, stop reasons), hooks that
  can log/validate/redirect every step, tools, MCP, structured output, multi-agent
  patterns, memory, sessions, model providers and `create_harness()` defaults.
- **Org repos:** `box` (Rust sandbox with OS isolation, default-deny policies, credential
  injection), `shell` (shell access without host keys), `stash` (stateful filesystem
  workspace that keeps large results out of the context window), `evals` (evaluation
  framework), `tools`, `samples`.
- **Relation to hkit:** direct overlap with `context_budget`, `loop_guard`, hooks,
  fixtures/judge evals and the Bronze jail. `box`, `shell` and `stash` are the closest
  ideas to hkit's sandbox and context-economy surfaces. Their lifecycle/hook model is a
  useful comparison point for the hook contract.

## 3. Microsoft FreeHand

- **Source:** <https://github.com/microsoft/FreeHand> — MIT, Python, adapted from
  [pi](https://github.com/badlogic/pi-mono); part of the AgentOpt series.
- **What it does:** minimal agent harness that follows the "Bitter Lesson": one `bash`
  tool, a ~200-word runtime description, model-managed context, and a meter showing
  context size, tokens, cost and elapsed time after each turn. Optional auto-compaction
  is off by default. No sandbox and no approval prompt.
- **Claimed result:** on five benchmarks with three frontier model families, it scored
  highest and cost least versus Codex, Claude Code, Gemini CLI, OpenCode, Pi and DeepSeek
  Harness; with weaker models, traditional harnesses scored higher.
- **Relation to hkit:** a useful counterweight to preset-heavy gates. hkit already has
  feature toggles/shadow mode (SPEC-H38), so a minimal profile is testable rather than a
  rewrite. The per-turn meter (context/cost/time) is a small hint idea; freehand's lack
  of sandbox contrasts with hkit's fail-closed Bronze jail.

## 4. VectifyAI PageIndex

- **Source:** <https://github.com/vectifyai/pageindex> — MIT, Python.
- **What it does:** vectorless, reasoning-based RAG. Builds a hierarchical tree index of
  a document and lets an LLM reason through the tree instead of using embeddings or
  chunk similarity. Returns page-level citations; local mode for text PDFs, cloud mode
  for scanned/multimodal documents with page and box citations.
- **Mechanism worth noting:** index structure is extracted from the document layout
  without an LLM; the index model only summarizes/refines nodes; the chat model walks
  the tree. No vector DB.
- **Relation to hkit:** could inform a offline-friendly tree index for `docs/` or
  `skills/` retrieval (SPEC-H31 symbol map and `hkit intel` are nearby), but local
  retrieval still calls an LLM. hkit's core is Sans-IO and hook-time network is off, so
  this is a companion or offline-index experiment, not a core dependency.

## 5. Microsoft AI Agents for Beginners

- **Source:** <https://github.com/microsoft/ai-agents-for-beginners> — MIT, 18 lessons.
- **What it covers:** intro to agents; agentic frameworks; design patterns; tool use;
  agentic RAG; trustworthy agents; planning; multi-agent; metacognition; production;
  agentic protocols (MCP, A2A, NLWeb); context engineering; agent memory; Microsoft Agent
  Framework; browser/computer-use agents; deploying scalable agents; local agents;
  securing agents.
- **Relation to hkit:** conceptual checklist rather than code to port. Lessons on
  context engineering, memory, metacognition, protocols and securing agents map to
  existing hkit groups; useful as a teaching/reference index for future specs.

## 6. Trail Code

- **Source:** <https://github.com/trailhq/Trail-Code> — MIT, Node/TypeScript, formerly
  `graft`.
- **What it does:** self-learning context layer for coding agents. Part 1 (`graft` map)
  parses the repo with tree-sitter into a symbol/call graph (24 languages, optional
  compiler-grade LSP edges), refreshes on uncommitted edits, and feeds matching files and
  blast radius to the agent through hooks/MCP. Part 2 (`learnings`) saves decisions from
  conversations into personal `~/.trail/` or committed `.trail/`, and `trail check`
  flags a change that goes against a recorded decision before the PR.
- **Mechanism worth noting:** zero-key deterministic structural graph; `--deep` LLM
  summaries are optional; markdown nodes with typed wikilinks; six MCP tools
  (`trail_find_code`, `trail_file_api`, `trail_trace_calls`, `trail_find_all`,
  `trail_repo_map`, `trail_check_freshness`).
- **Relation to hkit:** strong overlap with SPEC-H31 symbol map, SPEC-H49 edit-miss
  hints, `hkit reflect`, and the skills/progressive-MCP work (ADR-H06). Tree-sitter is
  CLI-only in hkit (core stays Sans-IO). Candidate ideas: blast-radius hints after an
  edit, learnings with `always-follow` guards, and a pre-PR decision check.

## 7. Mini orchestrator in llm-homelab (pi + OpenCode)

Owner asked about the orchestrator created in the `llm-homelab` session. Code lives in
`docs/tasks/_runner/` in that repo (outside this repo):

- `worker.sh` picks Pi or OpenCode per `ENGINE`, runs one slice through `runpi.sh` or
  `runoc.sh`, and applies model health checks/fallbacks.
- `runoc.sh` runs OpenCode in JSON mode with a heartbeat watchdog: no events for
  `IDLE` seconds kills the session.
- `judge.sh` picks a judge from a different model family than the worker.
- `autopilot.sh` runs a deterministic worker+judge loop per slice and stops with
  `AUTOPILOT HALT`; `chain_v1.sh` chains slices with retries.
- `coord.sh` is a cheap LLM coordinator loop; the handoff note records that it failed
  and that coordination should stay in scripts.
- Traps recorded there: anchored status signals (`^<date> <time> <F> PASS$`), GPU
  contention creating false regressions, atomic `mv` when replacing a running script,
  and A/B on identical code before changing thresholds.

**Relation to hkit:** patterns worth borrowing: judge from a different family, idle
watchdog with heartbeat, deterministic stop conditions with structured halt reasons, and
script-based coordination with LLM only for decisions. hkit's judge cascade (SPEC-H01)
and orchestration skills are the closest surfaces.

## 8. AI Engineer talks (curated from ai.engineer/talks, 2026-12-16)

The site is a searchable atlas of 1,570 talks. Relevant topic filters:
[harness engineering](https://ai.engineer/topics/harness-engineering) (92),
[agent orchestration](https://ai.engineer/topics/agent-orchestration) (58),
[agent memory](https://ai.engineer/topics/agent-memory) (82),
[spec-driven development](https://ai.engineer/topics/spec-driven-development) (8).

Harness:
- [What if the harness mattered more than the model?](https://ai.engineer/talks/2e9ANoOEn28-what-if-harness-mattered-more-than-model) — Aditya Bhargava, Etsy
- [Your Agent Didn't Fail. Your Harness Did.](https://ai.engineer/talks/BInpv7lGp1o-your-agent-didnt-fail-your-harness-did) — Vinoth Govindarajan
- [I deleted 90% of my harness (And It Got Better)](https://ai.engineer/talks/AnUH-wLTizU-i-deleted-90-my-harness-it-got) — Philipp Schmid, Google DeepMind
- [Build a Coding Agent Harness From an Empty Loop](https://ai.engineer/talks/hUCn9ZnXujQ-build-coding-agent-harness-from-empty-loop) — Tejas Kumar, IBM
- [Build Your Own Agent Harness with eve and Vercel](https://ai.engineer/talks/8ySD9XA19_Y-build-your-own-agent-harness-eve-vercel) — Owen Kephart, Vercel
- [Codex, Behind the Harness](https://ai.engineer/talks/shRR1e2HXMk-codex-behind-harness) — Dominik Kundel
- [Building on the Codex Harness](https://ai.engineer/talks/9WiBJRO84yY-building-on-codex-harness) — Dominik Kundel, OpenAI
- [Is the Agent Harness Dead?](https://ai.engineer/talks/7Y4sbZgBdnc-is-agent-harness-dead) — Jediah Katz, SpaceXAI
- [Harness Engineering: Building the Production Cage for Powerful Domain Agents](https://ai.engineer/talks/gxVZ_1tuuq4-harness-engineering-building-production-cage) — Mike Chambers, AWS
- [The 6 Pillars of an Agentic Harness for Production](https://ai.engineer/talks/eXA2tjRZIbY-6-pillars-agentic-harness-production) — Varun Krovvidi, Resolve AI
- [Get Out of the Model's Way](https://ai.engineer/talks/buHC7bQE1X4-get-out-models-way) — Kevin Hou, Google DeepMind
- [The Sweet Side of the Bitter Lesson](https://ai.engineer/talks/xRJMiaUoD_8-sweet-side-bitter-lesson) — Thariq Shihipar
- [Building pi in a World of Slop](https://ai.engineer/talks/RjfbvDXpFls-pi-coding-agent) — Mario Zechner

Orchestration, process and ADLC/SDLC:
- [Why Software Factories Fail](https://ai.engineer/talks/Ib5GBkD555M-why-software-factories-fail) — Dex Horthy
- [The SDLC You Build Yourself](https://ai.engineer/talks/ojJXgXLUQFc-sdlc-you-build-yourself) — Andy Wong, Andrei Bocan, Shane Wolf, Atlassian
- [Software Engineering Is Becoming Factory Engineering](https://ai.engineer/talks/tUPPVhBBcoM-software-engineering-is-becoming-factory) — Zach Lloyd, Warp
- [Stop Telling Agents How](https://ai.engineer/talks/7T-gldvgfpo-stop-telling-agents) — OpenProse
- [Building Multi-agent Systems with Finite State Machines](https://ai.engineer/talks/OD13PiXw60o-building-multi-agent-systems-finite-state-machines) — Adam Terlson
- [Decoupling the Brain from the Hands: Claude Managed Agents](https://ai.engineer/talks/Uv0nAf_7tyU-decoupling-brain-from-hands-claude-managed-agents) — Anthropic
- [Why One AI Agent Isn't Enough (And How to Run 1,000)](https://ai.engineer/talks/kiClTcJUnhc-why-one-ai-agent-isnt-enough-run) — CJ Avilla, Harrison Stall, Anthropic
- [The Human Is an Async API](https://ai.engineer/talks/jc3kbZkuHTo-human-is-async-api) — Melanie Warrick, Temporal
- [How to Build Quality Gates into Agentic Coding Workflows](https://ai.engineer/talks/-AKPRSYccJc-build-quality-gates-into-agentic-coding-workflows) — Nnenna Ndukwe, Qodo
- [AI Writes More PRs. Who Validates Them?](https://ai.engineer/talks/uuwDWRbxoYo-ai-writes-more-prs-who-validates-them) — Ali-Reza Adl-Tabatabai, Sonar
- [Generation Is Cheap, Review Is Expensive](https://ai.engineer/talks/6qkzlT962es-generation-is-cheap-review-is-expensive-stop) — Gabriel Martinez, G2i
- [Our Agents Shipped 6,000 PRs. Now They Build Features](https://ai.engineer/talks/bQp756z71R0-our-agents-shipped-6-000-prs-now) — Alex Lebedev, PostHog
- [Stop Prompting, Start Delegating](https://ai.engineer/talks/OU0iA4Xo3Xw-stop-prompting-start-delegating) — Factory
- [Earning Autonomy: From Missions to Workstreams](https://ai.engineer/talks/PEkRWqhBbl4-earning-autonomy-from-missions-workstreams) — Luke Alvoeiro, Factory
- [One Day, $1,000 in Tokens: An AI War Room for Legacy Code](https://ai.engineer/talks/DouK81O8R3o-one-day-1-000-in-tokens-ai) — Ford Prior, GEICO
- [Building a Safe Software Factory](https://ai.engineer/talks/c3Zw3I_aowU-building-safe-software-factory) — Andrew Finch, Sonar

Memory, context and knowledge:
- [LLM Knowledge Bases: a practical guide](https://ai.engineer/talks/I3bpdgFJCUY-llm-knowledge-bases-practical-guide)
- [Stop Using RAG as Memory](https://ai.engineer/talks/T5IMo5ntyhA-stop-using-rag-as-memory) — Daniel Chalef
- [Architecting Agent Memory: Principles, Patterns, and Best Practices](https://ai.engineer/talks/W2HVdB4Jbjs-architecting-agent-memory-principles-patterns-best) — Richmond Alake
- [Giving AI Agents Memory That Learns](https://ai.engineer/talks/KGFyOtl5ktI-giving-ai-agents-memory-that-learns) — Jake Broekhuizen, LangChain
- [Why your agents need decision traces, not just documents](https://ai.engineer/talks/B9h9ovW5H9U-why-your-agents-need-decision-traces-not) — Zach Blumenfeld, Neo4j
- [Turning Agent Memory Into Skills That Work](https://ai.engineer/talks/XPj3mIKEtI4-turning-agent-memory-into-skills-that-work) — Will Lyon, Neo4j
- [Memory Harnesses for Long-Running Research Agents](https://ai.engineer/talks/R3-anFK1YM8-memory-harnesses-long-running-research-agents) — Stefania Druga
- [Improving Agents is a Data Mining Problem](https://ai.engineer/talks/CvRngaQZQ3Y-improving-agents-is-data-mining-problem)
- [Why Bigger Context Windows Won't Save Your Agent](https://ai.engineer/talks/DrfyORO8RqA-why-bigger-context-windows-wont-save) — Elizabeth Fuentes Leone, AWS

Specs, evals and verification:
- [The New Code](https://ai.engineer/talks/8rABwKRsec4-specifications-are-the-new-code) — Sean Grove
- [Evals Are Broken, Use Them Anyway](https://ai.engineer/talks/QuuIywMG4s8-evals-are-broken-use-them-anyway) — Ara Khan
- [Your Code Has Bugs. Lean4 Has Proofs: Formal Verification for Engineers](https://ai.engineer/talks/lRa9sPaMyy4-your-code-has-bugs-lean4-has-proofs) — Varun Pant, AWS
- [Sandboxes Aren't Optional: 4 Ways to Isolate Coding Agents](https://ai.engineer/talks/iH_wV8BbS24-sandboxes-arent-optional-4-ways-isolate-coding) — Robert Brennan, OpenHands
- [Why AI Agents Should Have Their Own Sandbox](https://ai.engineer/talks/oWTEiYpxl80-why-ai-agents-should-have-their-own) — Philipp Schmid, Google DeepMind

## 9. Reading notes (AI Engineer `.md` transcripts, 2026-12-16)

Append `.md` to a talk URL for the write-up, slides and timestamped transcript (guide:
<https://ai.engineer/data.md>). Four talks read in full:

- **[I deleted 90% of my harness](https://ai.engineer/talks/AnUH-wLTizU-i-deleted-90-my-harness-it-got.md)** (Philipp Schmid, Google DeepMind): four harnesses over ~350 tasks scored 69.4–74.9%, but Bash-only cost about half per task. Background processes, subagents and file-based plan/memory fall out of a shell. Retest tools and rules each model generation; track tokens per solved task, not only score.
- **[Harness Engineering](https://ai.engineer/talks/am_oeAoUhew-harness-engineering.md)** (Ryan Lopopolo, OpenAI): harness engineering is turning tacit quality expectations into durable guardrails (docs, ADRs, lint, structural tests, reviewer agents), delivering context just in time, and treating the LLM as a fuzzy compiler. Recurring review feedback becomes a permanent check; plans that govern execution are reviewed artifacts.
- **[Why Software Factories Fail](https://ai.engineer/talks/Ib5GBkD555M-why-software-factories-fail.md)** (Dex Horthy): a harness cannot replace a missing training objective. Tests reward passing behavior, not maintainability. Agree on design (types, signatures, call graphs) before implementation; human review remains the bottleneck.
- **[The SDLC You Build Yourself](https://ai.engineer/talks/ojJXgXLUQFc-sdlc-you-build-yourself.md)** (Atlassian): work management (tickets), context engine, coding agents, review and automation around the code. Agent choice and triggering are separate. Prose standards are not deterministic CI; autonomous work needs separate controls for spend and review capacity.

Implication for the layer split: harness owns deterministic checks and context delivery;
agents own execution and orchestration; ADLC/SDLC owns intent, evidence, review rules and
lifecycle decisions. Keep the boundary: a harness check must stay deterministic and
reproducible, while agent/orchestration policy stays outside the harness.

Second batch (memory, skills and specs):

- **[Stop Using RAG as Memory](https://ai.engineer/talks/T5IMo5ntyhA-stop-using-rag-as-memory.md)** (Daniel Chalef, Zep): semantic similarity is not business relevance. Memory needs a domain model with typed entities and type-filtered retrieval; a broad vector search associates a pet's name with favorite music.
- **[Why your agents need decision traces, not just documents](https://ai.engineer/talks/B9h9ovW5H9U-why-your-agents-need-decision-traces-not.md)** (Zach Blumenfeld, Neo4j): a knowledge base tells what is true; a context graph (entities, events/decisions, policies/reasoning) tells what to do and why. Precedents need semantic plus structural search.
- **[Turning Agent Memory Into Skills That Work](https://ai.engineer/talks/XPj3mIKEtI4-turning-agent-memory-into-skills-that-work.md)** (Will Lyon, Neo4j): memory tells what happened, skills tell what to do. Distillation runs mostly deterministic steps, with an LLM only for wording; skills are typed step graphs with grounding, coverage, coherence, review/versioning and drift detection against their source memory.
- **[The New Code](https://ai.engineer/talks/8rABwKRsec4-specifications-are-the-new-code.md)** (Sean Grove, OpenAI): code is a lossy projection of intent. The specification is the durable source and can have interfaces, consistency checks and clause-linked examples that act as tests.

Implication: the ADLC layer looks more like a typed record layer (spec, evidence,
decision traces, distilled skills with provenance and review) than a document folder.
The harness injects context and runs deterministic checks; the orchestrator chooses
what to run; the ADLC records why and whether it worked.
