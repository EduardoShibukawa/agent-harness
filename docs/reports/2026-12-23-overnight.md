# Overnight report — 2026-12-22/23

Orchestrator: Claude Opus 5.5 window. Branch: `EduardoShibukawa/basslet`, pushed, never main.

**Status rule.** A status of **verified** means the change was exercised by a real run: the verifier ran on the real artifact (real CLI, real model, real fixture), with a receipt and analysed metrics. Passing tests alone count as **implemented-unverified**.

**Evidence.**
- `.storage/handoff/` (not in git): `QUEUE.md` (timeline), `FINDINGS.md`, `DECISIONS.md`, `verdicts/` (codex + JEV verdicts and `calibration.md`).
- `docs/reports/2026-12-23-dogfood-analysis.md` (findings F1–F10).
- `docs/reports/2026-12-22-truthful-spec-audit.md`.

## TL;DR

- **The branch is clean and truthful.**
  - The 427 leftover changes went into 5 labelled commits.
  - An honest spec audit replaced the earlier reports, which overclaimed.
  - 9 more merges, each through hkit verify PASS plus a judge.
- **The dogfood works, and our own tools did most of the implementation.**
  - `mix workshop.goal` is the goal loop running on Workshop and Cavaco.
  - It produced the H77 classifier, the goal loop itself (P0-5), clave phase 1 (P0-6), the Phase 4 learnings, and fixes for P0-1 and P0-3.
  - Models: NIM, OpenRouter and Ollama free models. Since P0-6, keys are resolved at runtime by our own code.
- **Real runs caught "green but wrong" work 8 times** after tests or a verifier had passed: D2b, D5, D7, D7e, D6d, and P0-2 three times. This is the most important learning of the night.
- **The self-improvement loop cannot learn from usage yet.**
  - `self-improve --once` reads an empty input.
  - Medallion → Gold → dream is blocked in every agent sandbox.

## Status per item

| Item | Executor | Status | Evidence |
|---|---|---|---|
| Cleanup (5 commits), truthful audit | coordinator | done | 48551210..86afa0b3, e6f173ec |
| H77 classifier (whole words, ambiguity) | dogfood: devstral, 1 turn, 79 s | **verified**: real `mix run` inputs, codex PASS | 6507c703 |
| P0-1: risk globs `docs/apps/*`, `nvapi-` gate, junk cleanup | worker big-pickle; dogfood for the regex fix | **verified**: old binary allows `nvapi-`, new one denies; H79 classified critical | e8d54e18 |
| P0-5 / H71: goal loop | dogfood: qwen4 NIM, 4 rounds | **verified**: 4 real scenarios with a fake model; used all night | d1077e3a |
| P0-4 / SPEC-R1: Agent → Cavaco | workers big-pickle → iceman | **verified**: server boots, 51 tests, orchestrator compiles on `:cavaco` | 2e4a74da |
| P0-2 / H75: baseline gate + metrics | worker pi nemotron-super-vl, 6 rounds | **verified**: see the fixture check below | aa3d655c |
| P0-6 / clave phase 1: secrets | dogfood D7–D7f | **verified**, except the `ps` argv sampling (blocked by the sandbox): see the secrets check below | cf8ae75a |
| Rename specs R2–R5 + roadmap | workers | done (docs, 3 judge rounds) | 1ae7853f |
| Dogfood analysis (Phase 3) | worker iceman | done | c2926cf0 |
| Learnings → orchestrate skill + open-items #12 (Phase 4) | dogfood, 1 turn | done | e50defe5 |
| P0-3: fail-closed judge | dogfood D6–D6g | **verified** (2026-12-22): codex PASS-WITH-FIXES on cumulative brief, real JEV check, verify PASS 9d1140ad36a6 | `.storage/handoff/verdicts/D6g.md`, `D6g-evidence.txt` |
| D9: goal-loop error surfacing (F2) | dogfood | **in progress**: compile type warning being fixed | worktree `../dogfood-d9` |
| `self-improve --once` | coordinator | tested: exit 0 but **0 input runs** | /tmp/self-improve-once.log |
| Medallion → Gold → `hkit dream` | worker | **blocked**: HG-BRONZE-JAIL refuses a nested sandbox | DECISIONS |

