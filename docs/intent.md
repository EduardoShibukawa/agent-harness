---
pause: false  # true = no routine merges until the owner sets it back to false
---

# Project intent — agent-harness

> **This file belongs to the owner.** Every routine, task and review reads this file before
> acting and follows what it says. When a spec, a task or a request contradicts the intent,
> whoever is acting stops and asks the owner instead of choosing alone.
>
> The content below is a **starting point**, put together on 2026-12-22 from the repo's
> docs, for the owner to adjust. Each line says where it came from.
>
> `hkit setup --apply --intent ...` rewrites this file (`crates/hkit-cli/src/setup.rs`);
> do not run it with `--intent` in this repo.

## How to use it

- The owner edits it directly, in a commit or PR. A new direction holds from that commit.
- Short lines; the detail lives in the docs linked.
- The review rubric ([`review/RUBRIC.md`](review/RUBRIC.md)) uses this file as the vision
  reference (V1, V4) and for each PR's alignment (E4).
- The owner reviews the work as it goes and corrects course here; whoever is working
  rereads this file every round.

## Direction

- `hkit` is a deterministic, portable safety floor. Each project composes its own harness
  on top (rules, skills, hooks, verify, profiles), and the floor stays fixed. *(earlier
  text of this file)*
- Goal: a software factory that runs without the owner watching; an intent goes in, a
  verified change comes out. *([INTENT-V2](INTENT-V2.md) §1)*
- All work is done by agents, with dogfooding. A practice stays only if it proves itself
  with a measurement. *(INTENT-V2 §1; "Judgment, not volume" in [VISION_AND_MVP](../VISION_AND_MVP.md))*
- Flow: INTENT → SPEC → TASKS → JUDGE → VERIFIER, with a baseline from the first day.
  *(INTENT-V2 §2)*
- The owner steps in to align and approve the intent, answer asynchronous questions,
  review plan and spec, and approve promotions. *(INTENT-V2 §2.2)*
- This repo's profile and model tier: `middle`. *(earlier text of this file)*

## Priority now

1. Validate the current state and measure the baseline (2026-12-22 audit done).
   *(INTENT-V2 §7.1)*
2. Refactor first, by vertical slices, with each stack's patterns.
   *(INTENT-V2 §7.2)*
3. First baseline: dogfooding `hkit` itself on other repos. *(INTENT-V2 §7.3)*
4. Then the V2 specs (H73–H78), in slices. *(INTENT-V2 §7.4)*

## Non-goals and invariants

- A project does not change the core; no safety invariant gets weaker; no frozen preset.
  *(earlier text of this file)*
- Bronze read-only, no secret leaks, verification fails closed, `.storage/` out of git.
  *([AGENTS.md](../AGENTS.md), INTENT-V2 §10)*
- Nothing goes straight to `main` without a PR. *(INTENT-V2 §10: "No push without owner approval")*
- **Secrets and infrastructure (the owner's rule for every repo, private ones too,
  2026-12-22):** no key, token or password in the code or in git history; no IP (private
  or public network), hostname or port of a real homelab machine in the files or in the
  job logs. `localhost` and `127.0.0.1` with a port are excluded, because they reveal
  nothing about the network. A leaked secret is revoked first; rewriting history does not
  remove the copies in clones and forks.
  **Exception decided by the owner (2026-12-22, in the chat):** the Mac's self-hosted
  runner writes the `Machine name` line with the machine's real name in the job logs,
  which are public; it stays that way. It applies only to that runner line.

## Merge (owner decision, 2026-12-22)

- **A PR opened by Claude** (routine or task) merges by itself when, on the current SHA:
  it was reviewed with the [rubric](review/RUBRIC.md), with the comment on the PR, and the
  verdict is not "Blocked" ("Bloqueado" in rubric v2); it is not a draft; and no check
  fails, except one that also fails on `main`. This holds for any risk class.
- **Every PR comes with its artifacts** (owner, 2026-12-22): before a merge, the PR has the
  `Review` and `Fixes and decisions` artifacts pinned to the reviewed SHA, and a PR that
  adds or changes a SPEC also has `Intent`. Names and content:
  [SPEC-H80 §4](apps/hkit/specs/SPEC-H80-pr-intent-result-and-artifacts.md). This is
  checked by the `pr-artifacts` status, which must be `success` (AH-I010-S01).
- **A PR opened by the owner** gets only a review and a comment; the owner merges it.
- "Opened by Claude" = commits authored or co-authored by Claude and a description with
  the Claude Code mark (every PR shows the owner's account on GitHub).
- Replaces the earlier "no automatic merge". Recorded in
  [ADR-H13](adr/ADR-H13-claude-opened-prs-merge-after-rubric-review.md) (which replaces that
  part of ADR-H11), in [SPEC-H65 §2.5](apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md)
  and in SPEC-H64 §4.0.
- **Pause:** with `pause: true` at the top of this file, no routine merges until the owner
  sets it back to `pause: false`. To narrow the rule instead of pausing, edit this section.

## Open for the owner to decide here

1. **V1 before V2?** The 2026-12-22 audit noticed V2 starting while V1 is still open.
2. **What else you want every routine to know before acting.**
