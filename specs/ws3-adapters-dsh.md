# WS3c: dsh Adapter OTel

> **Status (2026-11-25): retired by SPEC-H05 T12.** `adapters/dsh_wrapper.py` and
> `launch_dsh_with_otel` were removed: `@deepseek-ai/dsh-hooks-claude-code` is not installed and
> `dsh` is now traced by the PATH shim (`hkit install-user` → `agent_shim.rs` → `hkit run wrap`).
> The text below is kept as historical design context only.

> **Original status (obsolete):** `adapters/dsh_wrapper.py` exists and is wired
> into `hkit run --agent dsh` (`launch_dsh_with_otel` in `crates/hkit-cli/src/run.rs`;
> wrapper resolved via `$DSH_WRAPPER_PATH`, then `<worktree>/adapters/dsh_wrapper.py`,
> then the repo root at compile time). The wrapper spawns `dsh-tui` (override `DSH_BIN`)
> with inherited stdio and the hkit `TRACEPARENT`/`TRACESTATE`, and appends an
> `agent.task` OTLP/JSONL span (parented to the hkit root span, with `dsh.exit_code`)
> to `<run_dir>/trace.otlp.json`. Verified end-to-end with a fake `dsh-tui`:
> `hkit run start --agent dsh` → wrapper runs → `hkit run end` correlates both
> `agent.task` spans + `resource.profile` (3 spans). Real `dsh-tui` exists at
> `/opt/homebrew/bin/dsh-tui` but was not launched interactively. No `dsh_otel.py` —
> the wrapper is self-contained (stdlib only). Note: the `dsh` harness hooks in
> Orca are out of scope here; the wrapper does not emit hook events.

## Objetivo
- Wrapper para `dsh-tui` que injeta TRACEPARENT via env
- Se dsh-tui suportar --model/env vars → instrumentar LLM calls
- Caso contrário: span `agent.task` com attributes + events de tool calls via hook hkit

## Contexto
- dsh = "DeepSeek Harness" - provider nativo Orca
- Config em: `/Applications/Orca.app/Contents/Resources/app.asar.unpacked/out/shared/agent-launch/catalog/tui-agent-config.js`
- Detect: `dsh-tui`, alias `dst`, required command `dsh`
- Launch: `dsh-tui .`, expected process `dsh`
- Prompt injection: `stdin-after-start`
- Ready signal: `dsh-composer-prompt`

## Estratégia: Dogfooding via hkit hooks

Já temos hkit hooks interceptando:
- `agent.tool.before` / `agent.tool.after` (opencode, Pi)
- `agent.prompt.before`
- `terminal.send`

Para dsh, podemos usar os mesmos hooks Orca + hkit CLI wrapper.

## Arquivos a criar/modificar
- `adapters/dsh_wrapper.py` (novo - wrapper Python para dsh-tui)
- `adapters/dsh_otel.py` (novo - instrumentação OTel para dsh)
- Integração no `hkit run start` para lançar dsh com wrapper

## Implementação

