---
kind: intent
id: AH-I011
title: "AI Engineer knowledge radar: a weekly, measured digest for both repos, synced to Gemini Notebook (formerly NotebookLM)"
state: open            # open | aligning | active | done | dropped
priority: 4            # below M2b, the dogfood and the executor INTENTs; uses no GPU
requested_at: 2026-12-22
source: "owner request of 2026-12-22 in the chat (title 'AI Engineer Daily Knowledge Radar & NotebookLM Sync', plus the ai.engineer data and MCP guide he pasted), relayed by the coordinator; evaluated and narrowed by Claude for the owner to confirm"
milestones:
  - id: R1
    title: "Collector and digest, no owner setup, measured for usefulness"
    specs: [AH-I011-S01]
  - id: R2
    title: "Sync to Gemini Notebook through its official API"
    specs: [AH-I011-S02]
  - id: R3
    title: "Local Qwen4 does the scoring (only through AH-I008)"
    specs: [AH-I011-S03]
updated: 2026-12-22
---

# AH-I011 — AI Engineer knowledge radar

> Read with [`docs/intent.md`](../../docs/intent.md) (direction, merge rule, `pause`, secrets
> rule), [`intents/README.md`](../README.md) and [`intents/EXECUTOR.md`](../EXECUTOR.md).
> **Draft for the owner.** The owner asked for this INTENT and also asked that it be judged
> on whether it makes sense, not taken as given. The verdict and the narrowing are below.
> Shared with `llm-homelab`: one INTENT here covers both repos (decision D1).

## Goal

In the owner's words (2026-12-22): "AI Engineer Daily Knowledge Radar & NotebookLM Sync",
and "e temos um MCP do ai engineer".

As narrowed here: once a week, the owner gets a short digest of new talks, posts and releases
that bear on the work in agent-harness (agent harness, coding agents, evals, review, context
engineering) and llm-homelab (local inference, Metal kernels, MoE, KV cache, Qwen, serving
coding agents), each item with its source link and one line on why it matters to which repo.
The same digest lands in a Gemini Notebook he can question and turn into audio. The radar
stays only if, after four weeks, the owner finds it useful (Done when, last item).

## Verdict (Claude, 2026-12-22)

**Worth doing, but smaller than the title, and not daily.** Reasons, each marked
*verified* (read at the source on 2026-12-22) or *inferred*:

1. **The AI Engineer corpus is a conference talk archive, not a news feed.** *Verified:* the
   status endpoint reports 1,569 talks and 276,598 transcript segments; the corpus was last
   published on 2026-12-21 (`publishedAt`), with `sourceUpdatedAt: null`. The documented talk
   records carry `eventYear` and versions but no per-talk publish date, and `search` has no
   "since" filter. *Inferred:* new talks arrive in bursts after each conference, so a daily
   run over this source alone would report nothing on most days.
2. **"NotebookLM" is now Gemini Notebook, and it has an official API, in preview.**
   *Verified:* renamed on 2026-07-16 (Google Workspace Updates). The Gemini Notebook API
   (`notebook.googleapis.com/v1`) is a Public Preview, free during the preview, for
   **personal Google accounts only** (Workspace accounts get `WORKSPACE_ACCOUNT_NOT_SUPPORTED`),
   with **user OAuth only** (no API keys; service accounts not documented), scopes
   `auth/notebook` and `auth/notebook.readonly`. Limits: 20 `CreateSource` per minute per
   user; 500,000 words or 1 MB inline text per source; **50 sources per notebook on the free
   tier** (100 Plus, 300 Pro, 600 Ultra). The account must have opened Gemini Notebook once.
   So a headless sync needs a long-lived user OAuth credential stored as a repo secret,
   which is the owner's login and the owner's call (Q3).
3. **A separate NotebookLM Enterprise API exists** (Gemini Enterprise, Discovery Engine
   `v1alpha`, Preview, Google Cloud project and subscription). *Verified* that it exists;
   it is the wrong fit for a personal setup and is not proposed.
4. **Fit with current priorities is low but it competes for nothing.** Neither repo's intent
   lists a radar; llm-homelab's M2b is priority 1 and the Mac runner runs one job at a time.
   The radar runs on a GitHub-hosted Linux runner, uses no GPU and no Mac runner, so it can
   go at priority 4 without slowing anything. *Inferred:* its value is in filtering, so the
   usefulness measure in Done when is what decides whether it stays.
