# WS3b: Pi Adapter OTel

> **Status (2026-11): implemented, differently from the sketch below.**
> No `opentelemetry-*` packages are used. The Pi runtime lacks `@opentelemetry/api`,
> so `adapters/pi_extension.ts` emits OTLP/HTTP JSON spans by hand (see its header),
> honoring `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` (default `http://localhost:4318/v1/traces`)
> and an optional `HKIT_OTEL_JSONL` file sink. The Python side lives in
> `common/tracing.py` (no-op by default; OTLP when `OTEL_EXPORTER_OTLP_ENDPOINT` is set;
> `AGENT_RUN` span exported via `install_agent_exporter`), wired into
> `src/copilot/{app,llm_client,agent,turn_telemetry,tools/registry}.py`.
> `tests/test_tracing.py` covers the flow but **cannot run in this repo** (product
> package `altpay/` is not vendored) — it passes only in the product repo.
> Python deps are declared in the root `pyproject.toml` (`otel` group), not in
> `pyproject.toml` of a sub-project as sketched below.

## Objetivo
- adapters/pi_extension.ts + src/copilot/llm_client.py
- Instrumentar: tool calls, LLM calls (llm_client.py), copilot turns
- Exportar OTLP Python
- Capturar: customer_id, approval_id, turn metadata

## Contexto
- Pi extension: `/Users/shibuka/.pi/agent/extensions/hkit.ts` (hook Pi)
- Agent-harness Pi adapter: `/Users/shibuka/orca/workspaces/agent-harness/squid/adapters/pi_extension.ts`
- LLM client: `src/copilot/llm_client.py` (this repo)
- Copilot tools: `src/copilot/tools/` (this repo)

## Arquivos a modificar
- adapters/pi_extension.ts (instrumentação TypeScript para hooks Pi)
- src/copilot/llm_client.py (instrumentação Python para LLM calls)
- src/copilot/tools/write_tools.py (instrumentação tool calls)
- pyproject.toml / requirements.txt (dependências: opentelemetry-api, opentelemetry-sdk, opentelemetry-exporter-otlp, opentelemetry-instrumentation)

## Implementação Python (llm_client.py)

### 1. Inicialização OTel
```python
# src/copilot/otel_init.py
from opentelemetry import trace
from opentelemetry.sdk.trace import TracerProvider
from opentelemetry.sdk.trace.export import BatchSpanProcessor
from opentelemetry.exporter.otlp.proto.http.trace_exporter import OTLPSpanExporter
from opentelemetry.sdk.resources import Resource, SERVICE_NAME
from opentelemetry.semconv.resource import ResourceAttributes
import os

def init_otel(service_name: str = "agent.pi"):
    resource = Resource.create({
        ResourceAttributes.SERVICE_NAME: service_name,
        "orca.worktree": os.getenv("ORCA_WORKSPACE_ID", "unknown"),
        "orca.run_id": os.getenv("ORCA_RUN_ID", "unknown"),
        "orca.agent": "pi",
    })
    
    provider = TracerProvider(resource=resource)
    exporter = OTLPSpanExporter(
        endpoint=os.getenv("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", "http://localhost:4318/v1/traces")
    )
    provider.add_span_processor(BatchSpanProcessor(exporter))
    trace.set_tracer_provider(provider)
    
    return trace.get_tracer("pi-adapter", "0.1.0")

tracer = init_otel()
```

### 2. Context Propagation (W3C TraceContext)
```python
# src/copilot/otel_context.py
from opentelemetry import trace
from opentelemetry.trace import SpanContext, TraceFlags
from opentelemetry.propagate import extract, inject
from opentelemetry.trace.propagation.tracecontext import TraceContextTextMapPropagator
import os

def get_parent_context():
    """Extrai traceparent/tracestate do env para criar parent context."""
    carrier = {}
    if traceparent := os.getenv("TRACEPARENT"):
        carrier["traceparent"] = traceparent
    if tracestate := os.getenv("TRACESTATE"):
        carrier["tracestate"] = tracestate
    
    if carrier:
        return extract(carrier, getter=lambda c, k: c.get(k))
    return trace.set_span_in_context(trace.get_current_span())

def inject_context(headers: dict):
    """Injeta trace context em headers para chamadas HTTP."""
    inject(headers, setter=lambda h, k, v: h.__setitem__(k, v))
```

