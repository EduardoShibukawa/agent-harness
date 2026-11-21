# `alti` Corpus Mining Findings (`MVP-0`)

> **Bronze Integrity:** 100% read-only over `/Users/shibuka/orca/workspaces/alti/grouper` (`git status --porcelain` clean), `~/.local/share/opencode/opencode.db` (`?mode=ro`), and `~/.claude/projects/*alti*`.

## 1. Medallion Corpus Telemetry & Filtering Yield

| Stage / Metric | Value | Notes |
| :--- | :---: | :--- |
| **Bronze Records Ingested** | `2,140` | `70` ledger + `5` governance docs + `144` `fix/revert` git commits + `1,823` OpenCode sessions + `98` Claude JSONL files |
| **Silver Valid Records** | `2,139` | UTC `Z` normalized, `131` secret/PII redactions applied (`0` canary leaks) |
| **Silver Quarantine** | `1` | `claude:b317b207-5498-4695-83e8-a231dcb2ff47` (unterminated JSON string at line 1 col 253) — exact conservation (`2140 == 2139 + 1`) |
| **Raw Sessions → Gold Signal Sessions** | `1,920 → 649` | **`66.2%` zero-pain session noise discarded deterministically** before LLM Map |
| **Gold `session_signals.parquet` Total** | `868` | `649` signal sessions + `70` ledger + `144` git commits + `5` governance docs |
| **Map → `$0` Gate → Reduce** | `16/16 → 11` | `8` from `map_a` (`cent-ai/hy4-flash-free`) + `8` from `map_b`, deduplicated into `11` reduced catalog entries (`100%` citation-verified) |

---

## 2. Top 5 Real Measured Pains (`user_harness` → Direct Input for `MVP-1`)

### 1. Hook Exit-Code, Shell-Parser & Timeout Fragility (`P0`, freq = `10`)
- **Evidence:**
  - `ledger:ACT2-HOOKS-EXIT2-01`: `"Agent hook emitted a deny decision while still exiting 0, so the host ignored it; PreToolUse now exits 2 with a JSON deny for data/ mutations and --no-verify"`
  - `ledger:ACT2-VAL-GIT-N-REGEX-01`: `"BYPASS_PATTERNS matched git flags across shell separators because \`[^\\n]*\` spans \`&&\`, \`||\`, \`;\` and \`|\`, so \`git status && sed -n 1,5p ...\` was denied as \`git ... -n\`"`
  - `ledger:ACT3-HOOK-GIT-N-01`: `"The PreToolUse hook denied \`git log -n 3\` as a --no-verify bypass because /\\bgit\\b.*\\s-n\\b/ matched -n on every git subcommand; -n means --no-verify only for \`git commit\`"`
  - `ledger:ACT2-VAL-HOOK-TIMEOUT-01`: `"PostToolUse gates spawned pytest with a 2_000ms timeout, so clean UI (~2.6 s) and deploy/ (~4.8 s) contracts ETIMEDOUT and were reported as phantom denies"`
  - `ledger:ACT2-VAL-HOOK-FAILCLOSED-01`: `"a timed-out PostToolUse/Stop gate now fails closed (exit 2, decision deny, '<reason> (timed out after <ms>ms)' plus detail on stderr) instead of passing with a warning"`
  - `claude:8bfe5ddb-de63-4df8-a52c-9b4332e7a04d`: `"blocked: git -n/--no-verify bypasses GOV-004 harness gates"` (recurs in 4 Claude sessions)
- **MVP-1 Implication:** Core driver for `hkit-core` Sans-IO hook decision logic + `hkit hook <pre|post|stop>` (`exit 2` fail-closed, proper shell segmentation/subcommand parsing, and explicit timeout remediation hints).

### 2. Ungated Staged Promotion, Missing Content-Bound Receipts & CLI Secret Exposure (`P0`, freq = `4`)
- **Evidence:**
  - `ledger:WAVE1-REVIEW-02`: `"Staged publish swapped in any gold.tmp (ungated, tampered, or after a failed gate) and the gate passed without DATA_DIR; gate now writes a content-bound receipt publish requires, fails closed without the export"`
  - `ledger:WAVE2-REVIEW-04`: `"_apply_secret passed ALTPAY_INTERNAL_TOKEN/GITHUB_TOKEN via kubectl --from-literal (visible in ps) and _run copied the full argv into BootstrapError on failure."`
  - `ledger:ACT2-RELEASE-IMMUTABLE-01`: `"Dev pushes overwrote the mutable prod-pinned tag instead of publishing an immutable per-build tag"`
