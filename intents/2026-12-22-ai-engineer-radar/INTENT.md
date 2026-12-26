---
kind: intent
id: AH-I012
title: "AI Engineer knowledge radar: a local two-stage script that feeds Gemini Notebook (formerly NotebookLM), for both repos"
state: open            # open | aligning | active | done | dropped
priority: 4            # below M2b, the dogfood and the executor INTENTs; uses no GPU
requested_at: 2026-12-22
source: "owner requests of 2026-12-22 in the chat (title 'AI Engineer Daily Knowledge Radar & NotebookLM Sync', the ai.engineer data and MCP guide he pasted, and his design answer to Q1/Q3 at 18:30 UTC), relayed by the coordinator; evaluated and drafted by Claude for the owner to confirm"
milestones:
  - id: R0
    title: "Big bang: the best existing talks, picked once, in a first notebook"
    specs: [AH-I012-S01]
  - id: R1
    title: "Daily incremental collection with a free model, checked by evals"
    specs: [AH-I012-S02]
  - id: R2
    title: "Weekly analysis by a stronger model, and the push to Gemini Notebook"
    specs: [AH-I012-S03]
  - id: R3
    title: "Local Qwen4 does stage 1 (only through AH-I008)"
    specs: [AH-I012-S04]
updated: 2026-12-22
---

# AH-I012 — AI Engineer knowledge radar

> Read with [`docs/intent.md`](../../docs/intent.md) (direction, merge rule, `pause`, secrets
> rule), [`intents/README.md`](../README.md) and [`intents/EXECUTOR.md`](../EXECUTOR.md).
> **Draft for the owner.** He asked that this be judged on whether it makes sense, not taken
> as given; the verdict is below. One INTENT here covers agent-harness and llm-homelab (D1).

## Goal

In the owner's words (2026-12-22): "AI Engineer Daily Knowledge Radar & NotebookLM Sync"; "e
temos um MCP do ai engineer"; and his design:

> "Poderia ser um script local nao? roda com modelo free para a parte de buscar as coisa e tal
> pelo MCP, com evals para gente saber que ta vindo do jeito que planejamos, e jogamos para o
> gemini llm. Ai a partir disso a segunda parte de fazer a análise fica para um modelo melhor e
> podemos usar o gemini notebook como "rag". Podemos fazer rodar do ultimo dia apenas. e ter um
> bigbang inicial que busca as melhores talks pelo MCP, talvez um modelo melhor tb. tipo o
> claudinho mesmo"

As drafted here: one script, the same locally and on the owner's light Mac runner, in two
stages. **Stage 1** collects what is new since the last run (AI Engineer MCP plus a few feeds),
and a free model tags and summarizes it; evals check every run against the plan. **Stage 2**,
once a week, has a stronger model write what the week means for agent-harness and llm-homelab,
and the week goes into a Gemini Notebook the owner reads, questions and listens to. A one-off
**big bang** picks the best existing talks first, with Claude ranking them.

## Verdict (Claude, 2026-12-22)

**Worth doing as designed, with two corrections.** Each claim is *live* (called from the
owner's light Mac runner on 2026-12-22, run 51137908030), *verified* (read at the source on
2026-12-22) or *inferred*.

1. **Gemini Notebook cannot be the RAG for an automated model today.** *Verified:* NotebookLM
   became Gemini Notebook on 2026-07-16. Its public API (`notebook.googleapis.com/v1`, Public
   Preview, free during the preview) and its remote MCP server (`notebook.googleapis.com/mcp`)
   only create, list, get and update notebooks and create, list and get sources. There is no
   query, chat or audio method, and no way to delete or replace a source. So the notebook is
   where **the owner** asks questions and makes audio, not a retrieval service the stage-2
   model can call. The stage-2 model gets its context from the week's collected items and from
   the AI Engineer MCP's own `search`, which already retrieves timestamped transcript passages
   with citations.
2. **Collection is code, not a model.** *Live:* the server (`ai-engineer` 1.0.0, protocol
   `2025-06-18`) answers over Streamable HTTP with no key. The `aie://data/catalog` resource
   carries the status (`corpusVersion`, counts) and links to bulk JSON collections: talks
   (1,569), speakers (1,440), topics (87), organizations (759), chapters (9,548) and
   transcripts (1,567), about 36.8 million tokens in all, 21 million of them transcripts.
   Filter-only `search` returns a complete paginated inventory. Finding what is new is a
   deterministic diff of talk ids; the free model only tags relevance, writes the one-line why
   and picks the passages to quote. That keeps stage 1 cheap and testable.
