# Wave 4 — Portabilidade (`harness.yaml`), Quota Router Vivo, Medallion AGY/Pi & Smoke no `alti`

> **Base & Integridade Bronze RO:** Construído sobre `main @ 03575d7` com zero alterações em `/Users/shibuka/orca/workspaces/alti/grouper` (`git status --porcelain` = `0` linhas), `opencode.db` (`?mode=ro`), `~/.claude/projects/*`, `~/.gemini/antigravity-cli/brain/*` e `~/.pi/agent/sessions/*`.

## 1. Resumo das 4 Entregas (W4.1 – W4.4)

- **W4.1 (`harness.yaml` + `schemas/harness_config.schema.json` + `hkit doctor`):**
  - Schema Draft 2020-12 estrito (`additionalProperties: false`) e parser/validador Sans-IO fail-closed em `crates/hkit-core/src/config.rs` (`620L`), integrado em `crates/hkit-cli/src/config.rs` (`276L`), `hook.rs` (`309L`), `verify.rs` (`640L`), `route.rs` (`567L`).
  - `hooks.rs` corrigido para matching por fronteira de segmento (`data/` bloqueia `data/bronze.csv` e `rm -rf data/raw.parquet` sem bloquear `data-ml/` ou `metadata.json`), além de proteger `.gemini/antigravity-cli/brain` e `.pi/agent/sessions` por padrão.
  - Dogfooding ativo via `harness.yaml` na raiz do `agent-harness` (`31` linhas).

- **W4.2 (Quota Router Vivo + Cross-Model `--exclude-family` + `vision_judge`):**
  - `crates/hkit-core/src/quota.rs` (`629L`) parseia `orca account list --json` (11 providers), resolve buckets granulares de `rateLimits.antigravity.buckets[]` (`Gemini 4 Argon` 100% excluído; `Gemini Models` 84% e `Claude and GPT models` 0% preservados), exclui `claude` (98% >= 90%), `codex` (100% >= 90%) e providers `unavailable` (`opencode-go`, `gemini`, `kimi`, `minimax`, `grok`, `cursor`, `zcode`, `muse`).
  - `crates/hkit-cli/src/route.rs` usa cache `.storage/quota_cache.json` (TTL `120s`) + `--quota-json` determinístico, enriquece `supports_vision` via `pi --list-models` e emite `RoutingDecision` JSON:
    - `--pool bulk_coder --repo .` -> `cent-ai/hy4-flash-free` (`fallback: opencode/hy4-flash-free`, `850` candidatos, `excluded_by_quota: 37`)
    - `--pool frontier_reasoner --exclude-family anthropic --repo .` -> `opencode/gpt-6.2-sol` (`fallback: antigravity/gemini-4-neon`, `788` candidatos, `excluded_by_quota: 34`, `excluded_by_family: 65`)
    - `--pool vision_judge --repo .` -> `opencode/claude-fable-5-2` (`fallback: openai/gpt-5.4`, `458` candidatos, `excluded_by_quota: 15`)

- **W4.3 (Conectores Bronze RO AGY + Pi + Telemetria `hkit`):**
  - `data-ml/src/hkit_data/connectors.py` (`621L`) centraliza os 5 conectores RO: OpenCode (`1832`), Claude (`97` + `1` quarantine), Antigravity flat + nested (`76` em `agy_session`), Pi (`2` em `pi_session`) e telemetria `hkit` (`1` em `hkit_receipt`).
  - Redação de `sk-`, `ghp_`, `Bearer`, `api_key=/token=/cookie:`, e-mail e blobs `>256` chars garantida em Silver, Quarantine e Gold (`0` vazamentos no canário).
  - Conservação exata e idempotência `2×` verificadas ao vivo em `.storage/medallion/manifest.json`:
    - `bronze_ingested: 2228 == silver_rows: 2227 + quarantine_rows: 1` (`conservation_ok: true`)
    - `silver_checksum`: `{count: 2227, sum_hash: "20448548970624020697192"}` (idêntico 2×)
    - `gold_checksum`: `{count: 939, sum_hash: "8706878850575388936623"}` (idêntico 2×)

- **W4.4 (Smoke Real no `alti` em Worktree Descartável + Reinstalação `~/.local/bin/hkit`):**
  - Executado em worktree isolada `/tmp/alti-hkit-w4-smoke` (`detached HEAD a944551`):
    - `hkit attach /tmp/alti-hkit-w4-smoke` (`exit 0`, preserva `harness.yaml`)
    - `hkit doctor --repo /tmp/alti-hkit-w4-smoke` (`exit 0`, `status: "ok"`)
    - `hkit hook pre --tool Write --path data/bronze.csv` e `rm -rf data/raw.parquet` -> `exit 2` (`HG-BRONZE-READONLY`); `git status` -> `exit 0` (`HG-PRE-OK`)
    - `hkit route` (`bulk_coder`, `frontier_reasoner --exclude-family anthropic`, `vision_judge`) respeitando cotas vivas
    - `hkit verify --diff --layer api --repo /tmp/alti-hkit-w4-smoke` -> `PASS [blake3:e3ba346ac50e]`
    - `hkit detach /tmp/alti-hkit-w4-smoke` + `git worktree remove --force /tmp/alti-hkit-w4-smoke` -> **`ALTI_STATUS_COUNT=0`**
  - Release recompilado e instalado em `/Users/shibuka/.local/bin/hkit`.

## 2. Orçamento de Código, Auditoria Cross-Model & Mutações

| Verificação | Resultado |
| :--- | :--- |
| Rust (`cargo fmt`, `clippy -D warnings`, `cargo test`) | `29/29` PASS (`22` `hkit-core` + `7` `hkit-cli`), `2` crates, `0` `#[allow(` |
| Python (`ruff format --check`, `ruff check`, `pytest -q`) | `9/9` PASS (`38/38` total), `0` `# noqa` / `# type: ignore` |
| Limite de linhas `.rs` (`<= 650L` formatado) | `config.rs` `620`, `hooks.rs` `622`, `lib.rs` `539`, `quota.rs` `629`, `route.rs` `621`, `verify.rs` `396`; CLI: `config.rs` `276`, `hook.rs` `309`, `main.rs` `573`, `route.rs` `567`, `verify.rs` `640` |
| Limite de linhas `.py` (`150..=750L` formatado) | `connectors.py` `621`, `medallion.py` `523`, `reporting.py` `687`, `test_medallion.py` `656` |
| Delegação `$0` + Revisão Cross-Model (Gate 0/1/2) | Workers `cent-ai/hy4-flash-free` (`0655950`, `af0c0ec`); Auditoria `opencode/beam-free` (`gate0=true, gate1=true, gate2=true, verdict=PASS, findings=none`) |
| Mutações (W4.1 / W4.2 / W4.3) | `config.rs` `version != 2` -> `exit 101`; `quota.rs` `max_pct > 100` -> `exit 101`; `medallion.py` bypass `_SECRETS` -> `exit 1` |
