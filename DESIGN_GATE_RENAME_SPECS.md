# Design Gate — Barulho Universe Rename Specs (R2–R5)

**Target:** Write 4 rename specs (R2–R5) + update vision/roadmap/docs index (docs only, no code changes).

**Files to touch (≤ 10):**
1. `docs/apps/workshop/specs/SPEC-R2-rename-orchestrator-to-baixo.md`
2. `docs/apps/hkit/specs/SPEC-R3-rename-hkit-to-barulho.md`
3. `docs/apps/hkit/specs/SPEC-R4-afina-subcommand.md`
4. `docs/apps/hkit/specs/SPEC-R5-clave-secrets-vault.md`
5. `VISION_AND_MVP.md` (priority order + dependencies section)
6. `docs/vision/hkit-revamp.md` (create + "Naming: the Barulho universe" paragraph)
7. `docs/vision/workshop-revamp.md` (create + "Naming: the Barulho universe" paragraph)
8. `docs/INDEX.md` (add spec rows)

**Non-Goals:**
- No code changes (crates, adapters, schemas, skills, data-ml scripts, mise tasks)
- No GitHub repo rename (owner action only)
- No SPEC-R1 (cavaco) — done by another worker
- No implementation of the rename — specs only

**Deepest module plan:**
- Each spec follows existing SPEC-Hxx frontmatter format (type, id, title, description, rag_index, tags, related, updated)
- R2: covers `projects/orchestrator` → `apps/baixo`, `Workshop.*` → `Baixo.*`, `mix workshop.*` → `mix baixo.*`
- R3: covers `crates/hkit-core`/`hkit-cli` → `barulho-core`/`barulho-cli`, binary `barulho`, `hkit` alias, `HKIT_*` env vars, `hkit-*` skills/scripts → `barulho-*`
- R4: `barulho afina` subcommand (bootstrap `init/attach` + evolution `dream`, self-improvement)
- R5: `clave` secrets vault — threat model: keys never in argv, never in repo files, redaction before persistence, macOS Keychain option, import from `~/.pi/agent/auth.json` and `opencode` auth read-only
- Priority order in VISION_AND_MVP.md: R1 cavaco (now) → R5 clave MVP → R2 baixo → R3 barulho → R4 afina
- Grep-based AC: "no stale references outside docs/reports/" for each rename
- Real verification AC: renamed binary/app runs (e.g., `barulho verify --diff` + `hkit verify --diff` both work; `mix baixo.demo` runs)
