"""Lightweight structured logging, request correlation, metrics, and optional Langfuse tracing."""

from __future__ import annotations

import importlib
import json
import logging
import os
import sys
import threading
import time
import uuid
from contextlib import contextmanager
from contextvars import ContextVar
from datetime import datetime, timezone
from typing import Any, Iterator
from urllib.parse import urlparse, urlunparse

from common.tracing import REQUEST_ID_VAR, detached_context, log_correlation

# Shared with `common.tracing`, so `altpay.client` forwards this id as `X-Request-Id` to the toolbox.
_request_id_var: ContextVar[str | None] = REQUEST_ID_VAR
_customer_id_var: ContextVar[str | None] = ContextVar("alti_customer_id", default=None)
_conversation_id_var: ContextVar[str | None] = ContextVar("alti_conversation_id", default=None)

_LOGGING_LOCK = threading.Lock()
_LOGGING_CONFIGURED = False


def new_request_id() -> str:
    return f"req_{uuid.uuid4().hex[:12]}"


def get_request_id() -> str | None:
    return _request_id_var.get()


@contextmanager
def observability_scope(
    *,
    request_id: str | None = None,
    customer_id: str | None = None,
    conversation_id: str | None = None,
) -> Iterator[str]:
    """Bind correlation IDs for the current execution context and restore on exit."""
    rid = request_id or _request_id_var.get() or new_request_id()
    t_req = _request_id_var.set(rid)
    t_cust = _customer_id_var.set(customer_id) if customer_id is not None else None
    t_conv = _conversation_id_var.set(conversation_id) if conversation_id is not None else None
    try:
        yield rid
    finally:
        _request_id_var.reset(t_req)
        if t_cust is not None:
            _customer_id_var.reset(t_cust)
        if t_conv is not None:
            _conversation_id_var.reset(t_conv)


def set_turn_context(*, customer_id: str | None = None, conversation_id: str | None = None) -> None:
    if customer_id is not None:
        _customer_id_var.set(customer_id)
    if conversation_id is not None:
        _conversation_id_var.set(conversation_id)


class JsonFormatter(logging.Formatter):
    """Formats log records as single-line JSON with correlation context."""

    def format(self, record: logging.LogRecord) -> str:
        payload: dict[str, Any] = {
            "ts": datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z"),
            "level": record.levelname,
            "logger": record.name,
            "event": record.getMessage(),
        }
        rid = _request_id_var.get()
        cid = _customer_id_var.get()
        conv_id = _conversation_id_var.get()
        if rid:
            payload["request_id"] = rid
        if cid:
            payload["customer_id"] = cid
        if conv_id:
            payload["conversation_id"] = conv_id
        # The active OpenTelemetry span (only when tracing is on and the span is sampled), ADR-006.
        payload.update(log_correlation())

        extra_fields = getattr(record, "fields", None)
        if isinstance(extra_fields, dict):
            for k, v in extra_fields.items():
                if k not in payload and v is not None:
                    payload[k] = v

        if record.exc_info:
            payload["exception"] = self.formatException(record.exc_info)

        return json.dumps(payload, ensure_ascii=False, default=str)


def configure_logging(*, level: str = "INFO", log_format: str = "json") -> None:
    """Configure the `alti` logger hierarchy once (idempotent)."""
    global _LOGGING_CONFIGURED
    with _LOGGING_LOCK:
        root_logger = logging.getLogger("alti")
        lvl = getattr(logging, level.upper(), logging.INFO)
        root_logger.setLevel(lvl)
        if _LOGGING_CONFIGURED:
            for handler in root_logger.handlers:
                handler.setLevel(lvl)
            return

        handler = logging.StreamHandler(sys.stdout)
        handler.setLevel(lvl)
        if log_format.lower() == "text":
            handler.setFormatter(logging.Formatter("%(asctime)s %(levelname)s [%(name)s] %(message)s"))
        else:
            handler.setFormatter(JsonFormatter())
        root_logger.addHandler(handler)
        root_logger.propagate = False
        _LOGGING_CONFIGURED = True


def get_logger(name: str) -> logging.Logger:
    """Return a child logger under `alti.*` with default configuration ensured."""
    if not _LOGGING_CONFIGURED:
        configure_logging()
    short = name if name.startswith("alti.") else f"alti.{name}"
    return logging.getLogger(short)


