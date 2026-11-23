# `V2` Self-Improvement Loop Findings & Before/After Proof

> **Bronze Integrity:** 100% read-only over `/Users/shibuka/orca/workspaces/alti/grouper`, `~/.local/share/opencode/opencode.db` (`?mode=ro`), and `~/.claude/projects/*alti*` (`git -C /Users/shibuka/orca/workspaces/alti/grouper status --porcelain` = `0` lines).

## 1. Graduation Trigger Proof (`>= 200` Real Routed Sessions)

| Gold Table | Rows / Total Sessions | Checksum (`count`, `sum_hash`) | Key Observed Metrics |
| :--- | :---: | :---: | :--- |
| `.storage/medallion/gold/routing_outcomes.parquet` | `39` rows / `1,920` sessions | `(39, 361853996855519567675)` | **Does NOT meet the `>= 200` labeled `routing_outcomes` trigger** (39 rows); the 1,920 sessions were mined, but only 39 rows carry labels. Aggregates `(model_slug, agent)` hit rates in `[0, 10000]` bps |
| `.storage/medallion/gold/co_change_pairs.parquet` | `2,457` pairs | `(2457, 22862801155835202536535)` | Mined read-only from `alti/grouper` `fix`/`revert` commits (skipping `> 25`-file merges) |

### Top Observed `routing_outcomes` Signals
- `cent-ai/hy4-flash-free` (`opencode`): `139` sessions, `118` success, `21` failed, `16` HTTP-404/not-found matches, `avg_pain_score = 19.85`, `avg_thrash_count = 3.47`, **`hit_rate_bps = 8489`**, `recommended_pool = bulk_coder`.
- `cent-ai/deepseek-v4.1-flash-free` (`opencode`): `1,595` sessions, `1,112` success, `483` failed, `1` HTTP-404 match, `avg_pain_score = 2.09`, **`hit_rate_bps = 6972`**, `recommended_pool = bulk_coder`.
- `claude` (`claude`): `97` sessions, `82` success, `15` failed, `5` HTTP-404 matches, `avg_pain_score = 9.99`, **`hit_rate_bps = 8454`**, `recommended_pool = frontier_reasoner`.
- `cent-ai/qwen3.8-flash-free` (`opencode`): `16` sessions, `9` success, `7` failed, **`hit_rate_bps = 5625`**, `recommended_pool = bulk_coder`.

## 2. Before / After Proof: `hkit route --pool bulk_coder`

| Metric | Before (`a88b244`) | After (`a3b113b`) |
| :--- | :--- | :--- |
| **`primary`** | `ollama/deepseek-coder-v2:16b` | **`cent-ai/hy4-flash-free`** |
| **`fallback`** | `ollama/deepseek-r1:32b` | **`opencode/hy4-flash-free`** |
| **`candidates_considered`** | `880` | `880` |
| **Root Cause Fixed** | `classify_discovered_model` scored `"coder"` at `tier=3` and `"flash"` at `tier=2`, ignoring `hy4` `$0` cloud priority and `hit_rate_bps`. | `hkit-core` adds `hit_rate_bps: Option<u16>` + `is_hy4` / `hy4_provider_rank` / `is_cloud_free` comparator; `hkit-cli` normalizes `hy4` to `tier >= 3` and enriches `hit_rate_bps` from `routing_outcomes.parquet`. |

## 3. Escalate-Only System-1 Policy & `hkit curate`

- **`evaluate_escalation_policy`** (`crates/hkit-core/src/lib.rs`): strictly `escalate_only` — escalates `FastScout -> BulkCoder` or `BulkCoder -> FrontierReasoner` when `consecutive_failures >= 2`, `diff_files_count > 6`, or `touches_security_or_schema == true`, and **never** downgrades `FrontierReasoner` or `ArchReviewer`.
- **`evaluate_curation_hotspot` + `hkit curate`**: flags Token Tax hotspots (`pain_score >= 100 || rework_count >= 10 || file_lines > 800`) as `HG-CURATE-HOTSPOT` for human-reviewed refactoring (auto-merge prohibited). Running `./target/release/hkit curate --repo /Users/shibuka/orca/agent-harness` surfaces both Bronze `alti` module hotspots and local oversized files (`lib.rs` 1,640 lines, `main.rs` 1,464 lines, `medallion.py` 1,358 lines) alongside healthy files (`test_medallion.py` 307 lines, `pi_extension.ts` 32 lines -> `HG-CURATE-OK`).

## 4. Cross-Model Subtraction-First Audit (`Gate 0/1/2`)
- **Delegated `$0` Implementation:** `V2.1` (`1d5e8f8`, `ctx_8ccd17a65e34`) and `V2.2` (`a3b113b`, `ctx_38b5a509ecbd`) were both implemented end-to-end by `opencode` workers running `cent-ai/hy4-flash-free`.
- **Gate 0/1 & Zero Bloat:** Strictly 2 Rust crates (`hkit-core`, `hkit-cli`), 1 Python module (`medallion.py`), `CLAUDE.md` kept at `30` lines (`<= 80`), `0` suppressions (`suppression_count=0`), `0` `unwrap`/`expect`/`panic`/`unsafe`.
- **Gate 2 & Mutation Sanity Check:** `16/16` real tests pass (`10` Rust unit tests + `6` Python invariant/contract tests). Mutating `ModelPool::FastScout => ModelPool::BulkCoder` to `ModelPool::FastScout => ModelPool::FastScout` in `evaluate_escalation_policy` killed `cargo test -p hkit-core` (`MUTATION_EXIT=101`) before restoration.
