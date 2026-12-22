---
type: Spec
id: SPEC-R5
title: "Clave Secrets Vault — Encrypted Credentials at Runtime"
description: "Implements clave: a secrets vault that encrypts credentials and injects them into the agent runtime env at runtime. No .env files. Secret-leak gates (HG-SECRET-ARGV, HG-LAYER-API-SECRET-LEAK). MVP: import provider keys from ~/.pi/agent/auth.json and ~/.opencode/auth.json at runtime (read-only). macOS Keychain as an option. Threat model: keys never in argv, never in files inside the repo, redaction before persistence."
rag_index: false
tags: [spec, clave, secrets, vault, security, barulho-universe]
related:
  - docs/INTENT-V2.md
  - docs/vision/hkit-revamp.md
  - docs/adr/ADR-H04-verification-ux-receipts-and-anti-slop-ratchet.md
  - docs/adr/ADR-H05-os-level-bronze-jail-for-hkit-readers.md
  - docs/apps/hkit/specs/SPEC-H10-closed-bronze-shell-check.md
  - docs/apps/hkit/specs/SPEC-H40-bronze-precision.md
  - docs/apps/hkit/specs/SPEC-H59-adaptive-project-harness.md
  - docs/apps/hkit/specs/SPEC-R3-rename-hkit-to-barulho.md
  - docs/apps/hkit/specs/SPEC-R4-afina-subcommand.md
  - docs/apps/workshop/specs/SPEC-R2-rename-orchestrator-to-baixo.md
updated: 2026-12-22T00:00:00Z
horizon: V2
adrs: [ADR-H04, ADR-H05]
status: draft
acs:
  AC-1: "clave import reads ~/.pi/agent/auth.json and ~/.opencode/auth.json (read-only) and stores keys encrypted in vault; no .env files created."
  AC-2: "clave inject provides runtime env injection: `clave inject -- barulho verify ...` sets provider API keys in process env; keys never appear in argv."
  AC-3: "macOS Keychain backend option: `clave init --backend keychain` uses Keychain; default is encrypted file (`~/.clave/vault.enc`)."
  AC-4: "Secret-leak gates: HG-SECRET-ARGV blocks any secret pattern in command argv; HG-LAYER-API-SECRET-LEAK blocks secrets in hook payloads, logs, receipts, spans."
  AC-5: "Redaction before persistence: all spans, events, receipts, logs redacted via `barulho-core` redaction module before write."
  AC-6: "Keys never written to files inside the repo (Bronze read-only invariant); vault lives outside repo (`~/.clave/` or Keychain)."
  AC-7: "Threat model documented: argv leakage, file leakage, log leakage, memory dump, backup leakage — all mitigated."
  AC-8: "Grep-based AC: no secret patterns in repo (verified by `barulho verify --layer secret`); no .env files in repo."
  AC-9: "REAL verification: `clave import --source pi --dry-run` works; `clave inject -- barulho doctor --repo .` injects keys; `barulho verify --diff --ratchet --layer all --repo .` passes with secret layer."

---

# SPEC-R5 — Clave: Secrets Vault

> **Status:** draft. MVP grows from "import provider keys from `~/.pi/agent/auth.json` at runtime" (P0-6).

## 1. Context

- **clave** = "key" (secrets vault): encrypts credentials, injects at runtime, no `.env` files.
- Current state: secrets in `.env` files, `auth.json` files read directly, secret-leak gates exist (`HG-SECRET-ARGV`, `HG-LAYER-API-SECRET-LEAK`) but no vault.
- Owner requirement: **dogfood needs this first** (R5 before R2/R3/R4) — agents need provider keys at runtime without `.env` files.
- Threat model is central: keys never in argv, never in repo files, redaction before any persistence.

## 2. Threat Model

| Threat | Vector | Mitigation |
|--------|--------|------------|
| **Argv leakage** | Secrets passed as CLI args appear in `ps`, shell history, process table | **Never pass secrets in argv**; use env injection via `clave inject -- <cmd>` |
| **File leakage (repo)** | `.env`, `config.yaml`, `auth.json` committed to git | **No .env files**; vault outside repo (`~/.clave/` or Keychain); Bronze read-only blocks repo writes |
| **File leakage (vault)** | Vault file copied/backed up unencrypted | **Encrypted at rest** (age/rage or Keychain); file permissions `0600` |
| **Log/span leakage** | Hooks, OTLP spans, receipts capture secrets | **Redaction before persistence** (core redaction module); `HG-LAYER-API-SECRET-LEAK` gate |
| **Memory dump** | Process memory contains keys | **Minimize lifetime**: inject at exec, clear after use; use `secrecy` crate types |
| **Backup/sync leakage** | `~/.clave/` synced to cloud unencrypted | **Keychain backend option** (macOS); encrypted file backend uses age (passphrase-derived key) |
| **Supply chain** | Malicious dependency reads env | **Capability sandbox** (SPEC-H10, SPEC-H42): Bronze read-only, allowlist, shell policy |
| **CI/CD leakage** | Secrets in CI logs | **Redaction in CI**; `clave` not used in CI (CI uses platform secrets) |

