# Wave 5 — Dogfooding Automático (`W5-DOGFOOD`), `V1-A` LSP/JIT, Router Executável & Medallion Multi-Projeto

> **Base & Integridade Bronze RO:** Construído sobre `main @ ce7df50` com zero alterações em `/Users/shibuka/orca/workspaces/alti/grouper` (`git status --porcelain` = `0` linhas), `opencode.db` (`?mode=ro`), `~/.claude/projects/*`, `~/.gemini/antigravity-cli/brain/*` e `~/.pi/agent/sessions/*`.

## 1. Resumo das 4 Entregas (W5.1 – W5.4)

- **W5.1 (`W5-DOGFOOD`: Adaptador Antigravity Nativo + `install-user` + `init` + Fix `plugins/`):**
  - `adapters/antigravity_hooks.json` (`35L`) + `--host <auto|standard|antigravity>` e `--require-harness-yaml` em `crates/hkit-cli/src/hook.rs` (`638L`) + `should_agy_stop_continue` em `crates/hkit-core/src/hooks.rs` (`642L`).
  - Lê `stdin` uma única vez, resolve `cwd`/`workspacePaths` subindo até `harness.yaml`, persiste bloqueios `PreToolUse` em `.storage/hook_state.json` (`total_denies`/`recent_denies`), e em `Stop` só retorna `continue` quando `terminationReason == "NO_TOOL_CALL" && !continuationActive && tree_dirty`.
  - `hkit install-user` / `uninstall-user` instalados ao vivo: `~/.gemini/config/hooks.json` preservou `['hkit', 'orca-status']`; `~/.config/opencode/plugins/hkit.ts` (`43L`, plural `plugins/`) e `~/.pi/agent/extensions/hkit.ts` (`47L`) instalados e gated por `harness.yaml`.
  - Smoke ao vivo sem `harness.yaml` (`/tmp/no-harness-repo`): no-op em `5.56ms` (`pre`), `3.49ms` (`post`), `3.25ms` (`stop`), todos `exit 0` (`allow`/`{}`). Smoke com `harness.yaml`: `PreToolUse` `write_file` em `alti/grouper` -> `deny`, `read_file` -> `allow`, `Stop` (`continuationActive: true` / `USER_CANCELED`) -> `allow`.
  - `hkit init` + `attach`/`detach`/`doctor` atualizados para `.opencode/plugins/hkit.ts` e `.agents/hooks.json`.

- **W5.2 (`V1-A` LSP/Code-Intel + JIT Delta & Hardening `verify.rs`):**
  - `crates/hkit-core/src/intel.rs` (`396L`): codec LSP `Content-Length`, builders JSON-RPC, parsers de `publishDiagnostics`/`documentSymbol` e formatador `format_jit_context` (`<= 4096` bytes UTF-8 safe).
  - `crates/hkit-cli/src/intel.rs` (`480L`): probe sob demanda para `rust-analyzer` (timeout `2500ms` + `child.kill()`), fallback determinístico (`lsp: fallback:static`), diagnósticos `ruff`, hotspots de `co_change_pairs.parquet`, escrita de `.storage/jit_context.json` (`5,248` bytes no smoke) e refresh no `PostToolUse`.
  - `crates/hkit-cli/src/verify.rs` (`644L`): trilha append-only `.storage/receipts/history.jsonl`, descoberta 1-nível de `pyproject.toml`/`tsconfig.json`, `harness.yaml`+`packs/` como diff compartilhado, e `--layer api` em `.py`/`.rs` com correção (`011bfa1`) evitando falsos positivos em `f"Bearer {self...}"` / palavras comuns.

