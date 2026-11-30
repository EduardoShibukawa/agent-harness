# ADR-H06: Stateless Progressive MCP for Project-Evolving Skills

- **Status:** Proposed (Amends `ADR-H04` Decision #1; preserves Decisions #2 and #3)
- **Date:** 2026-11-28
- **Context:**
  1. `ADR-H04` (Decision #1) rejected local *verification* MCP tools because 2025 eager-loading MCP servers bloated turn-1 context with schemas and invited *Guard-and-Go* without external `blake3` receipts.
  2. `crates/hkit-cli/src/skills.rs` statically embeds 5 global skills (`<= 60` lines each) across 3 host directories (omitting `.pi`), coupling project-specific workflow tuning to `hkit` Rust rebuilds and global `hkit install-user` rollouts.
  3. The `2026-07-28` MCP specification is stateless (eliminating session-ID drift across parallel Orca worktrees), and server-side progressive disclosure via 2 meta-tools fixes `tools/list` turn-1 overhead at `O(1)` (`<= 400` tokens) even on hosts without native tool search (`opencode`, `pi`).
  4. `egd_probe` (`feature` + `discovery`) demonstrated that optimal testing workflows are domain- and project-dependent (`egd_judicious <= 60L` + bounded fuzzing outperformed uncalibrated `egd_agent`), while confirming that voluntary prompting alone yields only `3/21` (`14.3%`) `red_green` compliance—so enforcement must remain in synchronous `hkit` hooks/CLI.
- **Decision:**
  1. **Narrow `ADR-H04` #1:** `hkit verify`, `PreToolUse`/`PostToolUse`/`Stop` hooks, and SHA/tree-hash-bound `EvidenceReceipt`s remain strictly synchronous CLI/hook code (`Degrau 0`). Verification is **never** moved into MCP.
  2. **Project-Evolving Skills via Offline `E4` + Progressive MCP (`SPEC-H36`):** `hkit` provides the portable base; each project calibrates its own `.hkit/skills/<slug>/SKILL.md` offline via `E4` (`worktree_probe.py` + `draft_pr` human review—never runtime LLM generation and never unreviewed `.storage/` instructions) and delivers them deterministically through a stateless 2-meta-tool MCP (`hkit_discover_skills`, `hkit_load_skill`) with full CLI parity.
  3. **Mandatory Promotion Gate:** Promoting `hkit-mcp` beyond pilot requires paired A/B proof across `opencode` and `pi` (`n >= 3`/arm): turn-1 `tools/list` + metadata `<= 400` tokens, `active_tokens <= static baseline`, skill recall `>= 90%`, lookup `p95 < 50ms`, and `100%` rejection of tampered/protected-path/unverified payloads.
- ## Promotion evidence required
- H35 AC-4 Phase A/B: n >= 10 reps × >= 2 models (baseline, test_after, egd_judicious, property) comparing feature + discovery metrics
- H35 AC-4 Phase B: n >= 6 paired Orca worktrees (Control vs egd_judicious Lite vs egd_judicious Lite + SPEC-H36 hkit-mcp via pilot host config)
- Measure: active_tokens, wall_sec, mutation.rs --tier3 kill rate, Gate 0/1/2 escapes, passive red_observed
- Promote ADR-H06 to Accepted only if defect escape drops >= 5% with active_tokens <= +10% and zero thrash_count/HG-STOP-UNSATISFIED regressions

---

**Consequences:** Projects evolve workflows from their own rules and outcomes without upstream `agent-harness` coupling, `crates/hkit-core` stays untouched (`<= 750L`), and the `active_candidate.json` anti-pattern remains retired.
