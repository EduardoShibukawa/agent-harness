# V1 plan — self-contained worker specs (2026-12-17)

> Produced by a **single-slot planning worker** from the Antigravity coordinator brief
> (`.storage/handoff/briefs/v1-antigravity-opus55.md`). This is a plan, not an
> implementation. No code was changed, no worker was dispatched, no branch was merged
> or pushed, no spec status was flipped, and the shared `basslet` handoff was not edited.

## 0. Design Gate

1. **Target:** one reviewable V1 plan report plus a paste-ready handoff delta.
2. **Edit scope:** two new files inside this worktree only — `docs/reports/` and
   `.storage/handoff/` (the latter is uncommitted derived state).
3. **Non-Goals:** code, merges, pushes, PRs, sub-dispatch, spec `active` flips, edits to
   the shared `basslet` worktree, edits to Bronze sources, secrets/PII.
4. **Completion evidence:** this file + the handoff delta exist; all eight specs remain
   `status: draft`; recorded MVP evidence is cited with its source; gates were **not**
   re-run by this worker (the coordinator must run `mise run test-all` and
   `mise run hkit:verify` before every merge).

---

## 1. MVP evidence review (recorded, not re-derived)

Source of truth: `HANDOFF.md` §3/§5/§6/§7 and `docs/reports/2026-12-18-v1-milestone-prep.md`.

| Artifact | Recorded evidence | Location | V1 implication |
|---|---|---|---|
| Receipts | `hkit verify --diff --ratchet --layer all` PASS, `blake3:708973ec4861`; 264 workshop tests green | `basslet/.storage/receipts/latest.json` | Reusable as the merge-gate baseline; a fresh PASS on the exact tree is still required by the commit hook |
| Traces / spans | OTel task + span model; targets `trace_coverage >= 95%`, `span_completeness = 100%` | `mise run otelcol`, `docs/reports/plugin-tool-spans.md`, `SPEC-H63` §2/§4 | Coverage numbers must be measured in V1-S5, not asserted |
| Eval kit | deterministic smoke run + golden trace + fail-closed `ci-gate` | `projects/orchestrator/eval`, `specs/ws7-eval.md`, `mise run eval-pipeline` / `ci-gate` | Foundation for H60 proposals and H65 risk calibration |
| OS sandbox | T11 real-branch test: **7/8**, stuck on "default launcher" (`start.boot` / `ERL_ROOT`); denial tests lacked a positive control | `HANDOFF.md` §7, `.storage/t11-r6-real-denial.txt`, `projects/orchestrator/test/workshop/sandbox/denial_test.exs` | **Open blocker.** V1-S4 cannot be accepted until real-branch 8/8 with `branch=seatbelt` is shown |
| Risk tiers | L1–L4 policy and JEV/System-2 first pass delivered; critical stays L1 | `SPEC-H64` §2, `SPEC-H65` §2, `hkit risk` CLI | Reuse; do not widen autonomy without owner approval |
| AC recipes / DoD | self-contained brief template + validator rubric + T01/T02 | `templates/worker_brief.md`, `templates/validator_rubric.md`, `docs/tasks/SPEC-H66/` | Already the de-facto worker-spec format; V1-S8 formalises it |
| CI required checks | `lint`, `test`, `verify`, `workshop` jobs exist but are **soft-enforced** (branch protection/rulesets return 403 on GitHub Free) | `.github/workflows/ci.yml`, `HANDOFF.md` §6 | Escalation E1 blocks "required checks" exit criteria |
| Agent setup | `hkit install-user`, shims gated by `harness.yaml` | `SPEC-H64` T03, `adapters/` | Stable; no V1 change unless E2/E3 change the shim model |

**Evidence conflict to resolve:** `HANDOFF.md` §3 says T11 merged with the first slice,
while §7 (later, 16:15) says the staged merge was **aborted** and T11 is not merged.
The coordinator must reconcile this against `git log` before treating the OS sandbox
as done.

---

## 2. V1 spec → slice map

