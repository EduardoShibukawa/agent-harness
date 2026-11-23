# harness/ — the AI delivery harness (optional, not part of the submission)

**You do not need anything in this directory to run, test or review the product.**
`make run`, `make test`, `make test-all` and the product acceptance gates in `docs/atrs/` work with
`harness/` completely ignored. This directory is the tooling I (the repo's author) used to
build and review the repo *with AI agents* — it is process, not product.

## What is here

| Path | What it is |
|---|---|
| `scripts/` | Delivery-workflow CLIs: `orchestrate.py` (multi-worker wave plans), `reflect.py` (append-only feedback ledger + hotspot gate), `statechart.py` (live state-machine invariants), `verify.py` / `ui_smoke.py` (two-speed behavioral verification), `run_langfuse_eval.py` / `setup_langfuse_evals.py` (optional LLM-trace eval, deps installed on demand by `make eval-langfuse`). |
| `hooks/` | 100% TypeScript lifecycle & gate runners (`pre-commit.ts`, `pre-push.ts`, `pre-merge.ts`, `agent-hook.ts`, `install.ts`) plus the Orca trusted-worker plugin (`orca-plugin.json`, `src/`) that denies `data/` writes and gate bypasses in real time. Zero `.sh` git hooks. |
| `skills/` | The canonical agent skill descriptors (`<name>/SKILL.md`) for Claude Code and OpenCode. The `.claude/skills/` and `.opencode/skills/` copies are **generated** from here (see install below) — they are gitignored, never committed. |
| `agent-settings.json` | The canonical Claude Code hook wiring (`harness/hooks/agent-hook.ts`). `.claude/settings.json` is generated from it. |
| `governance/` | `GOV-001..005` (decisions, roadmap, SDLC trust loop, this harness's own spec, the Wave 4 hardening record with its validator verdicts) and `feedback_ledger.jsonl` (the append-only finding ledger checked by `reflect.py check --strict`). |
| `tests/` | The harness's own contract tests (GOV-004 parse, orchestrate plan gates, install idempotency). Run with `make test-tooling`; never part of `make test-all`. |
| `harness.mk` | The make targets above live here; the root `Makefile` does `-include harness/harness.mk`. |

Product-facing CLIs that look similar stay in `scripts/` at the repo root on purpose:
`reconcile_raw.py`, `route_audit.py`, `route_diff.py`, `route_frame.py`, `verify_preprod.py`,
`release.py`, `k8s_bootstrap.py`, `scale_check.py`, `serve_detached.py`.

## Why this exists

The repo was built agent-first: every wave of work was planned, gated and cross-model
reviewed. The harness is the executable record of that process — disjoint file ownership
between parallel workers, behavioral-evidence-only review, an append-only feedback ledger
with a hotspot gate, and git hooks that keep the gates honest. It stays in the repository
because it is evidence of how the product was engineered, not because the product needs it.

## Installing it (explicit, never silent)

Nothing in this harness installs itself. `make sync`, `make run` and `mise` never touch
`.git/hooks` or your agent config; `git config core.hooksPath` and existing hooks are left
alone. To opt in, from the repo root:

```bash
make harness-install     # git shims (pre-commit, pre-push) + .claude/ + .opencode/ generated config
make harness-uninstall   # removes exactly what install created (user files untouched)
make test-tooling        # the harness's own tests
```

`harness-install` is non-interactive and idempotent (running it twice is a no-op), resolves
the hooks dir with `git rev-parse --git-path hooks` (so linked worktrees and `core.hooksPath`
work), needs no network, and prints a short summary of what it wrote. If `node` is missing it
still generates the agent config and prints a warning instead of failing.