### 1. Wrapper dsh-tui com OTel
```python
# adapters/dsh_wrapper.py
#!/usr/bin/env python3
"""Wrapper para dsh-tui que injeta OTel context e instrumenta via hkit hooks."""

import os
import subprocess
import sys
from opentelemetry import trace
from opentelemetry.sdk.trace import TracerProvider
from opentelemetry.sdk.trace.export import BatchSpanProcessor
from opentelemetry.exporter.otlp.proto.http.trace_exporter import OTLPSpanExporter
from opentelemetry.sdk.resources import Resource, SERVICE_NAME
from opentelemetry.semconv.resource import ResourceAttributes
from opentelemetry.propagate import inject


def init_otel():
    resource = Resource.create(
        {
            ResourceAttributes.SERVICE_NAME: "agent.dsh",
            "orca.worktree": os.getenv("ORCA_WORKSPACE_ID", "unknown"),
            "orca.run_id": os.getenv("ORCA_RUN_ID", "unknown"),
            "orca.agent": "dsh",
        }
    )
    provider = TracerProvider(resource=resource)
    exporter = OTLPSpanExporter(
        endpoint=os.getenv("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", "http://localhost:4318/v1/traces")
    )
    provider.add_span_processor(BatchSpanProcessor(exporter))
    trace.set_tracer_provider(provider)
    return trace.get_tracer("dsh-adapter", "0.1.0")


tracer = init_otel()


def inject_env(env: dict):
    """Injeta trace context no env para subprocess."""
    inject(env, setter=lambda e, k, v: e.__setitem__(k, v))


def main():
    # Span root para a sessão dsh
    with tracer.start_as_current_span(
        "agent.task",
        kind=trace.SpanKind.INTERNAL,
        attributes={
            "orca.agent": "dsh",
            "orca.worktree": os.getenv("ORCA_WORKSPACE_ID", "unknown"),
            "orca.run_id": os.getenv("ORCA_RUN_ID", "unknown"),
            "gen_ai.system": "deepseek",
            "gen_ai.request.model": os.getenv("DSH_MODEL", "deepseek-chat"),
        },
    ) as span:
        # Prepara env com trace context
        env = os.environ.copy()
        inject_env(env)

        # Adiciona variáveis específicas do dsh
        env["DSH_MODEL"] = os.getenv("DSH_MODEL", "deepseek-chat")

        # Lança dsh-tui
        cmd = ["dsh-tui", "."]
        if len(sys.argv) > 1:
            cmd.extend(sys.argv[1:])

        span.add_event("dsh.launch", {"cmd": " ".join(cmd)})

        try:
            # dsh-tui roda interativamente - usamos Popen
            proc = subprocess.Popen(cmd, env=env)
            proc.wait()
            span.set_attribute("process.exit_code", proc.returncode)
        except KeyboardInterrupt:
            span.add_event("dsh.interrupted")
        except Exception as e:
            span.record_exception(e)
            span.set_status(trace.Status(trace.StatusCode.ERROR, str(e)))
            raise


if __name__ == "__main__":
    main()
```

### 2. Integração com hkit run start
```rust
// crates/hkit-cli/src/run.rs - no run start
fn launch_dsh_with_otel(run_id: &str, worktree: &str, model: &str) -> Result<()> {
    let traceparent = std::env::var("TRACEPARENT").unwrap_or_default();
    let tracestate = std::env::var("TRACESTATE").unwrap_or_default();
    
    // Define env vars para o wrapper
    std::env::set_var("ORCA_WORKSPACE_ID", worktree);
    std::env::set_var("ORCA_RUN_ID", run_id);
    std::env::set_var("DSH_MODEL", model);
    std::env::set_var("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", "http://localhost:4318/v1/traces");
    
    // Propaga trace context
    if !traceparent.is_empty() {
        std::env::set_var("TRACEPARENT", traceparent);
    }
    if !tracestate.is_empty() {
        std::env::set_var("TRACESTATE", tracestate);
    }
    
    // Lança wrapper Python
    let wrapper = std::path::PathBuf::from("adapters/dsh_wrapper.py");
    let status = std::process::Command::new("python3")
        .arg(wrapper)
        .envs(std::env::vars())
        .status()?;
    
    Ok(())
}
```

### 3. Hook Events via hkit (já existe)
O hkit já intercepta via Orca hooks:
- `agent.tool.before` / `agent.tool.after` → eventos hook.pre/hook.post no span
- `agent.prompt.before` → evento no span
- `terminal.send` → pode correlacionar com dsh

### 4. Se dsh-tui suportar API/CLI flags para modelo
```bash
# Verifica se dsh tem flags
dsh-tui --help
dsh models
dsh --model deepseek-chat .
```

Se suportar `--model` ou env var `DSH_MODEL`, o wrapper passa adiante.

## Dogfooding: Usar hkit para validar o próprio dsh wrapper

```bash
# No worktree harness-adapter-dsh
hkit run start \
  --spec "Implementa dsh wrapper OTel" \
  --agent dsh \
  --worktree harness-adapter-dsh \
  --model deepseek-chat \
  --budget-cents 1000

# O próprio hkit vai monitorar:
# - hkit hook pre/post/stop (via hooks Orca)
# - tool calls do dsh (via agent.tool.before/after)
# - LLM calls (se dsh expor via env/flags)
# - ptop resource profile
# - verdict final
```

## Testes
- [ ] Wrapper lança dsh-tui sem erros
- [ ] Trace context propagado (TRACEPARENT no env do dsh)
- [ ] Spans aparecem no collector: agent.task, tool.call (via hooks)
- [ ] hkit hook events correlacionados no mesmo trace
- [ ] ptop captura recursos do processo dsh

## Critérios de Aceite
- [ ] `hkit run start --agent dsh` funciona end-to-end
- [ ] Trace no Jaeger mostra sessão dsh completa
- [ ] Hook events (allow/deny) aparecem como eventos no span
- [ ] Dogfooding: o próprio harness valida o adapter dsh