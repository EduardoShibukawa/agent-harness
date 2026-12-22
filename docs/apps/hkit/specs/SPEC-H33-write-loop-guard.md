---
type: Spec
id: SPEC-H33
title: Bloquear loops de escrita idêntica no pre-hook
description: "O loop_guard atual cobre apenas leituras/searches (HG-LOOP-READ-3X) e o circuit breaker só conta falhas idênticas (HG-CIRCUIT-BREAKER-3X). Na sessão gemma4, 20 escritas `write` em `index.html` não foram bloqueadas: `write`/`edit` não entram em `recent`/`exact_counts`, e um `Write` OK zera o breaker via HG-POST-RESET. Especifica um contador de thrash de escrita separado, chaveado por (tool_name, target_path, content_hash), com escape e reset por verify PASS. Requer aval do owner (item 2 do closeout 2026-11-28)."
rag_index: false
tags: [spec, loop-guard, hooks, circuit-breaker, fail-closed]
related:
  - crates/hkit-core/src/loop_guard.rs
  - crates/hkit-cli/src/loop_guard_state.rs
  - crates/hkit-cli/src/verify.rs
  - crates/hkit-core/src/hook_payload.rs
  - .storage/handoff/HANDOFF.md
created: 2026-11-28T00:00:00Z
updated: 2026-11-28T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs:
  - AC-1
  - AC-2
  - AC-3
  - AC-4
  - AC-5
---

# SPEC-H33 — Guard de loop de escrita idêntica

## 1. Contexto e evidência

O `loop_guard` só rastreia leituras e buscas: `signatures_from_payload`
(`loop_guard_state.rs:347`) chama `is_read_only_tool` e ignore mutating tools,
enquanto `pre_decision` (`:425`) deriva `sigs` apenas dessas assinaturas.
O circuit breaker, por sua vez, conta **falhas idênticas**: em
`update_circuit_breaker` (`hooks.rs:194`) um `Write` OK produz
`resolved_sig = None`, emite `HG-POST-RESET` e zera
`consecutive_failures`/`last_failure_signature`/`thrash_count`.

Evidência em `/tmp/hkit_kinetix_gemma4_clean`:
- `loop_guard.json`: só 3 reads, nenhuma escrita registrada.
- `hook_events.jsonl`: 20 eventos `pre` + 20 `post` de `write` em `index.html`.
- `hook_state.json`: zerado após o último `Write` OK.

Portanto, 20 escritas repetidas não consumiram nenhum orçamento de loop e não
triparam o breaker. Esta spec fecha essa lacuna **sem** alterar o circuit
breaker de falhas: o thrash de escrita é um contador distinto, com seu próprio
rule id, escape e reset.

**Fonte do `content_hash`:** `NormalizedHookPayload` (`hook_payload.rs:124`)
não expõe conteúdo — tem `target_path`, `patch_text`, `command`, etc. O adapter
envia os args brutos em `tool_input` / `toolCall.args`
(`adapters/opencode_plugin.ts:319,328`). O hash deve ser extraído dos args
cruzados, nunca de um campo normalizado inexistente (ver AC-1).

## 2. Aceite

- **AC-1:** Novo tipo puro e Sans-IO em `crates/hkit-core/src/loop_guard.rs`:
  `WriteSignature { tool: String, path: String, content_hash: String }` com
  `WriteSignature::new(tool, path, content_hash)` e `write_signature_key(&sig)`
  (`"tool|path|hash"`). `LoopGuardState` ganha
  `#[serde(default)] write_thrash_counts: BTreeMap<String, u32>`. Nenhum campo
  novo em `NormalizedHookPayload`; nenhuma I/O no core.
- **AC-2:** Extração no CLI (`loop_guard_state.rs`):
  `write_signature_from_payload(repo, payload) -> Option<WriteSignature>`,
  ativa somente para `is_mutating_tool`. Obtém o conteúdo dos args brutos,
  nesta ordem: `patch_text` (apply_patch); `tool_input.content` / `text` (write,
  write_file, write_to_file); `new_string` / `new_str` (edit,
  replace_file_content); conteúdo serializado de `edits` (multiedit,
  multi_replace_file_content); `new_source` (notebookedit). Normaliza o path via
  `rel(repo, ...)`. Faz `blake3::hash(bytes)` (crate já dependência de ambos os
  crates). Se nenhum campo de conteúdo existir, retorna `None` (fail-open de
  detecção: nunca negar sem hash confiável).