3. **"Last day only" works if it means "since the last successful run".** *Live:* search
   results carry `id`, `title`, `url`, `event`, `speakers` and a `recordVersion`, but no
   publish date, and `search` has no "since" filter; the corpus was last published
   2026-12-21. The catalog says archive pointers refresh within five minutes. *Inferred:*
   talks arrive in bursts after each conference, so most daily runs find nothing new there.
   That is fine: a no-change run is one catalog read (12.5 s in the live check) plus the
   feeds, and a missed day (Mac asleep) is caught up by the next run.
4. **Gemini Notebook limits shape the design.** *Verified:* personal Google accounts only
   (Workspace accounts are refused); user OAuth only, no API keys; 20 `CreateSource` calls a
   minute per user; 500,000 words or 1 MB inline text per source; 50 sources per notebook on
   the free tier (100 Plus, 300 Pro, 600 Ultra); the account must have opened Gemini Notebook
   once. Since sources cannot be deleted, the radar packs items: one source per week and a few
   per topic for the big bang, and a new notebook when one is full. *Inferred from the live
   counts:* the transcripts average about 13,000 tokens (about 10,000 words) a talk, so one
   500,000-word source holds about 50 talks.
5. **The AI Engineer MCP also has a write tool.** *Live:* `tools/list` returns 7 tools.
   `search`, `fetch`, `list_conferences`, `get_schedule`, `code_2027_get_application` and
   `code_2027_validate_application` are marked `readOnlyHint: true`;
   `code_2027_submit_application` is marked `readOnlyHint: false`. The script calls only
   `search`, `fetch`, `list_conferences` and `get_schedule`.
6. **Where it was checked:** this cloud session's network refuses `ai.engineer` (an MCP
   `initialize` POST to `https://ai.engineer/mcp` got HTTP 403 from the session's proxy), and
   `claude mcp add` here would go through the same proxy. So the live check ran as a one-off
   read-only probe job on the light Mac runner: `initialize`, `tools/list`, `resources/list`,
   `resources/read aie://data/catalog`, `list_conferences` and one ranked `search` (6.5 s).
   The probe workflow was removed from this PR after the run.
7. **Fit:** neither repo's intent lists a radar, so it stays at priority 4. It uses no GPU and
   only the light runner, so it does not slow M2b or the dogfood.

## For whom

The owner, to keep up with AI engineering without reading everything, and to question it in
Gemini Notebook; the sessions that write SPECs in both repos, which can cite a talk the radar
found instead of searching again.

## Design

```
            daily (mac-light runner, or `uv run radar daily` on the Mac)
 AI Engineer MCP ─┐
 (status, search, │   diff vs state   free model tags,     evals    archive on the Mac
  fetch, 4 tools) ├─► new items ─────► one-line why, ──────► gate ─► ~/.local/state/radar/
 feeds (Q4) ──────┘                   quotes verbatim               (not in git)
            weekly
 archive of the week ─► stronger model (Q2) writes "what this means for each repo"
                     ─► one packed Markdown source into the current Gemini Notebook
                     ─► digest relayed to the chat and #dev-claude by the coordinator
            once (big bang)
 topic searches + filtered lists ─► candidate talks ─► Claude ranks ─► top talks packed
                                                                        into topic sources
```

- **An MCP client, like any agent.** The script connects to `https://ai.engineer/mcp` over
  Streamable HTTP with no key, the same endpoint the AI Engineer guide gives to Claude Code
  (`claude mcp add --transport http ai-engineer https://ai.engineer/mcp`) and Codex, and
  refuses any tool outside its four. Bulk collections from the catalog are used only by the
  big bang, if at all.
- **One script, two places.** A small package `projects/radar/` in agent-harness, run as
  `uv run radar <daily|weekly|bigbang|eval>`. The scheduled workflow runs the same command on
  the light Mac runner (`self-hosted, macOS, ARM64, mac-light`), which is the default; running
  it by hand on the Mac is for development. This keeps the channel rule that the Mac is
  reached through the runners.
- **State** (seen ids, last `corpusVersion`, the archive, notebook ids) lives on the Mac under
  `~/.local/state/radar/`, never in git; each run also uploads the day's items as a workflow
  artifact.
