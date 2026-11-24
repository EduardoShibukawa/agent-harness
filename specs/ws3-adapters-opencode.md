# WS3a: opencode Adapter OTel

> **Status (2026-11): implemented (differently from the sketch below, matching the
> WS3b precedent).** No `@opentelemetry/*` dependencies: the opencode plugin runtime
> does not ship them, so `adapters/opencode_plugin.ts` emits OTLP/HTTP JSON spans
> directly (same pattern as `pi_extension.ts`), best-effort, never affecting hook
> decisions. Spans: `agent.task` (root, per session) and `tool.call` per tool call,
> with `hook.pre`/`hook.post` events and `hkit.decision` (allow|deny). Honors
> `TRACEPARENT`/`TRACESTATE`, `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` (default
> `http://localhost:4318/v1/traces`), `HKIT_OTEL_JSONL` (file sink), `ORCA_AGENT`,
> `ORCA_RUN_ID`, `ORCA_WORKSPACE_ID`, `HKIT_BIN` (hkit path override, used by tests).
> Contract tests: `adapters/opencode_plugin.test.ts` (10/10 pass).
> Audit fix: on `session.step.ended`/`session.step.failed`, even when token counts
> are absent/non-numeric, the active `llm.call` span for the `assistantMessageID`
> is stamped with `endTimeUnixNano` without overwriting token counts. Also emits
> a valid 16-hex `spanId` on `resource.profile`/`hkit.verify` spans.
> The sketch below is kept for reference; the `@opentelemetry/*` dependency plan was
> not adopted.

## Objetivo
- adapters/opencode_plugin.ts: adicionar @opentelemetry/sdk-node
- Instrumentar: tool.execute.before/after, session.idle, LLM calls
- Exportar para collector sidecar (OTLP HTTP localhost:4318)
- Propagar TRACEPARENT/TRACESTATE do env

## Contexto
- Plugin opencode carrega em: `/Applications/Orca.app/Contents/Resources/app.asar.unpacked/out/shared/agent-launch/plugins/opencode/`
- Adapter do agent-harness: `/Users/shibuka/orca/workspaces/agent-harness/squid/adapters/opencode_plugin.ts`

## Arquivos a modificar
- adapters/opencode_plugin.ts (instrumentação OTel)
- package.json (dependências: @opentelemetry/api, @opentelemetry/sdk-node, @opentelemetry/exporter-trace-otlp-http, @opentelemetry/resources, @opentelemetry/semantic-conventions)
- tsconfig.json (se necessário)

## Implementação

### 1. Inicialização OTel (no topo do plugin)
```typescript
import { NodeTracerProvider } from '@opentelemetry/sdk-trace-node';
import { OTLPTraceExporter } from '@opentelemetry/exporter-trace-otlp-http';
import { Resource } from '@opentelemetry/resources';
import { SemanticResourceAttributes } from '@opentelemetry/semantic-conventions';
import { trace, context, SpanStatusCode } from '@opentelemetry/api';

// Configura provider com resource attributes
const provider = new NodeTracerProvider({
  resource: new Resource({
    [SemanticResourceAttributes.SERVICE_NAME]: 'agent.opencode',
    'orca.worktree': process.env.ORCA_WORKSPACE_ID || 'unknown',
    'orca.run_id': process.env.ORCA_RUN_ID || 'unknown',
  }),
});

// Exporter para collector sidecar
const exporter = new OTLPTraceExporter({
  url: process.env.OTEL_EXPORTER_OTLP_TRACES_ENDPOINT || 'http://localhost:4318/v1/traces',
});

provider.addSpanProcessor(new SimpleSpanProcessor(exporter));
provider.register();

const tracer = trace.getTracer('opencode-adapter', '0.1.0');
```

### 2. Propagação de Contexto (W3C TraceContext)
```typescript
// Extrai traceparent/tracestate do env
function extractContext(): context.Context {
  const traceparent = process.env.TRACEPARENT;
  const tracestate = process.env.TRACESTATE;
  if (traceparent) {
    return trace.setSpan(context.active(), trace.wrapSpanContext(parseTraceParent(traceparent)));
  }
  return context.active();
}
```

### 3. Instrumentação Tool Calls
```typescript
// No hook tool.execute.before
const span = tracer.startSpan('tool.call', {
  attributes: {
    'code.function': input.tool,
    'code.namespace': 'agent.tools',
    'hkit.phase': 'pre',
  }
}, extractContext());

// Adiciona evento hook.pre
span.addEvent('hook.pre', {
  'hkit.rule_id': decision.rule_id,
  'hkit.decision': decision.decision,
  'hkit.reason': decision.reason,
});

// Guarda span no context para usar no after
return { ...output, _otelSpan: span };
```

### 4. Instrumentação Tool Result (after)
```typescript
// No hook tool.execute.after
const span = input._otelSpan;
if (span) {
  span.setAttribute('hkit.phase', 'post');
  span.setAttribute('tool.error', input.error || '');
  if (input.error) {
    span.setStatus({ code: SpanStatusCode.ERROR, message: input.error });
  }
  span.addEvent('hook.post', {
    'hkit.circuit_breaker': 'reset|recorded|tripped',
  });
  span.end();
}
```

### 5. Instrumentação LLM Calls (session.idle = fim de turn)
```typescript
// No hook session.idle
const span = tracer.startSpan('llm.call', {
  attributes: {
    'gen_ai.system': 'opencode',
    'gen_ai.request.model': getCurrentModel(), // via opencode config
    'gen_ai.operation.name': 'chat',
  }
}, extractContext());

// Se tiver acesso a token usage
span.setAttribute('gen_ai.usage.input_tokens', inputTokens);
span.setAttribute('gen_ai.usage.output_tokens', outputTokens);
span.setAttribute('gen_ai.response.finish_reason', 'stop');

span.end();
```

## Dependências package.json
```json
{
  "dependencies": {
    "@opentelemetry/api": "^1.8.0",
    "@opentelemetry/sdk-node": "^0.52.0",
    "@opentelemetry/exporter-trace-otlp-http": "^0.52.0",
    "@opentelemetry/resources": "^1.24.0",
    "@opentelemetry/semantic-conventions": "^1.24.0",
    "@opentelemetry/sdk-trace-base": "^1.24.0"
  }
}
```

## Variáveis de Ambiente Necessárias
```bash
OTEL_EXPORTER_OTLP_TRACES_ENDPOINT=http://localhost:4318/v1/traces
TRACEPARENT=00-<trace_id>-<parent_id>-01
TRACESTATE=orca.worktree=...,orca.agent=opencode,orca.run_id=...
ORCA_WORKSPACE_ID=alti-mvp1
ORCA_RUN_ID=run_abc123
```

## Testes
- [ ] Plugin carrega sem erros
- [ ] Spans aparecem no collector (file exporter)
- [ ] tool.call spans têm eventos hook.pre/hook.post
- [ ] llm.call spans têm token usage
- [ ] Contexto propagado corretamente (trace_id = run_id)

## Critérios de Aceite
- [ ] `orca plugin test .` passa
- [ ] Trace no Jaeger mostra spans opencode correlacionados com hkit
- [ ] Sem vazamento de memória (spans terminados corretamente)
- [ ] Funciona com múltiplos workers opencode paralelos