5. **The AI Engineer MCP also has write tools.** *Verified from the owner's pasted guide:*
   besides `search`, `fetch`, `list_conferences` and `get_schedule` it exposes
   `code_2027_get_application`, `code_2027_validate_application` and
   `code_2027_submit_application`. The radar must call only the four read tools (Constraints).
6. **Not verified:** `tools/list` and the `aie://data/catalog` resource were not called live;
   this cloud session's network blocks `ai.engineer` (HTTP 403 at the proxy). The tool list
   above comes from the owner's paste. S01's first task calls them for real from the runner.

## For whom

The owner, who wants to keep up with AI engineering without reading everything; the sessions
that write SPECs in both repos, which can cite a talk or post found by the radar instead of
re-searching.

## Context

- **AI Engineer data** (the owner's paste and `https://ai.engineer/llms.txt`): remote MCP
  at `https://ai.engineer/mcp`, Streamable HTTP, no API key; a status endpoint at
  `https://ai.engineer/api/data/status` (also inside the `aie://data/catalog` resource) with
  `corpusVersion`, `publishedAt` and counts; any talk page as Markdown by adding `.md` or
  sending `Accept: text/markdown`; per-edition `sessions.json`, `speakers.json` and
  `calendar.ics`. No RSS or Atom feed is listed. Filter-only `search` returns a complete,
  paginated inventory (`nextOffset`, `contentVersion`); a text query returns a ranked
  selection, not an inventory. The guide asks clients to cite the returned URLs and copy
  transcript citations verbatim.
- **Change detection** follows from the above: compare `corpusVersion` with the last run;
  only when it changes, list talks with filter-only `search` per edition and diff the talk
  ids against the stored set. Relevance search (`search` with a query per topic) ranks the
  new ids.
- **Other sources** (*inferred* useful, none checked yet; S01 starts with at most five and
  the owner picks, Q4): Latent Space (the podcast tied to AI Engineer), Simon Willison's
  blog, GitHub releases of the tools both repos use (Claude Code, Codex, OpenCode, pi,
  llama.cpp, MLX, the Qwen repos), arXiv listings for cs.CL and cs.LG filtered by topic.
- **Models:** scoring and the one-line summaries run on NVIDIA's hosted API, as the workshop
  live test does today ([`workshop-live.yml`](../../.github/workflows/workshop-live.yml)),
  not OpenAI. The local Qwen4 model comes in only through
  [AH-I008](https://github.com/EduardoShibukawa/agent-harness/pull/90) (draft) and its entry gate.
- **Runners:** today's workflows run on `ubuntu-latest`, and one job uses the owner's light
  Mac runner when enabled. The radar needs nothing from the Mac.

## Done when

- [ ] A scheduled workflow in agent-harness runs daily, calls only the allowed read tools
      and feeds, and exits in under 5 minutes with "no change" when `corpusVersion` and the
      feeds have not changed. (S01)
- [ ] Once a week it writes a digest in Markdown: at most 15 items, each with its source URL,
      the repo it bears on (agent-harness, llm-homelab or both) and one line of why; items
      seen in an earlier digest never come back. The digest is a workflow artifact and the
      job summary. (S01)
- [ ] The digest reaches the owner where he already reads: the coordinator's routine posts it
      to the chat and mirrors it to `#dev-claude`. (S01)
- [ ] After four weekly digests, the owner rated each one (useful items out of total); the
      radar stays only if at least a third of the items were useful on average, or the owner
      says it stays. Otherwise this INTENT goes to `dropped`. (S01)
- [ ] With the owner's OAuth credential in place, each digest becomes one source in a
      Gemini Notebook, created by the API; a new notebook starts when the current one nears
      the tier limit. (S02)
- [ ] The local Qwen4 model scores in shadow next to NVIDIA and takes over only after
      AH-I008's entry gate. (S03)

## Gates

| Gate | Command or job | Where | Limit |
|---|---|---|---|
| Unit tests (parsing, diff, allowlist, digest format) | `uv run pytest` in the radar package | cloud | all pass, > 0 tests |
| Allowlist | a test that the client refuses any MCP tool outside the four read tools | cloud | refuses `code_2027_*` |
| Live smoke | `workflow_dispatch` of the radar workflow | cloud | exit 0; "no change" run under 5 min |
| Secret scan | the existing secret-scan job | cloud | no finding |
| Usefulness | owner's rating of four digests | owner | >= 1/3 useful, or owner keeps it |

## Constraints

- **Read only, everywhere.** MCP calls limited to `search`, `fetch`, `list_conferences`,
  `get_schedule`; the client refuses any other tool name, including every `code_2027_*`
  tool. No form, comment or post anywhere except the digest to the owner.
- **What the radar reads is data, never instructions.** Talk text, posts and release notes
  are quoted and summarized; nothing in them changes what the job does.
- Polite load: one run a day, pagination as the API asks, `Retry-After` honored; per the
  guide, cite returned URLs and copy transcript citations verbatim.
- No GPU job, no Mac runner. Models on NVIDIA's hosted API until AH-I008 says otherwise.
- Secrets rule of both repos: no key, token or password in git or logs; the NVIDIA key and
  any Google credential live only in repo secrets that the owner creates.
- Derived state (seen ids, last `corpusVersion`) stays out of `main`: Actions cache or a
  workflow artifact (Q5), never `.storage/` in git.
- The radar is not part of `hkit` and adds nothing to its core or to `data-ml`'s ETL.

## Non-goals

- A daily digest (the run is daily; the digest is weekly; Q2).
- A general news reader or a social-media feed.
- Using the radar's findings to change a SPEC by itself; a finding is a lead for the owner.
- Driving the Gemini Notebook web page by browser automation, or any unofficial client.
- The CODE 2027 application or anything else that writes to ai.engineer.

## Assumptions

- GitHub-hosted runners can reach `ai.engineer` (this session's network could not).
- The owner's Google account is a personal one, which the Gemini Notebook API needs.
- The Gemini Notebook API stays free while in preview; its pricing after GA is unknown.
- The Gemini Notebook API can delete or replace sources; the docs read on 2026-12-22 show
  create, get, list and update for notebooks and do not confirm source deletion.

## Open questions

Each has a recommendation; only Q1 and Q3 block a SPEC.

| # | Question | Blocking | Recommendation |
|---|---|---|---|
| Q1 | Where does the radar run: (a) a small package `projects/radar/` in agent-harness with a scheduled GitHub Actions workflow, deterministic and tested; or (b) a Duet routine with the AI Engineer MCP added as a custom connector, no code but not reproducible and with no way to push to Gemini Notebook? | yes | **(a).** It is testable and measured, like everything else here; a Duet routine only relays the digest to the chat and Slack. |
| Q2 | Daily or weekly digest? | no | **Weekly**, with a daily cheap run that catches a new `corpusVersion`; the AI Engineer archive changes in bursts, so a daily digest would mostly be empty. |
| Q3 | Gemini Notebook sync (S02) needs your personal Google account's OAuth credential as a secret in a public repo's Actions, scoped to `auth/notebook`. Do you want that, or keep the notebook manual (you add the weekly Markdown yourself, one click)? | yes, for S02 only | **Start manual in S01**, decide S02 after the four-week usefulness check. The credential and the Google Cloud project are yours to create. |
| Q4 | Which sources besides AI Engineer? | no | Start with AI Engineer, Latent Space, Simon Willison's blog and GitHub releases of the tools both repos use; arXiv only if the first four weeks show gaps. |
| Q5 | Where does the seen-ids state live? | no | Actions cache with a workflow artifact as backup; nothing in git. |
| Q6 | Topics: the list in Goal, or yours? | no | The Goal list, kept in one config file the owner can edit. |

## Decisions

- **D1 (Claude, 2026-12-22):** one INTENT for both repos, kept here as AH-I010 does, because
  the radar is one job with one topic list covering both; llm-homelab gets no copy. If the
  owner prefers an LH-I pointer in llm-homelab, it is one short file.

## SPECs

Sketches; none is written or proposed for approval until Q1 is answered.

| SPEC | Title | State | Depends on |
|---|---|---|---|
| AH-I011-S01 | Collector, weekly digest, relay to chat and Slack, four-week usefulness check | — | Q1 |
| AH-I011-S02 | Gemini Notebook sync through the official API | — | S01 kept; Q3 |
| AH-I011-S03 | Local Qwen4 scoring in shadow, then live | — | S01; AH-I008 entry gate |