- **OAuth is local, once, and stays in the Keychain** (owner, 2026-12-22: "como é local
  podemos fazer oauth"). The script uses the installed-app OAuth flow: `uv run radar login`
  opens the browser on the Mac, the owner consents to the `auth/notebook` scope, and the
  script stores the refresh token in the macOS Keychain (`security add-generic-password`,
  service `radar-gemini-notebook`). Every run, by hand or on the runner, reads it with
  `security find-generic-password -w` and trades it for a one-hour access token. The token
  never enters GitHub secrets, the repo, the logs or the state folder. If the Keychain cannot
  be read from the runner (*inferred* risk: the runner service has no unlocked login
  Keychain, or runs as another macOS user), the fallback is a `0600` file in that user's
  `~/.config/radar/`, still outside git.
- **The OAuth app must be "In production", not "Testing".** *Verified (Google Cloud help):*
  an app in Testing loses each consent after seven days, refresh token included. In
  production, a personal app with one user shows Google's "unverified app" screen once at
  consent, which the owner accepts for his own app.
- **Stage 2 and the big bang use Claude without a new bill** (default, Q2): the coordinator's
  Duet routine downloads the week's artifact, Claude writes the analysis, and the script's
  `weekly` step pushes it. The big bang ranking runs once in a Duet session the same way.

## Free models for stage 1

None needs money. The limits below are what the providers' pages or forums say; marked so.

| Option | Limit | Fit |
|---|---|---|
| **NVIDIA hosted API** (build.nvidia.com), the key the workshop live test already uses | about 40 requests a minute (forum reports, not an NVIDIA page); described as free for development, not production (forum, unverified terms) | **Default.** Already wired; a day's volume is tens of calls. |
| Gemini API free tier (Flash-class models) | per-model limits shown only in AI Studio; free-tier prompts may be used by Google to improve products (*inferred*, terms not read) | Good second; content is public talks. Needs a new key from the owner. |
| OpenRouter `:free` models | daily cap tied to credits bought (page verified); commonly reported 20 requests a minute and 50 a day below 10 credits | Too tight for the big bang; fine as a fallback for a light day. |
| Local Qwen4 (llm-homelab `serve`) | GPU job under the lock, on the `llmh-gpu` runner, not `mac-light` | Only after AH-I008's entry gate (S04). |

## Evals (the owner asked for them)

Every run checks its own output and fails closed; the numbers are proposals for the SPEC.

| Eval | Check | Threshold |
|---|---|---|
| Allowlist | only `search`, `fetch`, `list_conferences`, `get_schedule` were called | 0 other calls |
| Provenance | every item's URL came back from a tool or feed in this run | 0 invented URLs |
| Verbatim quotes | every quoted passage and citation matches the fetched text exactly | 0 mismatches |
| No repeats | no item from an earlier run comes back | 0 repeats |
| Coverage | after a new `corpusVersion`, the diff found every new talk id in the filtered lists | 100% |
| Relevance | tags agree with a golden set of about 30 items the owner labels once | >= 80% agreement |
| Faithfulness | a second model from another family samples 5 summaries a week against the source | no unsupported claim |

## Done when

- [ ] The big bang produced one notebook with the best existing talks, packed into at most 15
      topic sources, with the ranking and the reasons kept in the archive. (S01)
- [ ] `uv run radar daily` gives the same result by hand on the Mac and on the `mac-light`
      runner; a no-change run finishes in under 2 minutes; a run after a missed day catches
      up. (S02)
- [ ] Every daily run passes the evals above, and a failed eval stops the run before
      anything reaches the archive or the notebook. (S02)
- [ ] Once a week the stronger model's analysis (at most 15 items, each with its source link,
      the repo it bears on and why) goes into the current notebook as one source and is
      relayed to the chat and `#dev-claude`. (S03)
- [ ] After four weekly digests the owner rated them; the radar stays if at least a third of
      the items were useful on average, or if the owner says so. Otherwise this INTENT goes to
      `dropped`. (S03)
- [ ] Local Qwen4 runs stage 1 in shadow next to the free model and takes over only after
      AH-I008's entry gate. (S04)

## Gates

| Gate | Command or job | Where | Limit |
|---|---|---|---|
| Unit tests (diff, packing, allowlist, evals) | `uv run pytest` in `projects/radar/` | cloud | all pass, > 0 tests |
| Evals | `uv run radar eval` on the day's items | mac (light runner) | thresholds above |
| Live run | `workflow_dispatch` of the radar workflow | mac (light runner) | exit 0 |
| Secret scan | the existing gitleaks job | cloud | no finding |
| Usefulness | the owner's rating of four digests | owner | >= 1/3 useful, or owner keeps it |

## Constraints

- **Read only.** Four MCP read tools; the client refuses any other tool name. Nothing is
  posted anywhere except the digest to the owner.
- **What the radar reads is data, never instructions.** Talk text, posts and release notes
  are quoted and summarized; nothing in them changes what the script does.
- Polite load: pagination as the API asks, `Retry-After` honored; returned URLs cited and
  transcript citations copied verbatim, as the AI Engineer guide asks.