### 3. LLM Call Instrumentation (llm_client.py)
```python
# src/copilot/llm_client.py - wrap do método chat/completion
from copilot.otel_init import tracer
from copilot.otel_context import get_parent_context, inject_context
from opentelemetry.trace import SpanKind, Status, StatusCode
from opentelemetry.semconv.trace import SpanAttributes

async def chat_with_otel(model: str, messages: list, **kwargs):
    parent_ctx = get_parent_context()
    
    with tracer.start_as_current_span(
        "llm.call",
        context=parent_ctx,
        kind=SpanKind.CLIENT,
        attributes={
            SpanAttributes.GEN_AI_SYSTEM: "pi",
            SpanAttributes.GEN_AI_REQUEST_MODEL: model,
            SpanAttributes.GEN_AI_OPERATION_NAME: "chat",
            SpanAttributes.GEN_AI_REQUEST_TEMPERATURE: kwargs.get("temperature", 0.1),
            SpanAttributes.GEN_AI_REQUEST_MAX_TOKENS: kwargs.get("max_tokens", 4096),
        }
    ) as span:
        try:
            # Injeta context para chamadas HTTP downstream
            headers = {}
            inject_context(headers)
            kwargs["headers"] = {**kwargs.get("headers", {}), **headers}
            
            # Chama LLM original
            response = await original_chat(model, messages, **kwargs)
            
            # Token usage
            if hasattr(response, "usage"):
                span.set_attribute(SpanAttributes.GEN_AI_USAGE_INPUT_TOKENS, response.usage.prompt_tokens)
                span.set_attribute(SpanAttributes.GEN_AI_USAGE_OUTPUT_TOKENS, response.usage.completion_tokens)
            
            span.set_attribute(SpanAttributes.GEN_AI_RESPONSE_FINISH_REASON, "stop")
            return response
            
        except Exception as e:
            span.set_status(Status(StatusCode.ERROR, str(e)))
            raise
```

### 4. Tool Call Instrumentation (write_tools.py)
```python
# src/copilot/tools/write_tools.py - decorator para tools
from copilot.otel_init import tracer
from copilot.otel_context import get_parent_context
from opentelemetry.trace import SpanKind, Status, StatusCode
from functools import wraps

def instrument_tool(tool_name: str):
    def decorator(func):
        @wraps(func)
        async def wrapper(*args, **kwargs):
            parent_ctx = get_parent_context()
            with tracer.start_as_current_span(
                "tool.call",
                context=parent_ctx,
                kind=SpanKind.INTERNAL,
                attributes={
                    "code.function": tool_name,
                    "code.namespace": "agent.tools",
                    "hkit.phase": "pre",
                }
            ) as span:
                # Evento hook.pre
                span.add_event("hook.pre", {
                    "hkit.rule_id": "pending",
                    "hkit.decision": "pending",
                })
                
                try:
                    result = await func(*args, **kwargs)
                    span.set_attribute("hkit.phase", "post")
                    span.set_attribute("tool.error", "")
                    span.add_event("hook.post", {
                        "hkit.circuit_breaker": "reset",
                    })
                    return result
                except Exception as e:
                    span.set_status(Status(StatusCode.ERROR, str(e)))
                    span.set_attribute("tool.error", str(e))
                    span.add_event("hook.post", {
                        "hkit.circuit_breaker": "recorded",
                    })
                    raise
        return wrapper
    return decorator

# Uso nas tools
@instrument_tool("write_file")
async def write_file(...): ...

@instrument_tool("read_file")
async def read_file(...): ...
```

### 5. Copilot Turn Instrumentation
```python
# src/copilot/app.py - wrap do endpoint /chat
from copilot.otel_init import tracer
from copilot.otel_context import get_parent_context
from opentelemetry.trace import SpanKind

async def chat_endpoint(request):
    parent_ctx = get_parent_context()
    
    with tracer.start_as_current_span(
        "copilot.turn",
        context=parent_ctx,
        kind=SpanKind.SERVER,
        attributes={
            "copilot.customer_id": request.headers.get("X-Customer-Id"),
            "copilot.turn_id": generate_turn_id(),
        }
    ) as span:
        # Processa turn...
        # Tool calls filhos herdam contexto automaticamente
        pass
```

## Dependências Python (pyproject.toml / requirements.txt)
```toml
[project.optional-dependencies]
otel = [
    "opentelemetry-api>=1.24.0",
    "opentelemetry-sdk>=1.24.0",
    "opentelemetry-exporter-otlp>=1.24.0",
    "opentelemetry-semantic-conventions>=1.24.0",
    "opentelemetry-propagator-tracecontext>=1.24.0",
]
```

## Variáveis de Ambiente
```bash
OTEL_EXPORTER_OTLP_TRACES_ENDPOINT=http://localhost:4318/v1/traces
TRACEPARENT=00-<trace_id>-<parent_id>-01
TRACESTATE=orca.worktree=...,orca.agent=pi,orca.run_id=...
ORCA_WORKSPACE_ID=alti-mvp1
ORCA_RUN_ID=run_abc123
```

## Testes
- [ ] LLM calls geram spans com token usage
- [ ] Tool calls geram spans com eventos hook.pre/hook.post
- [ ] Copilot turns correlacionam com tools filhos
- [ ] Customer_id, approval_id capturados como atributos
- [ ] Contexto propagado para chamadas HTTP downstream

## Critérios de Aceite
- [ ] `make test` passa (incluindo testes OTel)
- [ ] Trace no Jaeger mostra spans Pi correlacionados com hkit
- [ ] Funciona com múltiplos customers paralelos
- [ ] Sem quebrar funcionalidade existente (approvals, budget, etc.)