- **MVP-1 Implication:** Core driver for `hkit verify --diff` issuing a **`blake3` `working_tree_hash` Evidence Receipt** enforced by `hkit hook stop`, plus PreToolUse anti-tamper & secret-argv guards.

### 3. Stale Hardcoded Model Slugs & Provider `404` Turn Failures (`P1`, `510/1,823` OpenCode sessions failed)
- **Evidence:**
  - `opencode:ses_e15025aefffehZ9vS6YBbRWaj2`: `"{\"type\": \"provider.invalid-request\", \"message\": \"Not Found\", \"status\": 404"` (also observed live during `MVP-0` Map B dispatch when `cent-ai/deepseek-v4.1-flash-free` returned `'deepseek-v4.1-flash:free' does not exist or is not available`).
- **MVP-1 Implication:** Core driver for **`hkit route`** dynamic multi-provider model discovery (`opencode models`, `pi --list-models`, `orca account list`) + `model_pools.yaml` rather than hardcoded model strings.

### 4. Blocked `sleep` Polling Loops, Worktree `.storage` Stalls & Stale-Write Conflicts (`P1`, freq = `11`)
- **Evidence:**
  - `claude:8a5e0222-e03e-4499-969b-6df30ce31109`: `"To wait for a condition, use Monitor with an until-loop"` (recurs in 6 Claude sessions)
  - `claude:f24f885e-b337-4609-b58e-f011eff228e3`: `"but you haven't granted it yet."` (2 sessions stalled on write permissions)
  - `claude:9375e764-155f-4ad8-a1a4-d447ab092d26`: `"File has been modified since read, either by the user or by a linter."` (2 sessions)
  - `opencode:ses_e0285c026ffe0a38uwoixCDyjI`: `"File not found: /Users/shibuka/orca/workspaces/alti/w7-overview-rail/.storage/wave7/design/PROPOSAL.md"`
- **MVP-1 Implication:** Core driver for `hkit attach` thin runtime adapters with **3× circuit breaker**, actionable inline hints, and disjoint worktree storage discipline.

### 5. Orchestration & Skill Boilerplate Context Overhead (`P2`, freq = `10`)
- **Evidence:**
  - `claude:8bfe5ddb-de63-4df8-a52c-9b4332e7a04d`: `"The coordinator cannot see this chat."` (recurs in 4 sessions)
  - `claude:7da2317e-206a-426c-ad1e-9e1cffe424f6`: `"This discovery stub loads the version-matched guide from the Orca executable used for this session."` (recurs in 6 sessions)
- **MVP-1 Implication:** Reinforces keeping `CLAUDE.md` `<= 80` lines and `hkit verify` silent on `PASS` / `<= 4 KB` on `FAIL`.

---

## 3. Domain-Specific (`alti_only`) & Discarded Noise (`discard`)

- **`alti_only` (kept out of `hkit` core; benchmark scenarios for V1+ only):**
  1. Copilot lexical regex routing collisions (`TurnFrame` fix, `ledger:ARCH-25`, `ledger:GOV004-TURNFRAME-01`, freq = `12`).
  2. Copilot UI drawer overflow, FX worklist sorting, ID leaks, and HTML sanitization (`ledger:ACT3-DRAWER-OVERFLOW-01`, `ledger:JUDGE-A-19`, `ledger:ARCH-37`, freq = `11`) -> future input for `V1-B` UI L0–L3 verifier.
  3. Server-side HITL draft approval & turn-receipt state machine (`ledger:ARCH-01`, `ledger:ARCH-17`, freq = `7`).
  4. ETL money-row 1% quarantine & atomic `gold.tmp` publish (`ledger:ARCH-40`, `ledger:ARCH-14`, freq = `6`) -> future input for `V1-B` `verify_etl.py`.
  5. Jev billing hold expiry (`ledger:PHASE1-EVAL-C1`, freq = `5`) and `src.copilot` worktree import tracebacks (`claude:9375e764-155f-4ad8-a1a4-d447ab092d26`, freq = `3`).
- **`discard`:** `1,271` zero-pain sessions (`66.2%`), Claude auto-titling prompts, uncorroborated singletons, and `<ta[REDACTED_API_KEY]>` wrapper-tag artifact (`claude:6229eca1-ba81-4c08-83c5-d8bade85ca25`).