def log_event(logger: logging.Logger, level: int, event: str, **fields: Any) -> None:
    """Emit a structured log event with arbitrary key-value fields."""
    logger.log(level, event, extra={"fields": fields})


class MetricsRegistry:
    """Thread-safe in-memory counters and latency summaries exposed at `GET /metrics`."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._counters: dict[str, int] = {}
        self._latencies: dict[str, dict[str, Any]] = {}

    def inc(self, name: str, value: int = 1, **labels: str) -> None:
        key = self._format_key(name, labels)
        with self._lock:
            self._counters[key] = self._counters.get(key, 0) + value

    def observe_ms(self, name: str, elapsed_ms: float) -> None:
        val = max(0.0, float(elapsed_ms))
        with self._lock:
            bucket = self._latencies.get(name)
            if bucket is None:
                self._latencies[name] = {
                    "count": 1.0,
                    "sum_ms": val,
                    "max_ms": val,
                    "last_ms": val,
                    "samples": [val],
                }
            else:
                bucket["count"] += 1.0
                bucket["sum_ms"] += val
                bucket["max_ms"] = max(bucket["max_ms"], val)
                bucket["last_ms"] = val
                bucket["samples"].append(val)

    @staticmethod
    def _percentile(values: list[float], p: float) -> float:
        """Linear-interpolation percentile (nearest-rank for a single sample), rounded to 0.01 ms."""
        if not values:
            return 0.0
        ordered = sorted(values)
        if len(ordered) == 1:
            return round(ordered[0], 2)
        k = (len(ordered) - 1) * p
        lo = int(k)
        hi = min(lo + 1, len(ordered) - 1)
        return round(ordered[lo] + (ordered[hi] - ordered[lo]) * (k - lo), 2)

    def snapshot(self) -> dict[str, Any]:
        with self._lock:
            latencies = {
                name: {
                    "count": int(b["count"]),
                    "avg_ms": round(b["sum_ms"] / b["count"], 2) if b["count"] else 0.0,
                    "max_ms": round(b["max_ms"], 2),
                    "last_ms": round(b["last_ms"], 2),
                    "p50_ms": self._percentile(b["samples"], 0.50),
                    "p95_ms": self._percentile(b["samples"], 0.95),
                }
                for name, b in sorted(self._latencies.items())
            }
            return {
                "counters": dict(sorted(self._counters.items())),
                "latencies_ms": latencies,
            }

    def reset(self) -> None:
        with self._lock:
            self._counters.clear()
            self._latencies.clear()

    @staticmethod
    def _format_key(name: str, labels: dict[str, str]) -> str:
        if not labels:
            return name
        parts = ",".join(f"{k}={v}" for k, v in sorted(labels.items()))
        return f"{name}{{{parts}}}"


metrics = MetricsRegistry()


class LangfuseTracer:
    """Optional, fail-open Langfuse trace emitter (no-op when unconfigured or SDK absent)."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._client: Any = None
        self._initialized = False
        self._logger = get_logger("langfuse")

    def _get_client(self, *, public_key: str, secret_key: str, host: str) -> Any:
        if not (public_key and secret_key):
            return None
        with self._lock:
            if self._initialized:
                return self._client
            self._initialized = True
            try:
                Langfuse = importlib.import_module("langfuse").Langfuse

                effective_host = host or "https://cloud.langfuse.com"
                if os.path.exists("/.dockerenv"):
                    parsed = urlparse(effective_host)
                    if parsed.hostname in {"localhost", "127.0.0.1"}:
                        netloc = f"host.docker.internal:{parsed.port}" if parsed.port else "host.docker.internal"
                        effective_host = urlunparse(parsed._replace(netloc=netloc))

                self._client = Langfuse(
                    public_key=public_key,
                    secret_key=secret_key,
                    host=effective_host,
                )
            except Exception as exc:
                log_event(
                    self._logger,
                    logging.WARNING,
                    "langfuse_init_skipped",
                    reason=str(exc),
                )
                self._client = None
            return self._client

    def record_chat_turn(
        self,
        *,
        public_key: str,
        secret_key: str,
        host: str,
        trace_id: str,
        customer_id: str,
        conversation_id: str,
        user_message: str,
        answer: str,
        llm_provider: str,
        model_cost_cents: int,
        elapsed_ms: int,
        stage_timings_ms: dict[str, float],
        okf_sources: list[str],
        gold_tools_used: list[str],
        usage: dict[str, int] | None,
        llm_input: list[dict[str, Any]] | None = None,
        llm_output: dict[str, Any] | None = None,
        jev_summary: dict[str, Any] | None,
        hitl_status: str | None,
        fallback_reason: str | None = None,
        guardrail_reason: str | None = None,
        chart_ids: list[str] | None = None,
        actions_summary: list[str] | None = None,
        gold_tool_outputs: dict[str, Any] | None = None,
        actions_detail: list[dict[str, Any]] | None = None,
        pending_approval: dict[str, Any] | None = None,
    ) -> None:
        """Emit a trace + spans to Langfuse if configured. Never raises."""
        client = self._get_client(public_key=public_key, secret_key=secret_key, host=host)
        if client is None:
            return
        # Langfuse keeps its own trace ids: its spans never nest under the service's OTel request span.
        with detached_context():
            self._emit_chat_turn(
                client,
                trace_id=trace_id,
                customer_id=customer_id,
                conversation_id=conversation_id,
                user_message=user_message,
                answer=answer,
                llm_provider=llm_provider,
                model_cost_cents=model_cost_cents,
                elapsed_ms=elapsed_ms,
                stage_timings_ms=stage_timings_ms,
                okf_sources=okf_sources,
                gold_tools_used=gold_tools_used,
                usage=usage,
                llm_input=llm_input,
                llm_output=llm_output,
                jev_summary=jev_summary,
                hitl_status=hitl_status,
                fallback_reason=fallback_reason,
                guardrail_reason=guardrail_reason,
                chart_ids=chart_ids,
                actions_summary=actions_summary,
                gold_tool_outputs=gold_tool_outputs,
                actions_detail=actions_detail,
                pending_approval=pending_approval,
            )

    def _emit_chat_turn(
        self,
        client: Any,
        *,
        trace_id: str,
        customer_id: str,
        conversation_id: str,
        user_message: str,
        answer: str,
        llm_provider: str,
        model_cost_cents: int,
        elapsed_ms: int,
        stage_timings_ms: dict[str, float],
        okf_sources: list[str],
        gold_tools_used: list[str],
        usage: dict[str, int] | None,
        llm_input: list[dict[str, Any]] | None,
        llm_output: dict[str, Any] | None,
        jev_summary: dict[str, Any] | None,
        hitl_status: str | None,
        fallback_reason: str | None,
        guardrail_reason: str | None,
        chart_ids: list[str] | None,
        actions_summary: list[str] | None,
        gold_tool_outputs: dict[str, Any] | None,
        actions_detail: list[dict[str, Any]] | None,
        pending_approval: dict[str, Any] | None,
    ) -> None:
        try:
            propagate_attributes = importlib.import_module("langfuse").propagate_attributes

            tags = ["remote" if llm_provider.startswith("remote:") else "deterministic"]
            if hitl_status:
                tags.append(f"hitl:{hitl_status}")
            if fallback_reason:
                tags.append("fallback")
            if guardrail_reason:
                tags.append(f"guardrail:{guardrail_reason}")
            if chart_ids:
                tags.append("charts")

            with propagate_attributes(
                user_id=customer_id,
                session_id=conversation_id,
                tags=tags,
                trace_name="copilot.chat",
            ):
                # Reconstruct exact stage waterfall timestamps in nanoseconds so Langfuse
                # displays real Latency bars without wrapping billing perf_counter().
                total_ns = max(1_000_000, int(stage_timings_ms.get("total_ms", float(elapsed_ms)) * 1_000_000))
                ret_ns = max(0, int(stage_timings_ms.get("retrieve_ms", 0.0) * 1_000_000))
                jev_ns = max(0, int(stage_timings_ms.get("jev_ms", 0.0) * 1_000_000))
                llm_ns = max(0, int(stage_timings_ms.get("llm_ms", 0.0) * 1_000_000))

                t0_ns = time.time_ns()
                root_span = client.start_observation(
                    name="copilot.chat",
                    as_type="agent",
                    input={"message": user_message},
                    output={"answer": answer},
                    level="WARNING" if (fallback_reason or guardrail_reason) else "DEFAULT",
                    status_message=fallback_reason or (f"guardrail:{guardrail_reason}" if guardrail_reason else None),
                    cost_details={"total": round(model_cost_cents / 100.0, 4)},
                    metadata={
                        "trace_id": trace_id,
                        "customer_id": customer_id,
                        "conversation_id": conversation_id,
                        "llm_provider": llm_provider,
                        "model_cost_cents": model_cost_cents,
                        "elapsed_ms": elapsed_ms,
                        "stage_timings_ms": stage_timings_ms,
                        "okf_sources": okf_sources,
                        "gold_tools_used": gold_tools_used,
                        "jev_routing": jev_summary,
                        "hitl_status": hitl_status,
                        "fallback_reason": fallback_reason,
                        "guardrail_reason": guardrail_reason,
                        "chart_ids": chart_ids or [],
                        "actions_summary": actions_summary or [],
                    },
                )
                try:
                    cursor_ns = t0_ns
                    ret_span = root_span.start_observation(
                        name="hybrid_retriever",
                        as_type="retriever",
                        input={"customer_id": customer_id, "query": user_message},
                        output={"okf_sources": okf_sources},
                        metadata={"elapsed_ms": stage_timings_ms.get("retrieve_ms", 0.0)},
                    )
                    cursor_ns += ret_ns
                    ret_span.end(end_time=cursor_ns)

                    if jev_summary is not None:
                        jev_span = root_span.start_observation(
                            name="jev_router",
                            as_type="evaluator",
                            input={"message": user_message},
                            output=jev_summary,
                            metadata={"elapsed_ms": stage_timings_ms.get("jev_ms", 0.0)},
                        )
                        cursor_ns += jev_ns
                        jev_span.end(end_time=cursor_ns)

                    if guardrail_reason:
                        guard_span = root_span.start_observation(
                            name="guardrail",
                            as_type="guardrail",
                            level="WARNING",
                            status_message=guardrail_reason,
                            input={"message": user_message},
                            output={"blocked": True, "reason": guardrail_reason},
                        )
                        guard_span.end(end_time=cursor_ns)

                    if gold_tools_used or chart_ids:
                        tools_span = root_span.start_observation(
                            name="gold_tools",
                            as_type="tool",
                            input={"selected_tools": gold_tools_used, "customer_id": customer_id},
                            output={"outputs": gold_tool_outputs or {}, "chart_ids": chart_ids or []},
                        )
                        tools_span.end(end_time=cursor_ns)

                    if llm_provider.startswith("remote:") or fallback_reason or llm_ns > 0:
                        llm_span = root_span.start_observation(
                            name="llm_turn",
                            as_type="generation",
                            model=llm_provider.removeprefix("remote:")
                            if llm_provider.startswith("remote:")
                            else "fallback-deterministic",
                            input=llm_input,
                            output=llm_output or ({"fallback_reason": fallback_reason} if fallback_reason else None),
                            level="WARNING" if fallback_reason else "DEFAULT",
                            status_message=fallback_reason,
                            usage_details={
                                "input": (usage or {}).get("input_tokens", 0),
                                "output": (usage or {}).get("output_tokens", 0),
                            },
                            cost_details={"total": round(model_cost_cents / 100.0, 4)},
                            metadata={
                                "elapsed_ms": stage_timings_ms.get("llm_ms", 0.0),
                                "fallback_reason": fallback_reason,
                            },
                        )
                        cursor_ns += llm_ns
                        llm_span.end(end_time=cursor_ns)

                    if hitl_status:
                        hitl_span = root_span.start_observation(
                            name="hitl_workflow",
                            as_type="tool",
                            input={"pending_approval": pending_approval}
                            if pending_approval
                            else {"actions_requested": actions_summary or []},
                            output={"hitl_status": hitl_status, "actions": actions_detail or []},
                        )
                        hitl_span.end(end_time=t0_ns + total_ns)
                finally:
                    root_span.end(end_time=t0_ns + total_ns)
        except Exception as exc:
            log_event(self._logger, logging.WARNING, "langfuse_emit_failed", error=str(exc))


langfuse_tracer = LangfuseTracer()
