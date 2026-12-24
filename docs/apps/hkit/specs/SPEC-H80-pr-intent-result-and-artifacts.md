---
type: Spec
id: SPEC-H80
title: "English-only repos, Intent + Verified Result PRs, PR artifacts"
horizon: V2
acs:
  AC-1: "Both repos have the PR template, the AGENTS.md lines and rubric v3 in English."
  AC-2: "One review round and one SPEC PR show Intent, Verification and Review artifacts pinned as in §4.2, and one bench PR shows Bench A-B."
  AC-3: "All docs in both repos are in English."
  AC-4: "The routine prompts carry §7.6."
delivery: partial
delivery_note: "approved; §7 step 2 in both repos (PR template, AGENTS.md, rubric v3); renderer, intents and doc translation pending"
approval:
  by: owner
  at: 2026-12-22T15:13:15Z
  spec_hash: 27b8b71cc2c276b32d2679d7fb6580d9f08a71dc1ec58d12a0ce50669f9eb133  # sha256 of the text below this frontmatter
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEDqRvjWzSprzNRPRu3BHxFy
  quote: "1. Sim"
---

# SPEC-H80 — English-only repos, Intent + Verified Result PRs, PR artifacts

Applies to `agent-harness` and `llm-homelab`. This file is the single source; `llm-homelab` links here.

## 1. Why

Most PRs in both repos are now written by agents and reviewed by an agent with the rubric. Today:

- Language is mixed. `llm-homelab` docs are mostly pt-BR, `agent-harness` docs mostly English; PR bodies, review comments, the rubric, the intent files and the `intents/` queue are pt-BR. No rule says which.
- No repo has a PR template. Agent PR bodies vary (`Antes/Depois`, `O que este PR muda`, `Como verificar`, DRAFT checklist), and the review comment is a long block in the PR conversation.
- The owner wants a PR to show two things first: the **Intent** (the macro: what outcome, for which priority) and the **Result** with the verification that passed.

GitHub Pull Request Artifacts (public preview, enabled by the owner) give a PR an Artifacts tab of Markdown or HTML documents tied to a commit. That is the place for the verification evidence, the bench report and the full review, so the PR body and the review comment can stay short.

### What the research says (sources in §8)

- **Context files:** keep `AGENTS.md` short and specific: exact commands, boundaries, generated/protected paths, validation scaled to the change. Leave out what an agent can read in the repo, generic advice, copies of other docs and rules a linter enforces. Human-written files beat generated ones; long generated ones add cost without better results.
- **PR contract:** intent in one or two sentences, proof it works (tests that fail before the change, commands and results), risk tier and rollback, and one or two places for human review focus. Small, stackable PRs. A reviewer asks for a split when the purpose does not fit one sentence.
- **Agent PR bodies:** agents are precise per commit but weak at PR-level summaries, and verbose. Structured bodies (headings, lists) go with faster review; length does not go with acceptance.
- **Artifacts:** an artifact is a document, not a check. It proves who published which version for which commit label, not that a test ran. Pin evidence to the SHA it was produced on, compare that SHA with the PR head before reading, keep merge gates as check runs, keep lasting proof in committed tests (artifacts can be deleted and have no stated retention).

## 2. Language

1. Everything committed to the repos or published on GitHub is **English**: code, comments, docs, specs, ADRs, commit messages, branch names, PR titles and bodies, review comments, review records, PR artifacts, workflow logs.
2. The conversation with the owner stays in whatever language the owner writes in (pt-BR today). Quotes of the owner used as evidence (for example the `quote` in a SPEC approval block) stay verbatim.
3. All existing docs are translated to English (owner decision, §11), in rollout PRs by area so each stays reviewable (§7). The owner checks the wording of the intent files in their PR. Owner quotes used as evidence stay verbatim.
4. The rubric gains one check (§5): new or rewritten text that is not English is a finding.

## 3. PR format

A template at `.github/pull_request_template.md` in both repos. The body is short; evidence lives in artifacts.

