---
type: Spec
id: SPEC-R5
title: "Clave Secrets Vault — Encrypted Credentials at Runtime"
description: "Clave = runtime secret resolution, split into two phases to break the cycle with R3: phase 1 (MVP, independent of R3) is a Cavaco-side resolver (Cavaco.Secrets: env, then macOS Keychain, then read-only Pi/opencode auth files) injected into the agent process env only, plus the existing hkit secret-leak gate (HG-SECRET-ARGV incl. nvapi-); phase 2 (after R3) is the clave CLI/vault (age + Argon2id, init/inject/get) as a barulho subcommand or app. Keys never in argv/repo files/logs; redaction before persistence."
rag_index: false
tags: [spec, clave, secrets, vault, security, barulho-universe]
related:
  - docs/INTENT-V2.md
  - docs/vision/hkit-revamp.md
  - docs/adr/ADR-H04-verification-ux-receipts-and-anti-slop-ratchet.md
  - docs/adr/ADR-H05-os-level-bronze-jail-for-hkit-readers.md
  - docs/apps/hkit/specs/SPEC-H10-closed-bronze-shell-check.md
  - docs/apps/hkit/specs/SPEC-H59-adaptive-project-harness.md
  - docs/apps/hkit/specs/SPEC-R3-rename-hkit-to-barulho.md
  - docs/apps/hkit/specs/SPEC-R4-afina-subcommand.md
  - docs/apps/workshop/specs/SPEC-R2-rename-orchestrator-to-baixo.md
updated: 2026-12-22T00:00:00Z
horizon: V2
adrs: [ADR-H04, ADR-H05]
status: draft
delivery: draft
acs:
  AC-1: "Phase 1 (MVP, independent of R3): `Cavaco.Secrets` resolver in the Elixir agent (R1) resolves provider keys in order env vars -> macOS Keychain -> read-only `~/.pi/agent/auth.json` / `~/.opencode/auth.json`; no `.env` files created."
  AC-2: "Phase 1: keys are injected into the agent process env only; never in argv, repo files, or logs; redaction before persistence reuses existing hkit-core redaction."
  AC-3: "Phase 1: existing hkit secret-leak gate HG-SECRET-ARGV blocks secret patterns in argv and is extended with `nvapi-` (alongside sk-*, sk-ant-*, ghp_*, glpat-*, xoxb-*, `api_key=...`, `Bearer ...`); HG-LAYER-API-SECRET-LEAK still denies secrets in hook payloads/logs/receipts/spans."
  AC-4: "Phase 1 REAL verification: an agent (Cavaco) session resolves and uses provider keys with no `.env` present; `hkit verify --layer secret --repo .` (pre-R3 binary) exits 0; no `.env` files in repo."
  AC-5: "Phase 2 (after R3): `clave` exists as a barulho subcommand (or separate app): `init` (file `~/.clave/vault.enc`, age v1 + Argon2id, 0600/0700; or macOS Keychain `ThisDeviceOnly`), `import --source pi|opencode|codex [--dry-run]` (read-only), `inject [--only/--except <provider>] -- <cmd>`, `list` (names only), `get <key>` (redacted by default; `--reveal` TTY-only, forbidden in automation), `rotate`, `doctor`."
  AC-6: "Phase 2: `clave inject -- <cmd>` execs with provider keys in env only; keys never appear in argv; passphrase never in argv or piped literals (TTY prompt / `--passphrase-file` / `CLAVE_PASSPHRASE_FILE` / stdin fd)."
  AC-7: "Phase 2: redaction before persistence via the barulho-core redaction module (R3 deliverable) for spans/events/receipts/logs/verify output; vault lives outside repo; keys never written to repo files (Bronze read-only)."
  AC-8: "Phase 2 REAL verification: `clave init` + `clave import --source pi --dry-run` + `clave list` + `clave inject -- barulho doctor --repo .` work; `barulho verify --layer secret` finds no leaks; no `.env` files in repo (outside .storage/target); `./target/debug/barulho verify --diff --ratchet --layer all --repo .` passes with secret layer."
---

# SPEC-R5 — Clave: Secrets Vault

> **Status:** draft. **P0 for dogfood** via phase 1 (Cavaco.Secrets + hkit secret-leak gate); phase 2 (clave CLI/vault) lands after R3. Do not plan GitHub repo rename.

## 1. Context

- **Clave** (key) = resolve/inject credentials at runtime, no `.env`. Agents need provider keys without `.env` files.
- Split into two phases to break the dependency cycle with R3: **phase 1** is Cavaco-side and independent of R2/R3 (no barulho dependency; binary is still `hkit`); **phase 2** is the `clave` CLI/vault and depends on R3 (barulho subcommand + barulho-core redaction).
- Current: `.env`/auth.json read directly; leak gates exist but no resolver/vault.

## 2. Threat Model (required)

| Threat | Vector | Mitigation |
|--------|--------|------------|
| Argv leakage | secrets in CLI args -> `ps`/history | never in argv; phase 1 env-only resolver; phase 2 `clave inject -- <cmd>` sets env via execve; `get --reveal` is TTY-only/manual and forbidden in automation |
| Repo file leakage | `.env`/config committed | no `.env`; vault/resolver state outside repo; Bronze read-only gate |
| Vault file leakage | vault copied unencrypted | phase 2: encrypted at rest (age + Argon2id passphrase) or Keychain; `0600/0700` |
| Log/span/receipt leakage | hooks/OTLP/receipts capture secrets | redaction before persistence; `HG-LAYER-API-SECRET-LEAK` deny |
| Memory dump | keys in process memory | minimize lifetime; inject at exec; prefer `secrecy` types |
| Backup/sync leakage | `~/.clave/` synced to cloud | Keychain backend option (macOS, `ThisDeviceOnly`); encrypted file |
| Supply chain | dep reads env/files | capability sandbox (SPEC-H10/H42), allowlist, shell policy |
| CI leakage | secrets in CI logs | redaction in CI; CI uses platform secrets (clave not used in CI) |

