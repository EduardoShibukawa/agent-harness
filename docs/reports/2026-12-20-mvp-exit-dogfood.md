# MVP exit dogfood — 2026-12-21

## 1. Escopo

Ciclo real completo do MVP (W0/W1) executado neste repositório:

intent → design → JUDGE → task → worker → verify → escalation → PR → merge humano

com receipt, trace, resposta humana e merge gravados.

- Tarefa: `mvp-dogfood-task` (`docs/specs/SPEC-H61-orchestrator-adlc.md` §5.1)
- Intent: `mvp-dogfood-2026-12-20`
- Spec: SPEC-H61
- PR: https://github.com/EduardoShibukawa/agent-harness/pull/59
- Merge SHA: `d5cc67c5f5848b88fb40a9dbfb4026fa3924aa56`
- Dogfood commit: `d49a033fc661714ecc0da7c0eb81a79183470fdd`

## 2. Evidências

### Receipt AC

- Receipt hash: `blake3:b8cafde49aeff096476b32fdaf72bec30dbb455748a41240c53d30630dab2c4a`
- Verdict: PASS
- Tests run: 1397
- Working tree hash: `blake3:fd50c03a4a0ca1e8f4b6cc169b0330a9d9f1c357ec7767d62f33eca6548eb17e`
- Git SHA: `d49a033fc661714ecc0da7c0eb81a79183470fdd`

### Escalação humana

- Escalation ID: `6573635f6378e76ad86629df0545089be27f8b68`
- Resposta: `resume` (actor: owner)

### Trace

- Trace ID: `72665efe4ac814ee6aaba61aad377e56`
- Arquivo: `.storage/orchestrator/traces/mvp-mvp-dogfood-task.json` (6 spans)

### Métricas

| Métrica | Valor |
|---|---|
| `task_success_rate` | 1.0 |
| `escalation_packet_completeness` | 1.0 |
| `verified_change_rate` | 1.0 |
| `capability_receipt_coverage` | 0.2778 |
| `lost_ack_events` | 0.18 |
| `trace_coverage` | insufficient_data |
| `span_completeness` | 0.0 |
| `span_ok_rate` | insufficient_data |

### Evidência de mudança verificada

- `receipt_pass`: true
- `commit_is_ancestor_of_merge`: true
- `verified_change_rate`: 1.0

## 3. Status do MVP

O ciclo real completo foi concluído e gravado. Os alvos de observabilidade
(`trace_coverage` ≥ 95%, `span_completeness` 100%, 0 eventos confirmados perdidos)
ainda não foram atingidos — faltam spans reais com telemetria completa.

## 4. Próximos passos (V1 / W2)

1. Coletar spans reais com telemetria completa (SPEC-H27 E10/E11).
2. 30 primeiras tasks reais de intenção dentro dos alvos de V1.
3. Pilot de auto-merge low-risk L3 (após W2 + aprovação do owner).
4. Fechar evidências reais de H35 (runs A/B).

## 5. Artefatos

- Evidence JSON: `.storage/orchestrator/mvp_evidence.json`
- Trace: `.storage/orchestrator/traces/mvp-mvp-dogfood-task.json`
- Scripts: `.storage/orca/mvp_dogfood_cycle.exs`, `mvp_dogfood_resume.exs`, `mvp_dogfood_finalize.exs`
