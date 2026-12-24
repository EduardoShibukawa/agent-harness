---
type: Reference
id: REVIEW-RUBRIC
title: "Review rubric: repository audit and PR review (version 3)"
description: "Criteria scored 0 to 2 for the daily audit (architecture, code, tests, vision, docs, AI readiness) and for each PR review (scope, architecture, design, tests, anti-slop, security, docs, agents), each with the reference it rests on. Defines where the review goes: PR artifacts, a short PR comment and a short record in docs/review/."
rag_index: false
tags: [review, rubric, audit, anti-slop, pr]
related:
  - CONVENTIONS.md
  - templates/validator_rubric.md
  - skills/review/SKILL.md
  - docs/best-practices/README.md
  - docs/apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/apps/hkit/specs/SPEC-H80-pr-intent-result-and-artifacts.md
updated: 2026-12-22T00:00:00Z
---

# Review rubric: agent-harness (version 3)

One rubric for two uses, with the same IDs in both repositories (`agent-harness` and
`llm-homelab`) so rounds can be compared:

- **Part A, repository audit** (daily): the six dimensions and 30 criteria of version 1,
  used in the 2026-12-22 audit (`docs/reports/2026-12-22-repo-audit.md`, in PR #62).
  Version 2 kept the criteria and added a reference for each one.
- **Part B, PR review**: what a reviewer looks at in a diff, with explicit questions about
  what can be deleted, unused abstractions and duplication.

The rubric **does not replace** the gates this repo already has. It is the layer that
becomes a readable review on the PR. Section 6 says what came from each local source, what
is new and what I suggest changing.

**What changed in version 3** ([SPEC-H80](../apps/hkit/specs/SPEC-H80-pr-intent-result-and-artifacts.md)):
the rubric is in English; the full review goes to the PR artifacts `Review` and
`Fixes and decisions`, and the PR comment is short (section 4); E2 and PAI3 now read the
PR's Intent, Result and Verification; new criteria E5 (language) and PAI4 (artifact pin).

## 1. Scoring rules

1. Each criterion gets **0** (missing or violated), **1** (partial) or **2** (met), or
   **N/A** with the reason in one line.
2. Dimension score = points ÷ (2 × applicable criteria) × 10, rounded to an integer.
   In Part A, with all 5 criteria applicable, it is the sum (same as version 1).
3. **Every score cites the criterion ID and the evidence**: `file:line`, a command with its
   result, or a link. A criterion without evidence counts 0 and is marked `no evidence`,
   like the `UNKNOWN = 0` rule of the [validator rubric](../../templates/validator_rubric.md).
   External reason: LLM judges have position, verbosity and self-preference biases
   ([Zheng et al., NeurIPS 2023](https://arxiv.org/abs/2306.05685)); requiring citable
   evidence reduces scoring "by impression".
4. **The reviewer says who they are.** The ideal is a clean context and another model
   family (validator rubric, [SPEC-H65 §2.4](../apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md)).
   When the reviewer is from the author's model family, the review says so.
5. **Deterministic first.** What `fmt`, lint, CI or `hkit verify` already cover does not
   become a style comment; the reviewer only cites the check's result
   ([SPEC-H65 §2.4](../apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md);
   [Google, What to look for in a code review](https://google.github.io/eng-practices/review/reviewer/looking-for.html), Style section).
6. Scores hold for the reviewed SHA. A PR that changes after the review is reviewed again.

## 2. Part A: repository audit

The criteria are those of version 1. The "2 when" column says what meeting it looks like;
"Basis" is the reference. Where I found no solid external source, the cell says so and the
criterion stays a local rule.

### 2.1 Architecture

| ID | Criterion | 2 when | Basis |
|---|---|---|---|
| A1 | Documented boundaries | `ARCHITECTURE.md` and ADRs describe modules, dependencies and what is forbidden | [Nygard, Documenting Architecture Decisions (2011)](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions) |
| A2 | Code respects the boundaries | Pure core and I/O at the edge; vertical slices (ADR-H09) | [Functional Core, Imperative Shell (Destroy All Software)](https://www.destroyallsoftware.com/screencasts/catalog/functional-core-imperative-shell); local: ADR-H09, `CONVENTIONS.md` B1 and B14 |
| A3 | Modularity and coupling | Deep modules: small interface, rich implementation; no pass-through | [Ousterhout, CS190 Modular Design](https://web.stanford.edu/%7Eouster/cgi-bin/cs190-winter18/lecture.php?topic=modularDesign) |
| A4 | Map matches the tree | Every directory and module named exists, and what exists is on the map | [AGENTS.md](https://agents.md/) (agents read the map as truth); local: `CONVENTIONS.md` B9 |
| A5 | Decisions recorded and reversible | ADR with status; a replaced decision is `superseded` with a link | [Nygard (2011)](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions) |

### 2.2 Code

| ID | Criterion | 2 when | Basis |
|---|---|---|---|
| C1 | Clean format and lint | `fmt --check` and lint without warnings in the repo's stacks | [Rust Style Guide](https://doc.rust-lang.org/style-guide), [PEP 8](https://peps.python.org/pep-0008/); local: [`docs/best-practices/`](../best-practices/README.md) |
| C2 | Error and safety discipline | Errors propagated with context; no `unwrap`/panic outside tests; no exceptions as control flow | [Rust Book, Recoverable Errors](https://doc.rust-lang.org/book/ch09-02-recoverable-errors-with-result.html), [Rust API Guidelines (Dependability, Documentation)](https://rust-lang.github.io/api-guidelines/checklist.html), [Elixir design anti-patterns](https://elixir.hexdocs.pm/design-anti-patterns.html) |
| C3 | Size budget respected | Files within the local ceiling (`<= 750` formatted lines) | No external source for the number: it is a local rule (`AGENTS.md` invariant 4). Depth, not size, is the criterion in [Ousterhout](https://web.stanford.edu/%7Eouster/cgi-bin/cs190-winter18/lecture.php?topic=modularDesign) |
| C4 | Hygiene | No dead or orphan code, no versioned artifacts | [Google TotT, Eliminate YAGNI Smells (2017)](https://testing.googleblog.com/2017/08/code-health-eliminate-yagni-smells.html), [DORA, Code maintainability](https://dora.dev/devops-capabilities/technical/code-maintainability/) (measures duplicated and unused code) |
| C5 | Consistency | Same patterns across the repo | [PEP 8, "A Foolish Consistency"](https://peps.python.org/pep-0008/), [Rust Style Guide (motivation)](https://doc.rust-lang.org/style-guide) |

### 2.3 Tests

| ID | Criterion | 2 when | Basis |
|---|---|---|---|
| T1 | Volume and stack coverage | Every stack with code has a suite that runs | No solid external source for "volume"; depth is T5 |
| T2 | Green on a clean machine | The suite passes on a fresh checkout with the declared commands | [DORA, Continuous integration](https://dora.dev/capabilities/continuous-integration/) (automatic, repeatable build), [pytest, Good Integration Practices](https://docs.pytest.org/goodpractices.html) |
| T3 | Determinism and isolation | Same result serial and parallel; no network or real clock | [Google, Flaky Tests (Micco, 2016)](https://testing.googleblog.com/2016/05/flaky-tests-at-google-and-how-we.html) |
| T4 | Gates in CI and merge blocking | CI runs on every PR and the merge waits for green | [DORA, Continuous integration](https://dora.dev/capabilities/continuous-integration/) (fix the broken build before anything else) |
| T5 | Depth | Tests of public behavior, negative tests and mutation tests | [Google TotT, Test Behavior Not Implementation (2013)](https://testing.googleblog.com/2013/08/testing-on-toilet-test-behavior-not.html), [Change-Detector Tests (2015)](https://testing.googleblog.com/2015/01/testing-on-toilet-change-detector-tests.html), [Petrović et al., mutation testing at Google](https://arxiv.org/abs/2103.07189v1) |

### 2.4 Vision

| ID | Criterion | 2 when | Basis |
|---|---|---|---|
| V1 | North star and metrics | The owner's intent ([`docs/intent.md`](../intent.md)) states the goal and how to measure it, and the vision docs agree with it | [Scrum Guide 2020, Product Goal](https://scrumguides.org/docs/scrumguide/v2020/2020-Scrum-Guide-US.pdf); local: [`docs/intent.md`](../intent.md), the vision reference for this rubric |
| V2 | Milestones with exit criteria | Each milestone has a verifiable "done when" | [Scrum Guide 2020, Definition of Done](https://scrumguides.org/docs/scrumguide/v2020/2020-Scrum-Guide-US.pdf) |
| V3 | Single source without contradiction | Each item's status lives in one place | No solid external source; the closest is "reliability" in [DORA, Documentation quality](https://dora.dev/capabilities/documentation-quality/). Local rule |
| V4 | Honest status | What says "done" has evidence | No solid external source. Local rule (truthful spec audit, `CONVENTIONS.md` B12) |
| V5 | Focus and stability | Little work in progress at once; a milestone closes before the next opens | Partial source: [DORA, Working in small batches](https://dora.dev/capabilities/working-in-small-batches/) |

### 2.5 Docs

| ID | Criterion | 2 when | Basis |
|---|---|---|---|
| D1 | Index and entry point | One entry point that finds any doc | [DORA, Documentation quality](https://dora.dev/capabilities/documentation-quality/) (findability) |
| D2 | Links and paths resolve | 0 broken relative links | Same link above (reliability); the check is mechanical |
| D3 | Docs match the code | No doc describes code that no longer exists | [DORA, Documentation quality](https://dora.dev/capabilities/documentation-quality/) ("actively created and maintained") |
| D4 | Human onboarding | A new person brings the project up with the README alone | [Diátaxis](https://diataxis.fr/) (tutorial and how-to) |
| D5 | Volume and navigation | Each doc has a clear type; nothing duplicated | [Diátaxis](https://diataxis.fr/) (tutorial, how-to, reference, explanation); local: `CONVENTIONS.md` B10 |

### 2.6 AI quality/readiness

| ID | Criterion | 2 when | Basis |
|---|---|---|---|
| R1 | Short agent instructions at the root | Short `AGENTS.md` with commands, rules and map | [AGENTS.md](https://agents.md/), [Claude Code best practices ("Keep CLAUDE.md short")](https://code.claude.com/docs/en/best-practices) |
| R2 | Clear, runnable build and test | One check command the agent runs alone that gives pass/fail | [Claude Code best practices ("Give Claude a check to run")](https://code.claude.com/docs/en/best-practices), [SWE-agent (Yang et al.)](https://arxiv.org/abs/2405.15793v3) |
| R3 | Automatic guardrails with feedback | Hooks and gates that block and explain; risky actions need a human | [Anthropic, Building effective agents (poka-yoke)](https://www.anthropic.com/research/building-effective-agents), [OWASP LLM06 Excessive Agency](https://genai.owasp.org/llmrisk/llm06:2025-excessive-agency/) |
| R4 | Skills, templates and specs for agents | Context on demand, not everything in the prompt | [Anthropic, Effective context engineering (2025)](https://anthropic.com/engineering/effective-context-engineering-for-ai-agents) |
| R5 | Context cost and truthfulness | Docs the agent reads are short and true | [Effective context engineering](https://anthropic.com/engineering/effective-context-engineering-for-ai-agents) (context rot), [Liu et al., Lost in the Middle (TACL)](https://arxiv.org/abs/2307.03172v3) |

## 3. Part B: PR review

### 3.1 Risk class (before the scores)

The class comes from the deterministic floor of
[SPEC-H65 §2.1](../apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md),
computed by `hkit risk --diff --base <base> --json` (`crates/hkit-core/src/risk.rs`), and
sets the review depth. It always goes in the review. What merges without the owner is what
[`docs/intent.md`](../intent.md) says (Merge section) and SPEC-H65 §2.5: since 2026-12-22,
a PR opened by Claude, reviewed with this rubric and without a "Blocked" verdict.

### 3.2 Criteria

| ID | Criterion | 2 when | Basis |
|---|---|---|---|
| **Scope** | | | |
| E1 | One self-contained change | The PR does one thing; refactoring separate from features | [Google, Small CLs](https://google.github.io/eng-practices/review/developer/small-cls.html) |
| E2 | Intent, Result and Verification match the diff | The PR body follows `.github/pull_request_template.md`: Intent says what the PR is for in one or two sentences; Result (before/after) says what the diff does, no more and no less; Verification is filled | Same source; [GitHub Blog, reviewing agent PRs](https://github.blog/ai-and-ml/generative-ai/agent-pull-requests-are-everywhere-heres-how-to-review-them/) (split a PR whose purpose does not fit one sentence) |
| E3 | Reviewable size | Fits in one reading; a large mechanical change comes in its own PR | [Google, Small CLs](https://google.github.io/eng-practices/review/developer/small-cls.html) (~100 lines fine, ~1000 too large) |
| E4 | Aligned with the intent | The PR serves a priority of the intent ([`docs/intent.md`](../intent.md)) or says why not | Local: [`docs/intent.md`](../intent.md). No external source: it is the owner's rule |
| E5 | English | New or rewritten text in the diff, the PR body and the artifacts is English | Local: owner decision in [SPEC-H80 §2](../apps/hkit/specs/SPEC-H80-pr-intent-result-and-artifacts.md) |
| **Architecture** | | | |
| PA1 | Respects local boundaries | Nothing violates an ADR, `ARCHITECTURE.md` or the Sans-IO core | Basis of A1–A2 |
| PA2 | Boundary change recorded | A new dependency, crate, schema or contract comes with an ADR or spec | [Nygard (2011)](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions); local: validator rubric Gate 1 "ADR drift" |
| PA3 | Conflict with other open PRs | Says which PRs it touches and in which order they merge | [DORA, Continuous integration](https://dora.dev/capabilities/continuous-integration/) (integrate early, short branches) |
| **Design and patterns** | | | |
| PD1 | Deeper module, not shallower | No wrapper that only forwards; interface smaller than implementation | [Ousterhout](https://web.stanford.edu/%7Eouster/cgi-bin/cs190-winter18/lecture.php?topic=modularDesign); local: `CONVENTIONS.md` A2 |
| PD2 | Pure decision, effect at the edge | New logic testable without I/O | [Functional Core, Imperative Shell](https://www.destroyallsoftware.com/screencasts/catalog/functional-core-imperative-shell); local: B1 |
| PD3 | Explicit errors | No silent fallback or swallowed error | [Rust Book ch. 9](https://doc.rust-lang.org/book/ch09-02-recoverable-errors-with-result.html), [Elixir anti-patterns](https://elixir.hexdocs.pm/what-anti-patterns.html); local: B5 |
| PD4 | Language idiom | Follows the stack's page in `docs/best-practices/` | [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/checklist.html), [PEP 8](https://peps.python.org/pep-0008/), [Elixir anti-patterns](https://elixir.hexdocs.pm/what-anti-patterns.html) |
| **Tests** | | | |
| PT1 | Tests public behavior | No test mirrors the implementation | [TotT 2013](https://testing.googleblog.com/2013/08/testing-on-toilet-test-behavior-not.html), [TotT 2015](https://testing.googleblog.com/2015/01/testing-on-toilet-change-detector-tests.html) |
| PT2 | Would fail if the code broke | Inverting the main branch breaks a test | [Google, What to look for](https://google.github.io/eng-practices/review/reviewer/looking-for.html) ("Will the tests actually fail when the code is broken?"), [Petrović et al.](https://arxiv.org/abs/2103.07189v1) |
| PT3 | Nothing weakened | No test deleted, skipped or with a loosened assertion | Local: validator rubric Gate 0 "Anti Test Subversion" |
| PT4 | Evidence on the reviewed SHA | CI green, or the command run with its result, on the review's SHA | [DORA, Continuous integration](https://dora.dev/capabilities/continuous-integration/); local: validator rubric Gate 2 |
| **Anti-slop and subtraction** | | | |
| PS1 | Can code or docs be deleted? | The reviewer looked and found nothing to delete, or the PR already deletes it | [Fowler, Yagni](https://www.martinfowler.com/bliki/Yagni.html), [TotT, YAGNI Smells](https://testing.googleblog.com/2017/08/code-health-eliminate-yagni-smells.html); local: A6 "True Deletion" |
| PS2 | Unused abstraction? | No trait, interface or helper with a single caller | [TotT, YAGNI Smells](https://testing.googleblog.com/2017/08/code-health-eliminate-yagni-smells.html) (base class with one subclass); local: A3 "Rule of Three" |
| PS3 | Duplicates something that exists? | Reuses the canonical helper, schema or doc | [DORA, Code maintainability](https://dora.dev/devops-capabilities/technical/code-maintainability/); local: B8 |
| PS4 | Suppression or masking? | No new `allow`, `ignore`, `skip` or `noqa` without an accepted reason | Local: B3 and Gate 1 "Zero Clandestine Suppression" |
| PS5 | Prose and comments without noise | Comments say why; no banner, narration or "update" pasted into an old doc | Local: B13; [Google, What to look for](https://google.github.io/eng-practices/review/reviewer/looking-for.html) (Comments) |
| **Security** | | | |
| SG1 | No secret or infrastructure data | No key, token or password in the diff, the branch history, the job logs or the PR artifacts; no IP (private or public), hostname or port of a real homelab machine; `localhost` and `127.0.0.1` with a port do not count. A finding scores 0 and blocks, with the advice to revoke the secret first | [OWASP, Secrets Management Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Secrets_Management_Cheat_Sheet.html) (§8.1 detect before commit; §9.2 revoke what is exposed), [GitHub, Removing sensitive data](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/removing-sensitive-data-from-a-repository) (revoke first; clones and forks keep the copy), [CWE-200](https://cwe.mitre.org/data/definitions/200.html) (network configuration is sensitive information), [GitHub Actions, Secure use](https://docs.github.com/en/actions/reference/security/secure-use) (`::add-mask::` for a sensitive value that is not a secret); local: the owner's rule in the [intent](../intent.md) |
| **Docs** | | | |
| PDo1 | Docs the PR makes false were fixed | README, map, index and specs match the diff | [DORA, Documentation quality](https://dora.dev/capabilities/documentation-quality/) |
| PDo2 | New doc has a place and a type | It is in the index and has a type (Diátaxis) | [Diátaxis](https://diataxis.fr/) |
| **Agents** | | | |
| PAI1 | Short, true agent instructions | `AGENTS.md`, skills and briefs stay short and correct | [AGENTS.md](https://agents.md/), [Claude Code best practices](https://code.claude.com/docs/en/best-practices) |
| PAI2 | Does not widen agency without a gate | A new tool, permission or automatic action has a gate and human approval where there is risk | [OWASP LLM06](https://genai.owasp.org/llmrisk/llm06:2025-excessive-agency/), [OWASP LLM01](https://genai.owasp.org/llmrisk/llm01-prompt-injection/) |
| PAI3 | Claims with evidence | Every row of the PR's Verification, and every "passes", "verified" or number, points to a check run on the head SHA, a receipt, or an artifact pinned to the head SHA | [Addy Osmani, Code review in the age of AI](https://addyosmani.com/blog/code-review-in-the-age-of-ai/) (proof it works); local: validator rubric Gate 1 "Receipt-cited claims" |
| PAI4 | Artifacts pinned and clean | Evidence artifacts (`Verification`) are pinned to the head SHA or say they describe an older commit; no artifact holds a secret, a homelab hostname, IP or port, a user name or a home path | [Agent Patterns, PR artifacts](https://agentpatterns.ai/tools/copilot/pull-request-artifacts/) (compare the artifact's commit with the head before reading); local: [SPEC-H80 §4.2](../apps/hkit/specs/SPEC-H80-pr-intent-result-and-artifacts.md) |

### 3.3 Mandatory subtraction questions

The review answers all four, even when the answer is "found nothing":

1. What code, test or doc does this PR allow deleting that it did not delete?
2. Is there an abstraction, flag, parameter or trait with a single use?
3. Does this duplicate something that already exists in the repo? Where?
4. What refactor would make the module deeper, and does it fit this PR or a later one?

Reason: coding agents find few refactoring opportunities without guidance
(15.6% with a generic prompt, 86.7% when told the refactoring type) and some of the
refactorings they suggest change behavior
([Liu et al., 2024](https://arxiv.org/html/2411.04444v1)). In projects that adopted an
AI editor, static-analysis warnings and complexity rose persistently
([He et al., MSR 2026](https://arxiv.org/abs/2511.04427)). Asking every time is the cheap
way to compensate.

### 3.4 Overall score and verdict

- **Overall score** = mean of the applicable dimensions, one decimal place.
- **Blocked**, whatever the score: PT3 = 0; PS4 = 0; SG1 = 0 (secret or infrastructure data
  in the diff, history, logs or artifacts); CI red caused by the PR.
- Repo without CI: PT4 counts the command the reviewer or author ran, cited.
- **Ready to merge**: overall score ≥ 8, no dimension below 6, CI green on the SHA (or red
  only from a failure that already exists on the base, with the test cited), and the
  intent allows the requested merge path.
- **Adjust first**: everything else.

A fix to an agent's refactoring only goes in with a test proving the behavior is unchanged
(same reason as [Liu et al.](https://arxiv.org/html/2411.04444v1)).

## 4. Where the review goes

### 4.1 PR artifacts (the full review)

The reviewing session publishes two artifacts on the PR, pinned to the reviewed SHA
(`commit_oid`), with the REST API `PUT /repos/{owner}/{repo}/pulls/{n}/artifacts/{name}`.
One session publishes each name, so a new round updates the same artifact
([SPEC-H80 §4.2](../apps/hkit/specs/SPEC-H80-pr-intent-result-and-artifacts.md)).

`Review`:

```markdown
# Review: rubric v3: <verdict>

Reviewed SHA `<sha>` · risk class `<class>` · reviewer `<who; same family as the author?>`
Overall **<x.x>** · CI `<state on the SHA>`

| Dimension | Score | Reason (criterion and evidence) |
|---|---|---|
| Scope | n | E1=2 …; E3=1 … `file:line` |
| … | | |

## What can be deleted or simplified
1. … (PS1–PS3, with path)

## Refactoring and design suggestions
1. … (PD/PA, with reason)

## Risks and conflicts with other PRs
- …
```

`Fixes and decisions`: each fix made or decision taken in this round, with the reason and
the criterion, so a later reader does not reopen it. "None in this round" when there are none.

### 4.2 PR comment (the merge signal)

Short, because the full text is in the artifacts. It stays the signal the merge rule reads
([ADR-H13](../adr/ADR-H13-claude-opened-prs-merge-after-rubric-review.md): the review on the head SHA).
Publish `Review` and `Fixes and decisions` **before** posting the comment: the comment event
re-runs the `pr-artifacts` status (AH-I010-S01), which turns `success` only when both are pinned
to the reviewed SHA.

```markdown
## Review: rubric v3: <verdict>

Reviewed SHA `<sha>` · risk class `<class>` · overall **<x.x>** · CI `<state on the SHA>` · reviewer `<who>`

1. <top finding, with criterion ID>
2. <second>
3. <third>

Full review: Artifacts tab → `Review` and `Fixes and decisions`. Record: `docs/review/<date>-pr-<n>.md`
```

### 4.3 Publishing

Every reviewer publishes with the two scripts in agent-harness (AH-I007-S02), so the comment and
the artifacts come from one scorecard and each name gets the same request every round:

```bash
bun scripts/review_render.ts scorecard.json --out review/      # review.md, fixes.md, comment.md
bun scripts/pr_artifacts.ts whoami                             # the identity that will publish
bun scripts/pr_artifacts.ts publish --repo <owner/name> --pr <n> --sha <reviewed sha> --name Review --file review/review.md
bun scripts/pr_artifacts.ts publish --repo <owner/name> --pr <n> --sha <reviewed sha> --name "Fixes and decisions" --file review/fixes.md
```

Then post `review/comment.md` as the PR comment. The scorecard format is in the header of
`scripts/review_render.ts`.

## 5. Record in `docs/review/`

Artifacts can be deleted and have no stated retention, so a short record stays in git at
`docs/review/YYYY-MM-DD-pr-<n>.md`: frontmatter `pr`, `sha`, `rubric_version`, `overall`,
`verdict`, `comment`, `artifact` (link to the PR's Artifacts tab), then the score table
only. A new round of the same PR becomes a new file with another date, so the history
stays in git.

## 6. Alignment with what exists

### 6.1 What came from the repo

| Local source | How it enters here |
|---|---|
| `CONVENTIONS.md` (10 A rules, 14 B rules) | Cited by number in PA/PD/PS; not repeated |
| `templates/validator_rubric.md` and `skills/review/SKILL.md` | Gates G0–G2 remain the verdict on a worker slice; PT3, PS4, PAI3 and the evidence rule come from them |
| `docs/best-practices/*` | Source of PD4 and C1 for each stack, already linking the official guides |
| SPEC-H65 §2.1 and §2.4, ADR-H11 | Risk class, reviewer independence and "no style noise" |
| SPEC-H01 and `schemas/pr_scorecard.schema.json` | Deterministic scorecard (`mise run judge`); this rubric is the part a human reads on the PR |
| 2026-12-22 audit (rubric v1, PR #62) | All of Part A, with the same IDs |
| SPEC-H80 | PR template, English, PR artifacts and their pinning (E2, E5, PAI3, PAI4, section 4) |

### 6.2 What is new

- [`docs/intent.md`](../intent.md) as the vision reference (V1) and PR alignment (E4).
- The external reference for each criterion (sections 2 and 3).
- Part B as one list of PR criteria, with the four subtraction questions.
- Version 3: the PR template's Intent/Result/Verification (E2, PAI3), English (E5), PR
  artifacts for the full review and their pinning (section 4, PAI4).

### 6.3 What I suggest changing in what exists

1. **Automatic merge (decided 2026-12-22).** The owner decided that a PR opened by Claude
   merges by itself after review with this rubric (`docs/intent.md`, Merge section;
   SPEC-H65 §2.5). [ADR-H13](../adr/ADR-H13-claude-opened-prs-merge-after-rubric-review.md)
   replaces that part of ADR-H11, as the validator rubric asks (Gate 1, "ADR drift"), and
   SPEC-H64 §4.0 and VISION_AND_MVP point to it.
2. **SPEC-H65 §2.1's table listed only `docs/specs/**`**; the code already covered
   `docs/apps/*/specs/**` too (`crates/hkit-core/src/risk.rs:54-55`). Fixed when rubric v2 was added.
3. **`skills/review/SKILL.md`** emits only the JSON verdict. I suggest a final step: publish
   the artifacts and the comment of section 4 when the review is of a PR.
4. **`docs/best-practices/elixir.md`** does not link Elixir's official anti-patterns guide
   ([what-anti-patterns](https://elixir.hexdocs.pm/what-anti-patterns.html)), which covers
   exactly PD3/PD4.
5. **Branch protection.** The comment at the top of `ci.yml` says the GitHub Free plan has
   no branch protection, but the GitHub API showed on 2026-12-22 that `main` is protected,
   with the `Test`, `Workshop`, `Verify`, `Lint` and `Sandbox` checks required and
   `enforcement_level: non_admins`. Since every Claude PR uses the owner's account, which is
   an admin, a merge with a red check that also fails on `main` bypasses the protection. I
   suggest fixing the `ci.yml` comment and deciding whether protection also applies to
   admins. It is repository configuration, the owner's decision.

## 7. Domain: agents and LLM judges

Extra criteria when the PR touches an agent, judge, hook or guardrail:

| ID | Criterion | 2 when | Basis |
|---|---|---|---|
| X1 | Calibrated LLM judge | Swapped order or a fixed rubric against position bias; confidence routes to stronger review | [Zheng et al.](https://arxiv.org/abs/2306.05685); local: SPEC-H01, SPEC-H65 §2.3 |
| X2 | External content treated as data | Text from a page, mail or file does not become an instruction | [OWASP LLM01 Prompt Injection](https://genai.owasp.org/llmrisk/llm01-prompt-injection/) |
| X3 | Least privilege | A new tool asks only for the scope it uses | [OWASP LLM06](https://genai.owasp.org/llmrisk/llm06:2025-excessive-agency/) |
| X4 | Tool interface hard to misuse | Arguments and descriptions avoid the common mistake | [Building effective agents](https://www.anthropic.com/research/building-effective-agents), [SWE-agent](https://arxiv.org/abs/2405.15793v3) |

## 8. Sources

All opened on 2026-12-22. Papers: [Zheng et al. 2023](https://arxiv.org/abs/2306.05685),
[Liu et al. 2023 (TACL)](https://arxiv.org/abs/2307.03172v3),
[Yang et al. 2024](https://arxiv.org/abs/2405.15793v3),
[Petrović et al. 2021](https://arxiv.org/abs/2103.07189v1),
[Liu et al. 2024](https://arxiv.org/html/2411.04444v1),
[He et al. 2026 (MSR)](https://arxiv.org/abs/2511.04427).
Guides: Google eng-practices, Google Testing Blog, DORA, Diátaxis, AGENTS.md, Rust (style
guide, API guidelines, Book), PEP 8, pytest, Elixir anti-patterns, Anthropic (context
engineering, building effective agents, Claude Code best practices), OWASP GenAI,
Scrum Guide 2020, Fowler (Yagni), Nygard (ADR), Ousterhout (CS190), GitHub Blog (reviewing
agent PRs), Addy Osmani (code review in the age of AI), Agent Patterns (PR artifacts).

## 9. Part C: SPEC review

Used by the SPEC judge ([AH-I006-S01](../../intents/2026-12-22-spec-alignment/S01-alignment-step.spec.md),
`scripts/spec_judge.ts`) before the owner approves a SPEC. The deterministic pre-check
(`scripts/spec_check.ts`) runs first; a SPEC that fails it is not judged. The judge is of another
model family than the author (section 1, rule 4) and reads the SPEC, DRAFT and INTENT as data.

| ID | Criterion | 2 when |
|---|---|---|
| SC1 | Verifiable ACs | A command can prove each AC true or false; no "works well" or "is robust". **0 when any AC has no command that proves it**; 1 only when every AC has a command and one proves less than the AC says |
| SC2 | Real check | At least one check calls the real boundary (process, API, model), not a fake |
| SC3 | Scope and non-goals | What is in and what is out are explicit, and no AC falls outside the scope |
| SC4 | Dependencies and order | SPECs and open PRs it needs or collides with are named, and the order works |
| SC5 | Risk and rollback | Real failure modes with a limit for each, and a rollback that works |
| SC6 | Alignment | It serves a priority in `docs/intent.md` and its INTENT, and contradicts neither |
| SC7 | Answers incorporated | Each owner answer is visible in the section it names; 2 when there were no questions |
| SC8 | Slice size | Each slice fits one worker (about 300 diff lines) and is useful alone |
| SC9 | Subtraction | Nothing in it could be deleted without failing an AC |
| SC10 | Verifier lessons | Test names are asserted, `TMPDIR` is private, a skipped or missing test fails |

No N/A in Part C. Each score is 0, 1 or 2, cites the section it is based on, and each score
below 2 comes with the change that would make it 2. IDs start with SC because Part A already
uses C1 to C5.

**Verdict.** The script computes it from the scores; the judge's own verdict can only make it
stricter.

| Verdict token | Label | When | Next state |
|---|---|---|---|
| `blocked` | Blocked | SC1 or SC2 is 0 | `draft` |
| `adjust` | Adjust first | total below 16 of 20, or any other score of 0 | `draft` |
| `ready_with_caveats` | Ready with caveats | total 16 of 20 or more, no score of 0, at least one score of 1 | `aligned` |
| `ready` | Ready | every score is 2 | `aligned` |

**Owner decision** (AH-I014-S02). Beside the scores, the judge answers `owner_decision`: the
category of the [`owner_only` definition](../../intents/README.md#approval) that the SPEC's own work
falls in, `unsure` or `none`, with a reason. It changes no score and no verdict. Any value but
`none` stops the automatic approval, and the owner decides.

A timeout, unreadable output or an answer with no known `owner_decision` is not a verdict: the SPEC
stays in `judging`.