Non-goals: HSM/TPM/Secure Enclave, auto-rotation, multi-user sharing.

## 3. Architecture / MVP

### Phase 1 (MVP — Cavaco-side, independent of R3)

- **`Cavaco.Secrets` resolver** (Elixir agent, R1): lookup order **env vars -> macOS Keychain -> read-only `~/.pi/agent/auth.json` / `~/.opencode/auth.json`**; resolves `<PROVIDER>_API_KEY` values at runtime.
- **Injection:** into the agent process env only; keys never written to argv, repo files, or logs; no `.env` files.
- **Redaction:** reuse existing hkit-core redaction before persistence (spans/events/receipts/logs).
- **Gate:** existing hkit secret-leak gate **HG-SECRET-ARGV**, extended with the `nvapi-` pattern (alongside `sk-*`, `sk-ant-*`, `ghp_*`, `glpat-*`, `xoxb-*`, `api_key=...`, `Bearer ...`); HG-LAYER-API-SECRET-LEAK unchanged.
- No new CLI, no vault, no barulho dependency in this phase.

### Phase 2 (after R3 — `clave` CLI/vault)

- **Form:** `barulho` subcommand (`barulho clave ...`) or separate app; `clave` alias kept for >=1 milestone.
- **Backends:** file default `~/.clave/vault.enc` (age v1, Argon2id key, 0600/0700); macOS Keychain option (`service=clave`, account=`<key>`, `kSecAttrAccessibleWhenUnlockedThisDeviceOnly`).
- **Commands:** `init [--backend file|keychain]`, `import --source pi|opencode|codex [--dry-run]` (read-only), `inject [--only/--except <provider>] -- <cmd>`, `list` (names only), `get <key>` (redacted by default; `--reveal` only to a TTY with explicit confirmation, never in argv/logs/CI; prefer `inject`), `rotate`, `doctor`.
- **Key naming/mapping:** `<provider>_api_key` -> `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GOOGLE_API_KEY`, `DEEPSEEK_API_KEY`, etc.
- **Passphrase handling:** interactive TTY prompt, `--passphrase-file <path>`, or `CLAVE_PASSPHRASE_FILE` (or a stdin fd); never passphrase in argv or piped literals (shell history/scrollback). Argon2id derives the file-backend key from passphrase+salt; Keychain backend uses OS-protected item access.
- **Redaction (barulho-core, R3 deliverable):** `redact(text)`, `redact_json(value)`; same pattern set incl. `nvapi-`; applied to hook payloads, spans, receipts, logs, verify output.

## 4. Integration

- **Phase 1:** adapters do not read auth.json directly; Cavaco resolves via `Cavaco.Secrets` (env-only injection). Baixo startup may resolve via the same module.
- **Phase 2:** R4 afina init/attach offers confirmed `clave import` (pi/opencode); `afina doctor` checks vault; adapters run under `clave inject -- ...` (or wrapper sets env); event log redaction shared via barulho-core.
- **Verify/gates:** phase 1: `hkit verify --layer secret` (pre-R3 name); phase 2: `barulho verify --layer secret`; `HG-SECRET-ARGV` / `HG-LAYER-API-SECRET-LEAK` / `HG-BRONZE-READONLY` enforced in both phases.

## 5. Verification

- **Phase 1 (pre-R3 names):**
  ```bash
  hkit verify --layer secret --repo .                                # exit 0
  find . -name ".env*" -not -path "./.storage/*" -not -path "./target/*" | wc -l   # 0
  # agent (Cavaco) session resolves keys with no .env present; mix test covers Cavaco.Secrets order + redaction
  ```
- **Phase 2 grep/secret AC:**
  ```bash
  barulho verify --layer secret --repo .                                   # exit 0
  find . -name ".env*" -not -path "./.storage/*" -not -path "./target/*" | wc -l   # 0
  ```
- **Phase 2 REAL verification (after R3):**
  ```bash
  barulho clave init --backend file        # interactive TTY prompt (or --passphrase-file <path>)
  barulho clave import --source pi --dry-run && barulho clave import --source pi
  barulho clave list                        # names only
  barulho clave inject -- barulho doctor --repo .   # keys injected via env, not argv
  ./target/debug/barulho verify --diff --ratchet --layer all --repo .
  ```

## 6. Dependencies / Tasks

Order: R1 -> **R5 phase 1 (Cavaco.Secrets + hkit gate, P0 dogfood)** -> R2 -> R3 -> **R5 phase 2 (clave CLI/vault)** -> R4. Phase 1 is independent of R2/R3; phase 2 depends on R3 (barulho subcommand + barulho-core redaction) — the cycle with R3 is broken by the split.
Phase 1 tasks: T01 Cavaco.Secrets resolver (env/Keychain/read-only auth files), T02 env-only injection + redaction reuse, T03 HG-SECRET-ARGV `nvapi-` extension, T04 threat-model tests/vectors (phase 1), T05 real verification.
Phase 2 tasks: T06 scaffold+init(file/keychain), T07 import(pi/opencode/codex), T08 inject(execve), T09 list/get/rotate/doctor, T10 redaction module in barulho-core, T11 afina integration, T12 adapter integration, T13 real verification. Non-goals: no rotation automation, no multi-user, no HSM/TPM, no CI integration.