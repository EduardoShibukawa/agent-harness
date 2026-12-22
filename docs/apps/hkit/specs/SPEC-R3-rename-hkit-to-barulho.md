---
type: Spec
id: SPEC-R3
title: "Rename hkit to Barulho (Rust Core/CLI)"
description: "Renames crates/hkit-core|cli -> barulho-core|cli, binary hkit -> barulho (hkit alias/symlink for >=1 milestone). HKIT_* env vars keep working as aliases. hkit-* skills and data-ml hkit-* scripts get barulho-* names. data-ml package rename optional/low priority."
rag_index: false
tags: [spec, rename, barulho, rust, cli, barulho-universe]
related:
  - docs/INTENT-V2.md
  - docs/vision/hkit-revamp.md
  - docs/adr/ADR-H01-rust-functional-core-and-polyglot-split.md
  - docs/adr/ADR-H07-multi-project-and-adaptive-harness.md
  - docs/apps/hkit/specs/SPEC-H75-hkit-dogfood-and-observability.md
  - docs/apps/hkit/specs/SPEC-R4-afina-subcommand.md
  - docs/apps/hkit/specs/SPEC-R5-clave-secrets-vault.md
  - docs/apps/workshop/specs/SPEC-R2-rename-orchestrator-to-baixo.md
updated: 2026-12-22T00:00:00Z
horizon: V2
adrs: [ADR-H01, ADR-H07]
status: draft
delivery: draft
acs:
  AC-1: "Crates renamed barulho-core/barulho-cli; binary barulho; hkit symlink/alias works for >=1 milestone; cargo build -p barulho-cli succeeds."
  AC-2: "All internal refs updated: hkit-core/cli -> barulho-core/cli, hkit_* -> barulho_*; HKIT_* -> BARULHO_* with HKIT_* read as aliases."
  AC-3: "Installed shims: ~/.local/bin/barulho primary, ~/.local/bin/hkit symlink; install-user installs both; HKIT_* env vars still recognized."
  AC-4: "data-ml: hkit-* script entry points get barulho-* names (hkit_data package rename optional/low priority); old names kept as aliases."
  AC-5: "Adapters/opencode_plugin.ts, pi_extension.ts, agent_shim.ts reference barulho binary; HKIT_BIN default barulho; HKIT_* aliases work."
  AC-6: "Skills: hkit-* renamed to barulho-* (name, file refs, command examples); old names aliased in roles.json for >=1 milestone."
  AC-7: "Grep-based AC: no stale 'hkit' refs outside docs/reports/, alias/compat code, and HKIT_* fallback handling."
  AC-8: "REAL verification: barulho verify --diff --ratchet --layer all --repo . works; hkit verify --diff --ratchet --layer all --repo . (alias) works; cargo test -q passes."
---

# SPEC-R3 — Rename hkit to Barulho

> **Status:** draft. Most invasive rename (measured 2026-12-22 on this worktree).

## 1. Context

- **Barulho** (noise) = repo + Rust core/CLI — the harness toolkit that makes itself heard.
- Current: `crates/hkit-core|cli`, binary `hkit`, `HKIT_*`, `hkit-*` skills/scripts, `data-ml/src/hkit_data/`. Target: `barulho-*` equivalents; keep `hkit` alias/symlink and `HKIT_*` env aliases for >=1 milestone.
- `data-ml` stays `data-ml`; package rename (`hkit_data` -> `barulho_data`) optional/low priority. GitHub repo rename is an owner action (not planned).

## 2. Impact (real grep numbers, 2026-12-22 worktree)

Commands run (each number labeled with its exact command):
```bash
grep -rIl hkit --exclude-dir={target,_build,deps,node_modules,.git,.storage} . | wc -l   # files containing `hkit`
grep -rIo hkit --exclude-dir={target,_build,deps,node_modules,.git,.storage} . | wc -l   # total occurrences (one line per match)
```
Result: **805 files** (first command: `grep -rIl` file count) contain `hkit`; **7819 occurrences** (second command: `grep -rIo` match count). Note: `grep -rI | wc -l` counts matching LINES, not occurrences, hence `-o` for the occurrence count. Neither number is a rename-scope file count; alias/compat lines remain during the alias period.
Key places: Rust crates (~120 files), data-ml (~80), adapters TS (~15), mise.toml, 8 skills, schemas (~5), harness configs/packs (~6), templates (3), docs/specs/vision (~50+), CI, scripts, AGENTS.md.

### 2.1 Baseline verification evidence (this branch, pre-rename)

The mandated gate was run on this worktree while writing these specs (binary from `cargo build -p hkit-cli`, already up to date):

```bash
./target/debug/hkit verify --diff --ratchet --layer all --repo .
```

Verbatim output (exit 0, 2026-12-22, branch `EduardoShibukawa/r-specs-b`, all JEV judge fixes applied — R5 phase split + grep re-measurement):

```text
PASS [blake3:c94ebc47229f]
```

## 3. Changes (all references)

- **Crates/binary:** `crates/barulho-core|cli` (`name = "barulho-core|cli"`, bin `barulho`); `~/.local/bin/barulho` primary, `hkit` symlink.
- **Env vars:** `BARULHO_*` primary; read `HKIT_*` as fallback everywhere (`BARULHO_BIN` default `barulho`, `HKIT_BIN` honored via symlink).
- **Data-ml (optional pkg rename):** entry points `hkit-*` -> `barulho-*` (`judge,medallion,redact,harness2,curate,verify,intel,hook,route`) with old console_script aliases.
- **Adapters:** `opencode_plugin.ts`, `pi_extension.ts`, `agent_shim.ts`, hook JSONs command `hkit` -> `barulho` (alias works).
- **Skills/mise:** 8 skills renamed to `barulho-*` (`roles.json` keeps old names as aliases); `barulho:*` tasks primary, `hkit:*` deprecated wrappers.
- **Docs/schemas:** update references/descriptions; keep `.harness/config.yaml` name; move/update `docs/apps/hkit/` refs in INDEX/VISION/README.

## 4. Compatibility & Verification

- **Alias (>=1 milestone):** `hkit` symlink, `HKIT_*` env fallback (indefinite), `hkit-*` skill/console_script/mise aliases, deprecation warnings.
- **Grep AC:**
  ```bash
  grep -rIl "hkit" --exclude-dir={target,_build,deps,node_modules,.git,.storage} . \
    | grep -v "docs/reports/\|alias\|compat\|deprecat\|HKIT_.*fallback" | wc -l  # 0 after rename
  ```
- **REAL verification (after implementation):**
  ```bash
  cargo build -p barulho-cli && cargo test -q
  ./target/debug/barulho verify --diff --ratchet --layer all --repo .
  ./target/debug/hkit    verify --diff --ratchet --layer all --repo .   # alias
  ```

## 5. Dependencies / Tasks

Order (VISION_AND_MVP): R1 -> R5 phase 1 (Cavaco.Secrets + hkit gate MVP) -> R2 baixo -> **R3 barulho** -> R5 phase 2 (clave CLI/vault) -> R4 afina. Depends on R2 (dogfood integration) and R5 phase 1 (secrets MVP); R5 phase 2 (clave CLI/vault) in turn depends on R3 (barulho subcommand + barulho-core redaction), so R3 does not depend on the vault.
Tasks (impl): T01 crates+workspace, T02 binary+symlink install-user, T03 env aliases, T04 data-ml entry points (+optional pkg rename), T05 adapters, T06 skills/roles, T07 mise, T08 schemas/docs/INDEX/VISION/README, T09 real verification.