All eight specs (`SPEC-H59` … `SPEC-H66`) are confirmed `status: draft`. **None flips to
`active` here.** Each slice below is a self-contained worker spec in the house format
(`templates/worker_brief.md`): target, `touch`, restrictions, `done_when`, evidence.

### V1-S4 — Workshop sandbox real-branch closeout (`SPEC-H62` residual)
```yaml
spec: SPEC-H62
acs: [AC-sandbox-real-branch]
touch: ["projects/orchestrator/**"]
tests_frozen: ["projects/orchestrator/test/workshop/sandbox/denial_test.exs"]
done_when: "mise run workshop:check AND real-branch denial suite 8/8 with branch=seatbelt via an Orca terminal (outside the shim), output + git sha recorded in .storage/"
```
- **Alvo:** fix `ERL_ROOT` (`=:code.root_dir()`), remove the boot abort, add a positive
  control that a benign read-only script succeeds under the real profile *before* every
  denial assertion; a crash must never count as a denial.
- **Restrictions:** no shim/profile weakening, no `ulimit` trick that hides denials, no
  test exclusion or `@tag :skip`, no edits outside `projects/orchestrator/`, no
  `--no-verify`, no merge.
- **Completion evidence:** real-branch output showing 8/8 `branch=seatbelt` plus
  `mise run workshop:check` exit 0 and commit SHA. This is the hard gate before any
  other V1 slice that uses code mode.

### V1-S8 — AC recipes and Definition of Done (`SPEC-H66`)
```yaml
spec: SPEC-H66
acs: [AC-1, AC-2]
touch: ["templates/validator_rubric.md", "docs/INDEX.md", "docs/specs/SPEC-H66-*.md"]
tests_frozen: []
done_when: "hkit verify --layer contract AND mise run test-all"
```
- **Alvo:** make `templates/worker_brief.md` the single source of truth for
  `touch`/`tests_frozen`/`done_when`, and give each artifact type one bounded
  verification recipe with an executed-test receipt.
- **Restrictions:** docs only; no code, no spec-status change, no new template
  proliferation (subtract first), no Bronze edits.
- **Completion evidence:** contract PASS with all specs still `draft`, and a table
  mapping every AC to a concrete command.

### V1-S5 — Observability and eval completion (`SPEC-H63`)
```yaml
spec: SPEC-H63
acs: [AC-O3, AC-O4]
touch: ["adapters/opencode_plugin.ts", "data-ml/**", "mise.toml"]
tests_frozen: ["harness/tests/test_eval_pipeline.py", "data-ml/tests/**"]
done_when: "mise run eval-pipeline AND mise run ci-gate AND mise run hkit:verify"
```
- **Alvo:** emit and project O3/O4 events; measure `trace_coverage` and
  `span_completeness` from real runs; no lost acknowledged events.
- **Restrictions:** no new telemetry service, no changes to `hkit-core` safety floor,
  no `HKIT_OUTPUT` env leaking into cargo tests, `adapters/` stays thin (<= 750L).
- **Completion evidence:** eval report JSON with measured numbers + `ci-gate` PASS.

### V1-S7 — Risk-tiered review and docs role (`SPEC-H65`)
```yaml
spec: SPEC-H65
acs: [AC-risk-policy, AC-jev-escalation, AC-docs-role]
touch: ["crates/hkit-cli/src/**", "data-ml/**", "skills/**"]
tests_frozen: ["data-ml/tests/**", "crates/hkit-cli/src/*tests.rs"]
done_when: "mise run judge AND black-box hkit risk probes against ~/.local/bin/hkit AND mise run test-all"
```
- **Alvo:** JEV first pass + System-2 escalation wired to measured outcomes;
  docs role as an ADLC stage; JUDGE verdict schema unchanged.
- **Restrictions:** critical/high stay L1; no auto-merge; do not trust worker fakes —
  probe the real binaries; no edits to `hkit-core` Sans-IO floor.
- **Completion evidence:** risk CLI probes showing correct class per branch (not
  "low" for everything) + judge PASS + `hkit verify` PASS.