- **W5.3 (Router Executável + PAYG Guard + Medallion Multi-Projeto):**
  - `crates/hkit-core/src/{route.rs (648L), quota.rs (650L)}` + `crates/hkit-cli/src/route.rs` (`544L`): removidos `is_hy4`/`hy4_provider_rank` hardcoded e duplicata `load_language_packs`; adicionado `runtime`, guard `is_unverified_payg` e `--free-only`/`--runtime`; dogfooding declarativo em `harness.yaml` (`routing_overrides.pool_models.bulk_coder: cent-ai/deepseek-v4.1-flash-free`):
    - `hkit route --pool bulk_coder --repo .` -> `cent-ai/deepseek-v4.1-flash-free` (`primary_runtime: "opencode"`, fallback `cent-ai/gpt-6-luna-free`, `548` candidatos, `37` por cota)
    - `hkit route --pool frontier_reasoner --exclude-family anthropic --repo .` -> `antigravity/gemini-4-neon` (`79%`, `primary_runtime: "orca"`, `506` candidatos)
    - `hkit route --pool vision_judge --repo .` -> `antigravity/claude-opus` (`0%`, `primary_runtime: "orca"`, `365` candidatos)
    - `hkit route --pool bulk_coder --free-only --runtime opencode --repo .` -> `cent-ai/deepseek-v4.1-flash-free` (`25` candidatos)
  - `data-ml/src/hkit_data/{connectors.py (679L), medallion.py (534L), reporting.py (697L)}`: conectores parametrizados por `project_filter`/`all_projects`, `run --repo-dir`, ingestão de `receipts/history.jsonl`.
  - Medallion 2× ao vivo (`alti` + `hkit`): `bronze_ingested: 2237 == silver_rows: 2236 + quarantine_rows: 1` (`conservation_ok: true`), `silver_checksum: {count: 2236, sum_hash: "20538454278849717035235"}` e `gold_checksum: {count: 947, sum_hash: "8794826974915389131586"}` byte-idênticos `2×`.
  - Dogfooding multi-projeto (`--repo-dir .. --project-filter agent-harness`): `bronze_ingested: 72 == silver_rows: 72 + quarantine_rows: 0`, `63` sessões -> `55` sessões de sinal, `10` routing outcomes, `6` module health, `4` co-change pairs.

- **W5.4 (Smoke Real `alti` + Binário Global + Auditoria & Mutações):**
  - Worktree descartável `/tmp/alti-hkit-w5-smoke` (`HEAD a944551`): `hkit init` (`exit 0`; 2ª execução `exit 1`), `hkit attach` (`.opencode/plugins/hkit.ts` + `.agents/hooks.json`), `hkit doctor` (`status: "ok"`), `hkit verify --diff --layer api` -> **`PASS [blake3:3948e2917007]`**, `hkit hook pre --tool Write --path data/bronze.csv` -> `exit 2`, `hkit detach` + remoção -> **`ALTI_STATUS_COUNT=0`**.
  - Release instalado em `/Users/shibuka/.local/bin/hkit`.

## 2. Orçamento, Auditoria Cross-Model (Gate 0/1/2) & Mutações

| Verificação | Resultado |
| :--- | :--- |
| Rust (`cargo fmt`, `clippy -D warnings`, `cargo test`) | `42/42` PASS (`27` `hkit-core` + `15` `hkit-cli`), `2` crates, `0` `#[allow(` |
| Python (`ruff format --check`, `ruff check`, `pytest -q`) | `11/11` PASS (`53/53` total), `0` `# noqa` / `# type: ignore` |
| Limite `.rs` (`<= 650L` formatado) | Core: `config 620`, `hooks 642`, `intel 396`, `lib 555`, `quota 650`, `route 648`, `verify 404`; CLI: `config 568`, `hook 638`, `intel 480`, `main 604`, `route 544`, `verify 644` |
| Limite `.py` (`150..=750L` formatado) & `CLAUDE.md` | `connectors 679`, `medallion 534`, `reporting 697`, `test_medallion 748`; `CLAUDE.md 31`; adapters `21..=47` |
| Delegação `$0` + Auditoria Cross-Model | Workers `opencode/cent-ai/deepseek-v4.1-flash-free` (`434d704`, `84a5e98`, `d0004e1`, `4bc4f78`); Auditor `opencode/beam-free` (`ctx_e69a7328637a`: Gate 0/1/2 `PASS`, `0` findings) |
| Mutações Dirigidas (W5.1 / W5.3 / W5.2) | `hooks.rs` (`test_agy_stop`) -> `101`; `route.rs` (`test_unverified_payg`) -> `101`; `intel.rs` (`test_lsp_frame`) -> `101` |