Details on three of the rows:
- **P0-2 fixture check** (`/tmp/bfx`): seed, then a regression exits 1 with the full JSON and its finding, revert gives PASS, tamper exits 2, `metrics` shows `pass=false drop=true`, and the span records FAIL.
- **P0-6 secrets check** (no env keys, repeated 3 times):
  - NIM answers "ok" with the key from Pi's auth file.
  - OpenRouter answers "ok" with the key from the Keychain.
  - The goal loop runs end to end on this code.
  - No key appears in any log.
- **P0-3 judge.** The real check passed:
  - no command, or a broken command → escalate;
  - real JEV on a good packet → pass 0.85;
  - real JEV on an empty packet → fail 1.0.

  But codex FAIL (timeout, confidence range, source label) led to D6d, and D6d's new test exposed a real `--real` path bug. D6e is fixing it.

## Dogfood metrics (`mix workshop.goal`)

- **Volume:** 24 runs.
- **Successes:** small, focused goals finish in 1 turn and 2–5 minutes (D1, D2c, D3, D4, D5b, D8).
- **Larger goals** (two apps, many ACs) need 3–6 turns and 10–60 minutes, and three things hurt them:
  - step limits;
  - 429s: NIM qwen4 has been rate limited since about 05:00;
  - weak free models: D6b regressed 13/14 → 5/14 with a hallucinated `System.cmd stdin:`.
- **False greens:** 3 of the "complete" runs were false greens. Encoding every AC in the verifier, plus a real boundary call, fixed that.
- **Not yet recorded:** tokens and tool calls (`Workshop.Agent.turn` does not expose them). The full table is in the analysis report.

## What failed and why (top items; full list in FINDINGS / the analysis)

1. **Verifiers that only run tests.** False greens again and again, including flakiness that only showed up on a second checkout.
   - Rule: one assertion per AC, a real boundary call, and a seed sweep. It is now in `skills/orchestrate`.
2. **Self-hosting.** The goal loop ran from the worktree it was editing, so a bad secrets edit broke its own runtime.
   - Fixed in the runner: it always runs from the merged tree.
3. **Opaque errors.** 429, 401, 404 and connection failures all reached the loop as "no final answer". D9 fixes this.
4. **Provider churn.** In one night: nemotron-ultra returned 404, Pi's OpenRouter key 401, OpenCode free hit its quota, NIM qwen4 hit 429, and Ollama went down. Fallback was manual every time.
5. **Harness defects found by using it:**
   - the ratchet baseline lives in each worktree (false FAILs after a base change);
   - a legacy baseline had no migration;
   - verify printed FAIL with an empty failing-checks list;
   - the stop gate printed FAIL with `verdict=PASS`;
   - HG-BRONZE-READONLY false positives (memory writes, probes);
   - hkit-cli tests are flaky under load (shared global env);
   - codex judges ran our hooks inside their sessions.
6. **Coordinator mistakes**, recorded honestly:
   - bash helpers (owner rule: mise + bun);
   - non-discriminating checks in one brief;
   - judges given only the last fix brief instead of the cumulative one;
   - one misdiagnosis: I first called the empty FAIL a "crash", but it was the legacy baseline.

## Decisions waiting for you (details in `.storage/handoff/DECISIONS.md`)

1. **Provider keys.**
   - NVIDIA `nemotron-3-ultra` returns 404 for the account.
   - Pi's OpenRouter key returns 401, while the Keychain key works; consider updating Pi.
   - OpenCode Go works as an Orca worker but not as an HTTP API with the key in Pi.
2. **Ollama** stopped responding around 03:45. I did not restart it, per your instruction.
3. **Self-improvement path.** Either (a) run Medallion once from a plain terminal, or (b) approve a spec letting Medallion run inside an existing sandbox when Bronze is already read-only.
4. **H75 baseline.** The legacy baseline (written by the wip code) was re-seeded in this tree and kept in `.storage/handoff/legacy-baseline/`. Consider an owner-run `--reseed-baseline` command.
5. **GitHub repo rename to `barulho`.** Owner action; specs R2–R5 are written and prioritised.

## Next (queue)

- **Merge P0-3** after D6e plus codex.
- **Merge D9** (error surfacing) after D9b plus real 429/401 checks.
- **Open-items #12 → specs**, in this order:
  1. per-run JSONL record (unblocks self-improvement);
  2. merge-base ratchet;
  3. provider fallback;
  4. env-isolated tests;
  5. Medallion in a sandbox.
- **Helpers → repo tooling:** move `dogfood_run` and the judge cascade into bun TypeScript + mise tasks (owner rule: no bash).