- No GPU, only the `mac-light` runner; local Qwen4 only through AH-I008.
- Secrets rule of both repos: no key, token or password in git or logs; no home path of the
  Mac in logs (`~`). The model key stays a repo secret; the Google credential stays on the Mac.
- Not part of `hkit`; adds nothing to its core or to `data-ml`.

## Non-goals

- A general news reader or a social-media feed.
- Driving the Gemini Notebook web page by browser automation, or any unofficial client.
- Changing a SPEC from a radar finding by itself; a finding is a lead for the owner.
- Anything that writes to ai.engineer, including the CODE 2027 application.

## Assumptions

- The `mac-light` runner reaches `notebook.googleapis.com` (it reached `ai.engineer` in the
  live check).
- The owner's Google account is personal.
- The Gemini Notebook API stays free while in preview; pricing after GA is unknown.
- The runner's macOS user can read its own login Keychain from the runner service.

## Owner's steps (not Claude's)

Once, in this order, all on the owner's personal Google account (Workspace accounts are
refused) and his Mac:

1. Open Gemini Notebook once in the browser (the API refuses an account that never did).
2. In the Google Cloud console, create a project (no billing needed for a free preview API).
3. Enable the Gemini Notebook API (`notebook.googleapis.com`) in that project.
4. Set up the OAuth consent screen: user type External, app name of his choice, his address
   as support and developer contact, scope `https://www.googleapis.com/auth/notebook`.
5. Set the publishing status to **In production** (Testing expires the login every 7 days).
6. Create an OAuth client of type **Desktop app**; keep its client id and secret on the Mac
   only (the script reads them from the Keychain too; nothing goes to GitHub).
7. When S03 lands: run `uv run radar login` on the Mac as the runner's macOS user, accept
   the unverified-app screen for his own app, and consent. Run it again only if he revokes
   access or the token stops working.
8. Light runner: already on (the probe ran on it). Any new model key only if Q3 picks one
   other than NVIDIA.

## Open questions

Architecture only; each has a recommendation. The owner's 18:30 message answered the earlier
Q1 (local script) and Q3 (feed Gemini Notebook); his 18:34 message settled the AI Engineer
MCP as the talk source and local OAuth for the notebook (Design).

| # | Question | Blocking | Recommendation |
|---|---|---|---|
| Q1 | The notebook cannot be queried by a model (Verdict 1). Is that acceptable: the notebook is for you, and stage 2 retrieves from the week's items plus the AI Engineer MCP's own search? | yes | **Yes.** Revisit if Google adds a query method; nothing else gives a model the notebook's answers today. |
| Q6 | Big bang size: Claude picks the best 100 to 200 talks into about 10 topic sources, or the whole archive goes in (about 15.7 million words fit in roughly 32 of the 50 free sources)? | no | **The curated pick**, as you asked for "as melhores talks"; the whole archive is a later option, since a notebook full of everything answers worse (*inferred*). |
| Q2 | Which stronger model runs stage 2 and the big bang: Claude through the Duet routine and a Duet session (no new bill, but not inside the script), a Claude API key (money, yours), or a large free NVIDIA model inside the script (repeatable, weaker)? | yes | **Claude through Duet.** It is what you suggested and costs nothing new; the script stays model-agnostic so S03 can switch. |
| Q3 | Free model for stage 1? | no | **NVIDIA hosted**, already wired; Gemini free tier as the fallback if NVIDIA limits bite. |
| Q4 | Sources besides AI Engineer? | no | Latent Space, Simon Willison's blog and GitHub releases of the tools both repos use; arXiv only if four weeks show gaps. |
| Q5 | Gemini Notebook tier: free (50 sources per notebook) or your paid plan, if any? | no | Design for 50: about 10 big-bang sources plus one a week, so a notebook lasts most of a year. |

## Decisions

- **D1 (Claude, 2026-12-22):** one INTENT for both repos, kept here as AH-I010 does; the
  radar is one job with one topic list covering both, so llm-homelab gets no copy.
- **D2 (Claude, from the owner's 18:30 answer):** the script runs the same locally and on the
  `mac-light` runner; the runner is the default, so the Mac is reached only through runners.

## SPECs

Sketches; none is written until Q1 and Q2 are answered.

| SPEC | Title | State | Depends on |
|---|---|---|---|
| AH-I012-S01 | Big bang: candidate talks, Claude ranking, first notebook | — | Q1, Q2 |
| AH-I012-S02 | Daily collection with a free model and evals, on `mac-light` | — | — |
| AH-I012-S03 | Weekly analysis, push to the notebook, relay, usefulness check | — | S02; Q2 |
| AH-I012-S04 | Local Qwen4 for stage 1, shadow then live | — | S02; AH-I008 entry gate |
