---
type: Spec
id: SPEC-R5
title: "Clave Secrets Vault — Encrypted Credentials at Runtime"
description: "Clave = secrets vault: encrypts credentials and injects into agent runtime env at runtime. No .env files. Secret-leak gates (HG-SECRET-ARGV, HG-LAYER-API-SECRET-LEAK). MVP: import provider keys from ~/.pi/agent/auth.json and ~/.opencode/auth.json at runtime (read-only). macOS Keychain option. Threat model: keys never in argv, never in repo files, redaction before persistence."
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
acs:
  AC-1: "`clave import` reads ~/.pi/agent/auth.json and ~/.opencode/auth.json (read-only) and stores keys encrypted in vault; no .env files created."
  AC-2: "`clave inject -- <cmd>` execs with provider keys in env; keys never appear in argv."
  AC-3: "macOS Keychain backend option (`clave init --backend keychain`); default encrypted file `~/.clave/vault.enc` (0600, dir 0700)."
  AC-4: "Secret-leak gates: HG-SECRET-ARGV blocks secret patterns in argv; HG-LAYER-API-SECRET-LEAK blocks secrets in hook payloads/logs/receipts/spans."
  AC-5: "Redaction before persistence: spans/events/receipts/logs redacted via barulho-core redaction module before write."
  AC-6: "Keys never written to files inside repo (Bronze read-only); vault lives outside repo (~/.clave/ or Keychain)."
  AC-7: "Threat model documented: argv/file/log leakage, memory dump, backup/sync, supply chain, CI leakage — each mitigated."
  AC-8: "Grep-based AC: `barulho verify --layer secret` finds no leaks; no .env files in repo (outside .storage/target)."
  AC-9: "REAL verification: `clave import --source pi --dry-run` works; `clave inject -- barulho doctor --repo .` runs; `barulho verify --diff --ratchet --layer all --repo .` passes with secret layer."
---

# SPEC-R5 — Clave: Secrets Vault

> **Status:** draft. **P0 for dogfood** (MVP: import provider keys from `~/.pi/agent/auth.json` at runtime). Do not plan GitHub repo rename.

## 1. Context

- **Clave** (key) = encrypt credentials, inject at runtime, no `.env`. Agents need provider keys without `.env` files.
- Depends on R1 (agent exists) for full dogfood; blocks R2/R3/R4 dogfood. Current: `.env`/auth.json read directly; leak gates exist but no vault.

## 2. Threat Model (required)

| Threat | Vector | Mitigation |
|--------|--------|------------|
| Argv leakage | secrets in CLI args -> `ps`/history | never in argv; `clave inject -- <cmd>` sets env via execve; `get --reveal` is TTY-only/manual and forbidden in automation |
| Repo file leakage | `.env`/config committed | no `.env`; vault outside repo; Bronze read-only gate |
| Vault file leakage | vault copied unencrypted | encrypted at rest (age + Argon2id passphrase) or Keychain; `0600/0700` |
| Log/span/receipt leakage | hooks/OTLP/receipts capture secrets | redaction before persistence; `HG-LAYER-API-SECRET-LEAK` deny |
| Memory dump | keys in process memory | minimize lifetime; inject at exec; prefer `secrecy` types |
| Backup/sync leakage | `~/.clave/` synced to cloud | Keychain backend option (macOS, `ThisDeviceOnly`); encrypted file |
| Supply chain | dep reads env/files | capability sandbox (SPEC-H10/H42), allowlist, shell policy |
| CI leakage | secrets in CI logs | redaction in CI; CI uses platform secrets (clave not used in CI) |

Non-goals: HSM/TPM/Secure Enclave, auto-rotation, multi-user sharing.

## 3. Architecture / MVP

- **Backends:** file default `~/.clave/vault.enc` (age v1, Argon2id key, 0600/0700); macOS Keychain option (`service=clave`, account=`<key>`, `kSecAttrAccessibleWhenUnlockedThisDeviceOnly`).
- **Commands:** `clave init [--backend file|keychain]`, `import --source pi|opencode|codex [--dry-run]` (read-only), `inject [--only/--except <provider>] -- <cmd>`, `list` (names only), `get <key>` (redacted by default; `--reveal` only to a TTY with explicit confirmation, never in argv/logs/CI; prefer `inject`), `rotate`, `doctor`.
- **Key naming/mapping:** `<provider>_api_key` -> `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GOOGLE_API_KEY`, `DEEPSEEK_API_KEY`, etc.
- **Passphrase handling:** interactive TTY prompt, `--passphrase-file <path>`, or `CLAVE_PASSPHRASE_FILE` (or a stdin fd); never passphrase in argv or piped literals (shell history/scrollback). Argon2id derives the file-backend key from passphrase+salt; Keychain backend uses OS-protected item access.
- **Redaction (barulho-core):** `redact(text)`, `redact_json(value)`; patterns `sk-*`, `sk-ant-*`, `ghp_*`, `glpat-*`, `xoxb-*`, generic `api_key=...`, `Bearer ...`; applied to hook payloads, spans, receipts, logs, verify output.

## 4. Integration

- **R4 afina init/attach:** offers confirmed `clave import` (pi/opencode); `afina doctor` checks vault; no `.env` written.
- **Verify/gates:** `barulho verify --layer secret` uses redaction patterns; existing `HG-SECRET-ARGV` / `HG-LAYER-API-SECRET-LEAK` / `HG-BRONZE-READONLY` enforced.
- **Adapters/baixo:** adapters do not read auth.json directly; run under `clave inject -- ...` (or wrapper sets env). Baixo startup may use clave inject; event log redaction shared via barulho-core.

## 5. Verification

- **Grep/secret AC:**
  ```bash
  barulho verify --layer secret --repo .                                   # exit 0
  find . -name ".env*" -not -path "./.storage/*" -not -path "./target/*" | wc -l   # 0
  ```
- **REAL verification (after implementation):**
  ```bash
  clave init --backend file                 # interactive TTY prompt (or --passphrase-file <path>)
  clave import --source pi --dry-run && clave import --source pi
  clave list                                 # names only
  clave inject -- barulho doctor --repo .   # keys injected via env, not argv
  ./target/debug/barulho verify --diff --ratchet --layer all --repo .
  ```

## 6. Dependencies / Tasks

Order: R1 -> **R5 (P0 dogfood)** -> R2 -> R3 -> R4. Tasks (impl): T01 scaffold+init(file/keychain), T02 import(pi/opencode/codex), T03 inject(execve), T04 list/get/rotate/doctor, T05 redaction module in barulho-core, T06 enhance leak gates, T07 afina integration, T08 adapter integration, T09 threat-model tests/vectors, T10 real verification. Non-goals: no rotation automation, no multi-user, no HSM/TPM, no CI integration.