### Non-Goals for Threat Model
- Hardware security modules (HSM), TPM, Secure Enclave — future.
- Secret rotation automation — future (manual `clave rotate` for MVP).
- Multi-user vault sharing — single-user MVP.

## 3. Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                        User Session                         │
├─────────────────────────────────────────────────────────────┤
│  clave CLI                                                    │
│  ├── import  (read-only: ~/.pi/agent/auth.json,              │
│  │            ~/.opencode/auth.json, ~/.codex/auth.json)     │
│  ├── inject  (execve with enriched env)                     │
│  ├── list    (show key names, NOT values)                   │
│  ├── get     (interactive, owner-only, redacted output)     │
│  ├── rotate  (re-encrypt with new passphrase/key)           │
│  └── doctor  (verify vault integrity, backend health)       │
├─────────────────────────────────────────────────────────────┤
│  Vault Backends                                               │
│  ├── File (default): ~/.clave/vault.enc (age encryption)     │
│  │   ├── Key: Argon2id(passphrase) -> 32 bytes               │
│  │   ├── Format: age (v1), one record per secret             │
│  │   └── Permissions: 0600, directory 0700                   │
│  └── macOS Keychain (option): `clave init --backend keychain`│
│      ├── Items: generic passwords, service="clave", account=key│
│      ├── Access: user confirmation (Touch ID / password)      │
│      └── Sync: iCloud Keychain (user choice)                 │
├─────────────────────────────────────────────────────────────┤
│  Redaction Core (barulho-core)                               │
│  ├── Patterns: sk-*, ghp_*, glpat-*, API keys, tokens, etc. │
│  ├── Applied: hook payloads, spans, receipts, logs, output  │
│  └── Gates: HG-SECRET-ARGV (argv), HG-LAYER-API-SECRET-LEAK │
└─────────────────────────────────────────────────────────────┘
```

## 4. MVP Scope (P0-6)

### 4.1 `clave import` — Read-Only Import

```bash
clave import --source pi|opencode|codex [--dry-run] [--json]
```

- **Sources** (read-only, never modified):
  - `~/.pi/agent/auth.json` — Pi agent auth (provider -> api_key)
  - `~/.opencode/auth.json` — OpenCode auth
  - `~/.codex/auth.json` — Codex auth (if exists)
- **Action**: reads source, extracts provider keys, encrypts into vault.
- **Key naming**: `<provider>_api_key` (e.g., `anthropic_api_key`, `openai_api_key`, `google_api_key`, `deepseek_api_key`).
- **`--dry-run`**: shows what would be imported, writes nothing.
- **Idempotent**: re-import updates existing keys.

### 4.2 `clave inject` — Runtime Injection

```bash
clave inject [--only <provider>...] [--except <provider>...] -- <command> [args...]
```

- **Mechanism**: `execve` the command with provider keys in environment.
- **Env var mapping**: `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GOOGLE_API_KEY`, `DEEPSEEK_API_KEY`, etc. (standard names).
- **`--only` / `--except`**: filter which keys to inject.
- **Never in argv**: keys only in child process env.
- **Example**:
  ```bash
  clave inject -- barulho verify --diff --ratchet --layer all --repo .
  clave inject --only anthropic -- barulho afina init --repo .
  ```

### 4.3 `clave init` — Vault Initialization

```bash
clave init [--backend file|keychain] [--passphrase] [--force]
```

- **File backend** (default):
  - Prompts for passphrase (or `--passphrase` from stdin/env `CLAVE_PASSPHRASE`).
  - Derives key: `Argon2id(passphrase, salt, t=3, m=64MB, p=4)`.
  - Creates `~/.clave/vault.enc` (age format), `~/.clave/salt` (random 16 bytes).
  - Permissions: `~/.clave/` `0700`, files `0600`.
- **Keychain backend** (macOS only):
  - Stores each secret as Keychain item: service=`clave`, account=`<key_name>`.
  - Access control: `kSecAttrAccessibleWhenUnlockedThisDeviceOnly`, user presence required.
  - No passphrase needed (Keychain handles encryption).
- **`--force`**: re-initializes (destroys existing vault).

### 4.4 `clave list` / `clave get` / `clave rotate`

```bash
clave list [--json]           # Shows key names only (anthropic_api_key, ...)
clave get <key>               # Interactive: prompts for passphrase/Touch ID, shows value (redacted in logs)
clave rotate [--new-passphrase]  # Re-encrypts vault with new passphrase (file backend only)
```

## 5. Integration Points

### 5.1 `barulho afina init/attach` (R4)

- During bootstrap, offers to import keys: "Import provider keys from Pi/OpenCode/Codex?"
- Runs `clave import --source pi --source opencode` (with confirmation).
- Verifies `clave inject -- barulho doctor` works after import.

### 5.2 `barulho verify --layer secret`

- Existing secret-leak layer (`HG-SECRET-ARGV`, `HG-LAYER-API-SECRET-LEAK`).
- Enhanced to use `clave` patterns for redaction.
- Fails if any secret pattern found in hook payload, span, receipt, or log.

### 5.3 Adapters (opencode_plugin.ts, pi_extension.ts)

- Adapters **do not** read `auth.json` directly.
- Instead: `clave inject -- adapter-process` or rely on env already injected by wrapper.
- `HKIT_BIN` / `BARULHO_BIN` can be wrapped: `clave inject -- barulho ...`

### 5.4 Workshop / Baixo (R2)

- `Baixo.Application` startup: optionally `clave inject` for its own provider needs.
- Event log redaction uses `barulho-core` redaction (shared).

## 6. Redaction Module (barulho-core)

- **Location**: `crates/barulho-core/src/redaction.rs` (new module).
- **Patterns** (configurable, extendable):
  - `sk-[a-zA-Z0-9]{20,}` (OpenAI)
  - `sk-ant-[a-zA-Z0-9_-]{20,}` (Anthropic)
  - `ghp_[a-zA-Z0-9]{36}` (GitHub)
  - `glpat-[a-zA-Z0-9_-]{20,}` (GitLab)
  - `xoxb-[a-zA-Z0-9-]{20,}` (Slack)
  - Generic: `api[_-]?key["']?\s*[:=]\s*["']?[a-zA-Z0-9_-]{20,}["']?`
  - Bearer tokens: `Bearer\s+[a-zA-Z0-9_-]{20,}`
- **API**: `redact(text: &str) -> String`, `redact_json(value: &serde_json::Value) -> serde_json::Value`.
- **Used by**: hook handling, OTLP span emission, receipt generation, log output, verify output.

## 7. Secret-Leak Gates (Existing, Enhanced)

| Gate | Trigger | Action |
|------|---------|--------|
| `HG-SECRET-ARGV` | Secret pattern in `argv` (any tool call) | Deny (exit 2), log redacted |
| `HG-LAYER-API-SECRET-LEAK` | Secret pattern in hook payload / span / receipt | Deny (exit 2), redact before log |
| `HG-BRONZE-READONLY` | Write attempt to Bronze sources | Deny (prevents `.env` in repo) |

## 8. Verification

### Grep-based AC
```bash
# No secret patterns in repo
barulho verify --layer secret --repo .
# Exit 0