### V1-S3 — ADLC boundary documentation (`SPEC-H61` / `ADR-H07`, `ADR-H12`)
```yaml
spec: SPEC-H61
acs: [AC-1, AC-2, AC-3, AC-5]
touch: ["docs/adr/**", "docs/specs/SPEC-H61-*.md", "docs/INDEX.md"]
tests_frozen: []
done_when: "hkit verify --layer contract AND docs/INDEX.md row resolves"
```
- **Alvo:** document layer ownership, forbidden actions, the intent→deploy loop and
  mandatory trust rules; coupling only via CLI/config/receipt.
- **Restrictions:** docs only; keep `SPEC-H61` draft until owner approves; no capability
  API implementation in this slice.
- **Completion evidence:** contract PASS with draft exemption, all references resolve.

### V1-S1 — Adaptive per-repo harness / setup + profiles (`SPEC-H59`)
```yaml
spec: SPEC-H59
acs: [AC-1, AC-2, AC-3, AC-6, AC-7]
touch: ["crates/hkit-cli/src/**", "harness/**", "docs/**", "harness.yaml"]
tests_frozen: ["crates/hkit-cli/src/*tests.rs", "harness/tests/**"]
done_when: "cargo test -p hkit-cli setup AND hkit verify --layer contract AND mise run test-all"
```
- **Alvo:** setup asks intent/stack/commands/risk/model tier/autonomy, writes nothing
  before plan confirmation; composes per-repo rules/skills/hooks/checks/profiles on
  top of the fixed floor; `frontier|middle|local` with conservative fallback; one
  `AGENTS.md` entry point.
- **Restrictions:** fixed safety floor is immutable; no frozen preset; no core
  modification; invalid config fails closed; new files <= 6, net diff <= 600 LOC;
  core stays 2 crates and <= 750L per file.
- **Completion evidence:** contract PASS + test receipts + a second-repo smoke test
  showing the same core with different craft.

### V1-S6 — CI required checks and setup (`SPEC-H64`)
```yaml
spec: SPEC-H64
acs: [AC-ci-required, AC-setup]
touch: [".github/workflows/ci.yml", "mise.toml", "docs/**"]
tests_frozen: []
done_when: "all four jobs green on a real PR AND gh pr checks shows them as required (owner-gated, E1)"
```
- **Alvo:** make `lint`/`test`/`verify`/`workshop` required rather than advisory;
  document the `mise`-only toolchain entry point.
- **Restrictions:** **blocked on E1** (GitHub Pro or public repo); no workflow that
  duplicates `mise`; no `--no-verify`; owner pushes/merges the dogfood PR.
- **Completion evidence:** `gh pr checks` output with required checks enforced.

### V1-S2 — Evolution loop, `--once` only (`SPEC-H60`)
```yaml
spec: SPEC-H60
acs: [AC-1, AC-3, AC-4, AC-5]
touch: ["data-ml/**", "crates/hkit-cli/src/**", "docs/**"]
tests_frozen: ["data-ml/tests/**"]
done_when: "cd data-ml && uv run pytest -q AND mise run test-all AND hkit verify --diff --ratchet --layer all"
```
- **Alvo:** evidence → classified, cited findings → approved proposals tested in
  shadow/A-B with rollback → redacted core-issue draft (creation opt-in after
  approval); runs are `--once` or scheduled, never a daemon.
- **Restrictions:** never edit harness core, never open a PR, no daemon, no stray
  `.md`, derived state only in `.storage/`, secret/PII redaction before issue display.
- **Completion evidence:** a `--once` run receipt linking each proposal to evidence,
  plus a negative test that a metric regression rejects the proposal.

---

## 3. Proposed order and worker assignment