```markdown
## Intent
One or two sentences: the outcome, for whom, and why now.
Serves: <priority N in docs/intent.md | INTENT AH-I001 / SPEC AH-I001-S01>.

## Result
Before: <what a user or agent saw>.
After: <what they see now>.

## Verification
| Check | Where | Result |
|---|---|---|
| `mise run test-all` | PR CI (`Test`) | pass on <short sha> |
| <gate from the SPEC> | Mac runner, run <link> | <number vs limit> |
Every row points to a check run on the head SHA or to an artifact pinned to it.

## Risk and rollback
Risk class <low|medium|high|critical>. What could break. How to revert.

## Review focus
One or two places where a reviewer should look hardest.
```

Rules:

- Title: Conventional Commits, imperative, English (`feat(bench): …`).
- Body under about 250 words outside the Verification table. The changes list, the DRAFT checklist and long logs move to artifacts or stay in commits.
- A PR that cannot state its Intent in two sentences, or whose Verification is empty, is split or marked draft.

## 4. PR artifacts

### 4.1 Names and contents

Fixed English names, so the tab looks the same on every PR and a re-publish updates in place.

| Name | Type | Pinned to | Published by | Content |
|---|---|---|---|---|
| `Intent` | Markdown | no commit (undated) | the session that opens the PR | For SPEC PRs: the approved SPEC and DRAFT text, the `spec_hash`, approval date and the owner's quote. Otherwise: the intent paragraph and the priority it serves. |
| `Verification` | Markdown | the SHA that was verified | the session that ran the checks | Each check: command, where it ran, result, link to the run; what was not verified and why. |
| `Bench A-B` | HTML (`embedded_html`) | the SHA of side B | the executor session (`llm-homelab`) | Rendered from the bench runner's `summary.json`: A×B table per metric with reps and delta, the SPEC's decision rule and the verdict, errors and peaks, and a summarized machine state. |
| `Review` | Markdown | the reviewed head SHA | the review session | The full rubric scorecard: scores per criterion with evidence, the subtraction questions, suggestions, risks and conflicts. |
| `Fixes and decisions` | Markdown | the reviewed head SHA | the review session | Each fix or decision with the reason (the "why"), so a later reader does not reopen it. |

### 4.2 Rules

1. **Publish** with the REST API: `PUT /repos/{owner}/{repo}/pulls/{n}/artifacts/{name}` with `body`, `type` (`embedded_html` for HTML, on every write) and `commit_oid`. The REST API does **not** default to the head commit: pass `commit_oid` explicitly for every evidence artifact, and leave it out only for `Intent`.
2. **One publisher per name.** A PUT by name updates the caller's own artifact. Another identity publishing the same name creates a second artifact. Each name in §4.1 has one publishing session.
3. **Static HTML only:** inline CSS and inline SVG, no `<script>`, no external fonts, images or requests. The publishing path used by Claude sessions refuses scripts.
4. **Public repos:** nothing in an artifact that is not allowed in the repo (`AGENTS.md` invariant 8): no secrets, no homelab hostnames, IPs or ports of real machines, no user names or home paths. The machine state goes in summarized: power source, memory pressure level, swap used %, GPU lock free or held, verdict. No raw command output.
5. **Artifacts inform, check runs gate.** Merge rules (ADR-H13) are unchanged: they read check runs and the rubric comment on the head SHA, never an artifact.
6. **Lasting record stays in git** (owner decision, §11). Artifacts can be deleted and have no stated retention, so the review record in `docs/review/` (`docs/reviews/` in `llm-homelab`) stays, shortened to frontmatter plus the scorecard table, with a link to the `Review` artifact.
7. **A reviewer reads the pin first.** Before using an evidence artifact, compare its `commit_oid` with the PR head; an artifact pinned to an older commit is history, not evidence for the head.

## 5. Review changes (rubric v3)