- **AC-3:** `pre_decision` (`loop_guard_state.rs:425`) passa a, antes do ramo de
  leitura, chamar a checagem de escrita no mesmo `with_session_store`: com
  contagem `>= 3` para a mesma assinatura, nega com
  `rule_id = "HG-LOOP-WRITE-3X"`, reason `'<path>' was written 3x with identical content since your last verify/last change`, e remediation exata:
  `Run 'hkit verify --diff --repo .' to clear the loop, or write genuinely different content.`
  A cada escrita vista, incrementa o contador (inclusive na escrita que nega).
  Leituras continuam com `HG-LOOP-READ-3X` e a mesma remediation de antes.
- **AC-4:** Escape análogo a `record_deny` (`loop_guard.rs:265`): após **2**
  bloqueios consecutivos na mesma assinatura, zera o contador para `1` e remove
  assinaturas antigas do mesmo path (evita falso positivo em sessões longas).
  `reset_path` também limpa `write_thrash_counts` cujo `path` coincide; uma
  mudança real de conteúdo gera hash novo e não acumula com o antigo.
- **AC-5:** Reset por `verify` PASS: `loop_guard_state.rs` expõe
  `reset_all_write_thrash(repo)` que percorre `state_store::sessions_root(repo)`
  e zera `write_thrash_counts` em todo shard `loop_guard.json`. `verify.rs`
  chama-o nos **dois** pontos de PASS (cache-hit `:490` e run normal `:700`),
  ao lado de `reset_hook_state_on_pass`. O contador de thrash de escrita fica
  **separado** do breaker: `update_circuit_breaker` e `HG-POST-RESET` não são
  alterados.

## 3. Não-goals

- Não mexer em `NormalizedHookPayload`, `hooks.rs`, `hook_state.rs`, adapters,
  schemas ou packs. O reset do breaker continua como hoje.
- Não bloquear escritas **diferentes** no mesmo arquivo (hash distinto), nem
  escritas em paths distintos, nem impressões de primeiro/segundo write.
- Não contar escritas como leituras (orçamento de `HG-LOOP-READ-3X` inalterado).
- Não habilitar `HKIT_LOOP_SHELL`; não tocar em repositórios bronze/owner.
- Não abrir PR nem merge sem aval explícito do owner.

## 4. Design Gate (≤ 10 linhas, antes de editar)

1. **Alvo:** contador de escrita idêntica em `LoopGuardState` (core puro), não no breaker.
2. **Módulo mais profundo:** `WriteSignature` + 4 funções puras em `loop_guard.rs`; CLI só extrai hash e chama o store.
3. **Simplificação:** registrar no **pre** (como `record_deny`) — sem novo call site no post; `hook_state.rs` intacto (739L).
4. **Chave:** `(tool, path, blake3(conteúdo))`; ausência de conteúdo ⇒ `None` ⇒ sem deny.
5. **Reset:** verify PASS zera contadores em todos os shards; mudança de conteúdo troca a chave.
6. **Ambiguidade:** nenhuma — fontes de conteúdo listadas em AC-2.

## 5. Orçamento (SUBTRACTION-FIRST)

- Arquivos de produto: **3** (`loop_guard.rs`, `loop_guard_state.rs`, `verify.rs`).
- Linhas novas estimadas: **<= 140** (core ~60, CLI ~60, verify ~6), todos abaixo de 750L após `cargo fmt`.
- Nenhum arquivo novo de produto; testes em `loop_guard_state_tests.rs` e no módulo `tests` de `loop_guard.rs`.

## 6. Prova de risco

- Teste negativo: 3 writes idênticos ⇒ deny `HG-LOOP-WRITE-3X` no 3º; 2º + conteúdo diferente ⇒ allow.
- Teste de conservation: contador é por `(tool,path,hash)`; 20 writes idênticos em paths distintos não disparam.
- Teste de escape: após 2 denies, próxima chamada é permitida (count relaxado para 1).
- Teste de reset: `reset_all_write_thrash` zera shards; verify PASS chama os 2 pontos.
- canary: `HG-LOOP-READ-3X` e `HG-CIRCUIT-BREAKER-3X` continuam comreason/remediation idênticos.

## 7. Verificação obrigatória

```bash
mise run test-all
mise run ci-gate
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q
HKIT_NO_WRAP=1 hkit verify --diff --repo . | grep -q '^PASS'
```

Probe de contrato em worktree scratch (não commitar): simular 3 writes idênticos
e confirmar deny, depois mudar conteúdo e confirmar allow, depois verify PASS e
confirmar contador zerado.

## 8. Log

- 2026-12-11: AC-1..AC-5 citados por testes (`loop_guard_state_tests.rs`,
  `HG-LOOP-WRITE-3X`); T01..T03 criadas; status `active`.