# No .env files in repo
find . -name ".env*" -not -path "./.storage/*" -not -path "./target/*" | wc -l
# 0

# Vault outside repo
ls -la ~/.clave/
# vault.enc (or Keychain items)
```

### REAL Verification AC
```bash
# Init vault (file backend, test passphrase)
echo "test-passphrase" | clave init --backend file --passphrase

# Import from Pi (dry-run first)
clave import --source pi --dry-run
clave import --source pi

# List keys
clave list
# Shows: anthropic_api_key, openai_api_key, ...

# Inject and run
clave inject -- barulho doctor --repo .
# Runs with ANTHROPIC_API_KEY, OPENAI_API_KEY, etc. in env

# Verify secret layer
barulho verify --diff --ratchet --layer all --repo .
# Passes (no secret leaks)

# Keychain backend (macOS only)
clave init --backend keychain --force
clave import --source opencode
clave inject -- barulho verify --diff --repo .
# Works with Keychain
```

## 9. Dependencies & Priority

Per `VISION_AND_MVP.md` roadmap:
- **R1 (cavaco)** → **R5 (clave MVP)** → **R2 (baixo)** → **R3 (barulho)** → **R4 (afina)**
- **R5 is P0 for dogfood**: agents need provider keys at runtime without `.env`.
- R5 blocks R2 (baixo needs secrets for dogfood), R3 (barulho dogfood), R4 (afina bootstrap).

## 10. Tasks (for implementation phase)

| Task | Deliverable | ACs |
|------|-------------|-----|
| T01 | `clave` CLI scaffold (clap), `clave init` (file + keychain backends) | AC-1, AC-3 |
| T02 | `clave import` (pi, opencode, codex sources, read-only) | AC-1 |
| T03 | `clave inject` (execve with env, --only/--except) | AC-2 |
| T04 | `clave list|get|rotate|doctor` | AC-3 |
| T05 | Redaction module in `barulho-core` (patterns, API) | AC-4, AC-5 |
| T06 | Enhance secret-leak gates to use redaction module | AC-4, AC-5 |
| T07 | Integrate with `barulho afina init/attach` (R4) | AC-1, AC-2 |
| T08 | Integrate with adapters (opencode, pi) | AC-2 |
| T09 | Threat model doc + test vectors | AC-7 |
| T10 | REAL verification + full test suite | AC-8, AC-9 |

## 11. Non-Goals

- No secret rotation automation (manual `clave rotate` only).
- No multi-user vault sharing.
- No HSM/TPM/Secure Enclave.
- No CI/CD integration (CI uses platform secrets).
- No R1, R2, R3, R4 implementation.