- The PR comment shrinks to: verdict, overall score, reviewed SHA, the top three findings, and "Full review: Artifacts tab → Review". It stays the merge signal for ADR-H13.
- E2 becomes: Intent and Result say what the PR is for and what it changes; Verification is filled.
- PAI3 becomes: every claim in Verification points to a check run on the head SHA or an artifact pinned to it.
- New criterion **E5 — Language**: new or rewritten text in English (§2).
- New criterion **PAI4 — Artifact pin**: evidence artifacts are pinned to the head SHA or say they are history; none leaks secrets or homelab infrastructure.
- The rubric itself is translated to English; criterion IDs stay so rounds remain comparable.

## 6. AGENTS.md

Both files keep their size limits and gain three lines: the language rule (§2), "PR body follows `.github/pull_request_template.md`", and "evidence goes to PR artifacts (SPEC-H80 §4)". In the same PR, anything an agent can read elsewhere in the repo, or that a linter enforces, is cut, per §1. `llm-homelab/AGENTS.md` is translated to English.

## 7. Rollout (normal PRs, normal review)

1. This SPEC (agent-harness).
2. Per repo: PR template, `AGENTS.md` lines, rubric v3 in English, `CONTRIBUTING.md` pointer. Intent files translated to English in a PR of their own, for the owner to check the wording.
3. Per repo: the remaining docs translated to English, one PR per area (for example `docs/ADRs`, `docs/specs`, `docs/reviews`, `docs/status`), text only, no content change.
4. `llm-homelab`: `scripts/bench_report.py` renders `summary.json` to the static HTML of `Bench A-B`, with a test; stacked on the bench runner PR.
5. `intents/` README, EXECUTOR and templates translated, with a step that publishes `Intent` when a SPEC PR opens and `Verification`/`Bench A-B` after the gates. After the `intents/` PRs merge.
6. Routine prompt changes, which the owner's coordinator applies:
   - **Review routine:** publish `Review` and `Fixes and decisions` pinned to the reviewed SHA; post the short comment; keep the short record in git.
   - **SPEC executor routine:** publish `Intent` when opening the PR; `Verification` after cloud and Mac gates; `Bench A-B` for bench SPECs; write repo text in English.
   - **Every routine:** repo text in English; replies to the owner in the owner's language.

## 8. Sources

- AAIF, "Writing an effective AGENTS.md": https://aaif.io/blog/writing-an-effective-agents-md
- GitHub Blog, "Agent pull requests are everywhere. Here's how to review them": https://github.blog/ai-and-ml/generative-ai/agent-pull-requests-are-everywhere-heres-how-to-review-them/
- Addy Osmani, "Code review in the age of AI": https://addyosmani.com/blog/code-review-in-the-age-of-ai/
- "How AI coding agents communicate: a study of pull request descriptions" (arXiv 2602.17084): https://arxiv.org/html/2602.17084
- "Code change characteristics and description alignment: agentic vs human PRs" (arXiv 2601.17627): https://arxiv.org/html/2601.17627v1
- GitHub Docs, Pull request artifacts: https://docs.github.com/en/pull-requests/reference/pull-request-artifacts and REST: https://docs.github.com/rest/pulls/artifacts
- Agent Patterns, "Pull request artifacts: what agent review evidence proves": https://agentpatterns.ai/tools/copilot/pull-request-artifacts/

## 9. Non-goals

- No change to merge rules, risk classes or gates.
- No workflow gets `pull-requests: write`; sessions publish artifacts, CI stays read-only.
- No change to the meaning of any translated doc; translation PRs are text only.

## 10. Done when

- Both repos have the PR template, the `AGENTS.md` lines and rubric v3 in English.
- One review round and one SPEC PR show `Intent`, `Verification` and `Review` artifacts pinned as in §4.2, and one bench PR shows `Bench A-B`.
- All docs in both repos are in English.
- The routine prompts carry §7.6.

## 11. Owner decisions (2026-12-22)

1. All docs, the intent files included, are translated to English; the owner checks the intent files in their PR.
2. A short review record stays in git next to the `Review` artifact.