| # | Slice | Why here | Pool / model |
|---|---|---|---|
| 0 | **E0** Owner decisions (E1–E3) | Unblocks S6 and the shim model | Owner, not a worker |
| 1 | **S4** Sandbox real-branch closeout | Hard gate for code mode; existing blocker | opencode free (`opencode/hy4-flash-free`) in an existing worktree; Elixir-heavy alternative: Pi/NVIDIA if available |
| 2 | **S8** AC recipes / DoD | Makes every later slice verifiable; docs-only | opencode free |
| 3 | **S5** Observability / evals | Produces the metrics S2/S7 consume | opencode free |
| 4 | **S7** Risk tiers + docs role | Depends on eval signal; keep L1 | Pi/NVIDIA for the JUDGE core, opencode free for docs |
| 5 | **S3** ADLC boundary docs | Can run in parallel with S5/S7 | opencode free |
| 6 | **S1** Adaptive harness / setup | Depends on S5 metrics for promotion | opencode free; Pi/NVIDIA for the Rust core if available |
| 7 | **S6** CI required checks | Blocked on E1; owner push required | Owner + one worker for workflow edits |
| 8 | **S2** Evolution loop | Last: depends on S1/S5/S7 evidence | Pi/NVIDIA (logic-heavy), opencode free for docs |

**Pool note:** the handoff records repeated NVIDIA timeouts on 2026-12-17 and says
opencode free "worked best recently". Default to `opencode/hy4-flash-free` for docs and
small slices; reserve Pi/NVIDIA for Elixir/JUDGE logic and split any slice that would
exceed ~70 LLM calls. opencode needs an **existing** worktree; never run a non-
`--standalone` opencode CLI command while opencode workers run.

**Merge protocol (coordinator, not this worker):** `git merge --no-ff --no-commit`,
`git status --short` first (another window commits on `basslet`), `mise run test-all`,
`hkit verify --diff --ratchet --layer all --repo .` fresh on the exact tree, then
commit with explicit paths. No auto-merge, no push, critical stays L1.

---

## 4. Open decisions for the owner

- **E1** GitHub Pro or public repo so `.github/workflows/ci.yml` can be made required
  (branch protection currently 403).
- **E2** Orca-terminal sandbox escape (`HANDOFF.md` §8): accept, restrict with a
  shim/profile for Orca terminals, or limit to the verifier role.
- **E3** Code mode outside the shim (Orca terminal / launchd) — needed for S4/S1.
- **E4** Reconcile T11 status: `HANDOFF.md` §3 vs §7 (merged vs staged merge aborted).
- **E5** Confirm worker pool after the NVIDIA timeouts; confirm whether this slot or
  `basslet` is the integration branch.
- **E6** Decide which slice, if any, is allowed to flip a spec from `draft` to `active`
  (policy: only after the slice merges **and** owner approval).

---

## 5. Paste-ready delta for `basslet/.storage/handoff/HANDOFF.md`

Add under a new `## V1 planning (2026-12-17)` section:

```markdown
## V1 planning (2026-12-17)
- V1 plan with self-contained worker specs: docs/reports/2026-12-17-v1-plan-worker-specs.md
  (8 slices S1..S8 mapped to SPEC-H59..H66, ordered S4 -> S8 -> S5 -> S7 -> S3 -> S1 -> S6 -> S2).
- All eight specs SPEC-H59..H66 remain status: draft. Flip to active only after the
  slice merges and the owner approves.
- Hard gate: V1-S4 (T11 real-branch sandbox) needs 8/8 branch=seatbelt in an Orca
  terminal with a positive control; handoff §3 vs §7 T11 status conflict must be
  reconciled before treating the OS sandbox as done.
- Owner escalations: E1 GitHub Pro/public for required checks (CI is soft-enforced),
  E2 Orca-terminal sandbox escape, E3 code mode outside shim, E5 worker pool after
  NVIDIA timeouts.
- Re-run mise run test-all + hkit verify --diff --ratchet --layer all before every merge.
```

---

## 6. Completion evidence for this task

- **Files created:** `docs/reports/2026-12-17-v1-plan-worker-specs.md` (this file) and
  `.storage/handoff/V1-PLAN-HANDOFF-DELTA.md`.
- **No build/test evidence applies:** no source file was touched; there is nothing to
  `make test` / `tsc` / `go test`. Gates were deliberately **not** re-run by this worker.
- **Invariants held:** no code implemented, no merge, no push, no PR, no sub-dispatch,
  no spec status changed, shared `basslet` handoff untouched, no Bronze writes, no
  secrets/PII introduced, `.storage/` not staged for commit.
