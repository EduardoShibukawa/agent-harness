---
type: Reference
id: REF-WORKSHOP-TRACE
title: "Workshop trace — referência"
description: "Funções públicas, uso e notas de implementação do slice `trace`."
rag_index: false
tags: [reference, workshop, trace]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `trace` — referência

Contexto W3C por tentativa, spans allowlisted e escrita OTLP JSON.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## `Workshop.Trace.Context`

Fonte: [`../../../projects/orchestrator/lib/workshop/trace/context.ex`](../../../projects/orchestrator/lib/workshop/trace/context.ex).

W3C trace context for workshop task attempts.

### Funções públicas

#### `Workshop.Trace.Context.new/0`

```elixir
def new
```

Implementação: [`context.ex:11`](../../../projects/orchestrator/lib/workshop/trace/context.ex#L11).

```elixir
@spec new() :: %{trace_id: trace_id, span_id: span_id, traceparent: traceparent}
```

#### `Workshop.Trace.Context.parse/1`

```elixir
def parse(tp)
```

Implementação: [`context.ex:21`](../../../projects/orchestrator/lib/workshop/trace/context.ex#L21).

```elixir
@spec parse(traceparent()) :: {:ok, %{trace_id: trace_id, span_id: span_id, version: String.t(), flags: String.t()}} | {:error, String.t()}
```

#### `Workshop.Trace.Context.link_previous/2`

```elixir
def link_previous(tid, sid)
```

Implementação: [`context.ex:37`](../../../projects/orchestrator/lib/workshop/trace/context.ex#L37).

```elixir
@spec link_previous(trace_id(), span_id()) :: %{trace_id: trace_id, span_id: span_id}
```

#### `Workshop.Trace.Context.env/1`

```elixir
def env(tp)
```

Implementação: [`context.ex:41`](../../../projects/orchestrator/lib/workshop/trace/context.ex#L41).

```elixir
@spec env(traceparent()) :: [%{required: String.t(), optional: String.t()}]
```

#### `Workshop.Trace.Context.generate_span_id/0`

```elixir
def generate_span_id
```

Implementação: [`context.ex:59`](../../../projects/orchestrator/lib/workshop/trace/context.ex#L59).

```elixir
@spec generate_span_id() :: span_id()
```

## `Workshop.Trace.Span`

Fonte: [`../../../projects/orchestrator/lib/workshop/trace/span.ex`](../../../projects/orchestrator/lib/workshop/trace/span.ex).

Span writer with attribute allowlist and OTLP JSON export.

### Funções públicas

#### `Workshop.Trace.Span.start/1`

```elixir
def start(opts)
```

Implementação: [`span.ex:111`](../../../projects/orchestrator/lib/workshop/trace/span.ex#L111).

```elixir
@spec start(keyword()) :: span()
```

#### `Workshop.Trace.Span.finish/2`

```elixir
def finish(span, opts \\ [])
```

Implementação: [`span.ex:132`](../../../projects/orchestrator/lib/workshop/trace/span.ex#L132).

```elixir
@spec finish(span(), keyword()) :: span()
```

#### `Workshop.Trace.Span.write_spans/2`

```elixir
def write_spans(spans, path)
```

Implementação: [`span.ex:146`](../../../projects/orchestrator/lib/workshop/trace/span.ex#L146).

```elixir
@spec write_spans([span()], String.t()) :: {:ok, String.t()} | {:error, String.t()}
```

#### `Workshop.Trace.Span.to_otlp_json/1`

```elixir
def to_otlp_json(spans)
```

Implementação: [`span.ex:157`](../../../projects/orchestrator/lib/workshop/trace/span.ex#L157).

```elixir
@spec to_otlp_json([span()]) :: String.t()
```

#### `Workshop.Trace.Span.validate_attributes/2`

```elixir
def validate_attributes(attrs, opts \\ [])
```

Implementação: [`span.ex:180`](../../../projects/orchestrator/lib/workshop/trace/span.ex#L180).

```elixir
@spec validate_attributes(%{attr_key() => attr_val()}, keyword()) :: %{ allowed: %{attr_key() => attr_val()}, dropped: non_neg_integer() }
```

