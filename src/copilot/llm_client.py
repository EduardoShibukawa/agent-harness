"""Multi-provider LLM client supporting Anthropic Messages (/v1/messages) & OpenAI Chat Completions."""

from __future__ import annotations

import contextvars
import json
import logging
import threading
import time
from dataclasses import dataclass
from typing import Any, Callable
from urllib.parse import urlparse

import httpx

from common.tracing import inject_agent_context, set_agent_llm_usage
from src.config import Settings, settings
from src.observability import get_logger, log_event, metrics

_logger = get_logger("llm_client")
# Connect timeout of every remote model call; the total deadline is read timeout + this.
LLM_CONNECT_TIMEOUT_SECONDS = 10.0
_LOOPBACK_HOSTS = {"localhost", "127.0.0.1", "::1"}


def is_loopback_url(url: str) -> bool:
    """True when `url` is an HTTP(S) URL pointing at this machine (no API key required for local sidecars)."""
    try:
        parsed = urlparse(url)
    except ValueError:
        return False
    return parsed.scheme in {"http", "https"} and parsed.hostname in _LOOPBACK_HOSTS


def is_keyless_host_url(url: str, allowed_hosts: tuple[str, ...]) -> bool:
    """Allow a configured exact hostname over HTTP(S), with no wildcard matching."""
    try:
        parsed = urlparse(url)
    except ValueError:
        return False
    return (
        parsed.scheme in {"http", "https"} and parsed.hostname is not None and parsed.hostname.lower() in allowed_hosts
    )


def call_with_deadline(fn: Callable[[], Any], deadline_seconds: float) -> Any:
    """Run `fn` with ONE total deadline (CORRECTNESS-01).

    httpx timeouts apply per network operation, so a slowly trickling response could outlive the
    worst case reserved in the budget. Past the deadline the caller gets a TimeoutError and stops
    waiting (the abandoned request finishes in a daemon thread; its result is discarded)."""
    box: dict[str, Any] = {}
    done = threading.Event()
    ctx = contextvars.copy_context()

    def run() -> None:
        try:
            box["value"] = ctx.run(fn)
        except BaseException as exc:  # noqa: BLE001 - re-raised in the caller's thread
            box["error"] = exc
        finally:
            done.set()

    threading.Thread(target=run, name="model-call", daemon=True).start()
    if not done.wait(deadline_seconds):
        raise TimeoutError(f"model call exceeded its {deadline_seconds:g}s total deadline")
    if "error" in box:
        raise box["error"]
    return box["value"]


class RemoteLLMError(Exception):
    """Raised when LLM_MODE=remote fails or is misconfigured.

    `elapsed_seconds` is the wall-clock time the failed call used (0 when no call was attempted),
    so the caller bills it exactly like a failed call in `auto` mode."""

    def __init__(self, message: str, elapsed_seconds: float = 0.0) -> None:
        super().__init__(message)
        self.elapsed_seconds = elapsed_seconds


@dataclass(frozen=True)
class LLMCallResult:
    """What one model call returned, owned by that call (ARCH-11).

    The client is shared by concurrent turns, so it keeps no per-call state: a trace or a log reads
    the prompt, output and usage of its own call from this object, never another tenant's."""

    output: dict[str, Any] | None
    elapsed_seconds: float = 0.0
    usage: dict[str, int] | None = None
    error: str | None = None
    input: tuple[dict[str, Any], ...] | None = None


class LLMClient:
    """Supports Anthropic Messages (/v1/messages) and OpenAI-compatible endpoints. Stateless per call."""

    def __init__(self, app_settings: Settings | None = None) -> None:
        self._settings = app_settings or settings
        self.connect_timeout_seconds = LLM_CONNECT_TIMEOUT_SECONDS

    @property
    def can_call_remote(self) -> bool:
        return bool(self._settings.llm_base_url) and (
            bool(self._settings.llm_api_key)
            or is_loopback_url(self._settings.llm_base_url)
            or is_keyless_host_url(self._settings.llm_base_url, self._settings.llm_keyless_hosts)
        )

    @property
    def is_anthropic_protocol(self) -> bool:
        base = self._settings.llm_base_url.lower()
        return base.endswith("/messages") or "/anthropic/" in base

    def _call_anthropic(
        self,
        *,
        messages: list[dict[str, Any]],
        tools: list[dict[str, Any]] | None,
        timeout_seconds: float,
    ) -> dict[str, Any]:
        url = self._settings.llm_base_url
        if not url.endswith("/messages"):
            url = f"{url}/messages"

        sys_parts: list[str] = []
        chat_msgs: list[dict[str, Any]] = []
        for msg in messages:
            if msg.get("role") == "system":
                sys_parts.append(str(msg.get("content", "")))
            else:
                chat_msgs.append({"role": msg["role"], "content": str(msg.get("content", ""))})

        payload: dict[str, Any] = {
            "model": self._settings.llm_model,
            "max_tokens": 1024,
            "temperature": 0.0,
            "messages": chat_msgs,
        }
        if sys_parts:
            payload["system"] = "\n\n".join(sys_parts)
        if tools:
            payload["tools"] = [
                {
                    "name": t["function"]["name"],
                    "description": t["function"].get("description", ""),
                    "input_schema": t["function"].get("parameters", {"type": "object", "properties": {}}),
                }
                for t in tools
                if t.get("type") == "function"
            ]

        headers = {
            "anthropic-version": "2023-06-01",
            "Content-Type": "application/json",
        }
        # Downstream W3C propagation (WS3b): the active `llm.call` span is injected into the model
        # request so a collecting sidecar sees one trace. No header value is ever logged or recorded.
        inject_agent_context(headers)
        if self._settings.llm_api_key and not is_keyless_host_url(url, self._settings.llm_keyless_hosts):
            headers["x-api-key"] = self._settings.llm_api_key
            headers["Authorization"] = f"Bearer {self._settings.llm_api_key}"
        with httpx.Client(timeout=httpx.Timeout(timeout_seconds, connect=self.connect_timeout_seconds)) as client:
            resp = client.post(url, headers=headers, json=payload)
            resp.raise_for_status()
            data = resp.json()

        text_parts: list[str] = []
        tool_calls: list[dict[str, Any]] = []
        for block in data.get("content") or []:
            btype = block.get("type")
            if btype == "text" and block.get("text"):
                text_parts.append(str(block["text"]))
            elif btype == "tool_use":
                tool_calls.append(
                    {
                        "function": {
                            "name": block.get("name", ""),
                            "arguments": block.get("input", {}),
                        }
                    }
                )
        raw_usage = data.get("usage") or {}
        usage = {
            "input_tokens": int(raw_usage.get("input_tokens") or 0),
            "output_tokens": int(raw_usage.get("output_tokens") or 0),
        }
        return {
            "content": "\n".join(text_parts).strip(),
            "tool_calls": tool_calls,
            "usage": usage,
        }

    def _call_openai(
        self,
        *,
        messages: list[dict[str, Any]],
        tools: list[dict[str, Any]] | None,
        timeout_seconds: float,
    ) -> dict[str, Any]:
        url = self._settings.llm_base_url
        if not url.endswith("/chat/completions"):
            url = f"{url}/chat/completions"

        payload: dict[str, Any] = {
            "model": self._settings.llm_model,
            "messages": messages,
            "temperature": 0.0,
        }
        if tools:
            payload["tools"] = tools
            payload["tool_choice"] = "auto"

        headers = {"Content-Type": "application/json"}
        inject_agent_context(headers)
        if self._settings.llm_api_key and not is_keyless_host_url(url, self._settings.llm_keyless_hosts):
            headers["Authorization"] = f"Bearer {self._settings.llm_api_key}"
        with httpx.Client(timeout=httpx.Timeout(timeout_seconds, connect=self.connect_timeout_seconds)) as client:
            resp = client.post(url, headers=headers, json=payload)
            resp.raise_for_status()
            data = resp.json()

        choice = (data.get("choices") or [{}])[0]
        msg = dict(choice.get("message") or {})
        raw_usage = data.get("usage") or {}
        msg["usage"] = {
            "input_tokens": int(raw_usage.get("prompt_tokens") or 0),
            "output_tokens": int(raw_usage.get("completion_tokens") or 0),
        }
        return msg

    def complete_with_tools(
        self,
        *,
        messages: list[dict[str, Any]],
        tools: list[dict[str, Any]] | None = None,
        timeout_seconds: float = 45.0,
        llm_span: Any = None,
    ) -> LLMCallResult:
        """Call the remote endpoint if enabled.

        `output` is the parsed message, or None when deterministic mode or the auto fallback should run
        (then `error` says why, if a call failed)."""
        mode = self._settings.llm_mode
        if mode == "deterministic":
            return LLMCallResult(output=None)
        if mode == "auto" and not self.can_call_remote:
            return LLMCallResult(output=None)
        if mode == "remote" and not self.can_call_remote:
            raise RemoteLLMError("LLM_MODE=remote requires LLM_API_KEY and LLM_BASE_URL in .env")

        protocol = "anthropic" if self.is_anthropic_protocol else "openai"
        sent = tuple(dict(m) for m in messages)
        t0 = time.perf_counter()
        try:
            call = self._call_anthropic if self.is_anthropic_protocol else self._call_openai
            msg = call_with_deadline(
                lambda: call(messages=messages, tools=tools, timeout_seconds=timeout_seconds),
                timeout_seconds + self.connect_timeout_seconds,
            )
            elapsed = time.perf_counter() - t0
            usage = msg.pop("usage", None) if isinstance(msg, dict) else None
            if isinstance(usage, dict):
                set_agent_llm_usage(llm_span, usage)
                if usage.get("input_tokens"):
                    metrics.inc(
                        "llm_tokens_total",
                        int(usage["input_tokens"]),
                        direction="input",
                        model=self._settings.llm_model,
                    )
                if usage.get("output_tokens"):
                    metrics.inc(
                        "llm_tokens_total",
                        int(usage["output_tokens"]),
                        direction="output",
                        model=self._settings.llm_model,
                    )
            metrics.inc("llm_calls_total", protocol=protocol, model=self._settings.llm_model, outcome="success")
            metrics.observe_ms("llm_call_ms", elapsed * 1000.0)
            return LLMCallResult(
                output=msg, elapsed_seconds=elapsed, usage=usage if isinstance(usage, dict) else None, input=sent
            )
        except Exception as exc:
            elapsed = time.perf_counter() - t0
            metrics.observe_ms("llm_call_ms", elapsed * 1000.0)
            if mode == "remote":
                metrics.inc("llm_calls_total", protocol=protocol, model=self._settings.llm_model, outcome="error")
                log_event(
                    _logger,
                    logging.ERROR,
                    "llm_remote_failed",
                    protocol=protocol,
                    model=self._settings.llm_model,
                    elapsed_ms=round(elapsed * 1000.0, 2),
                    error_type=type(exc).__name__,
                    error=str(exc),
                )
                raise RemoteLLMError(f"Remote LLM call failed: {exc}", elapsed_seconds=elapsed) from exc
            metrics.inc("llm_calls_total", protocol=protocol, model=self._settings.llm_model, outcome="fallback")
            log_event(
                _logger,
                logging.WARNING,
                "llm_remote_fallback",
                protocol=protocol,
                model=self._settings.llm_model,
                elapsed_ms=round(elapsed * 1000.0, 2),
                error_type=type(exc).__name__,
                error=str(exc),
            )
            return LLMCallResult(output=None, elapsed_seconds=elapsed, error=f"{type(exc).__name__}: {exc}", input=sent)


def parse_tool_arguments(raw_args: str | dict[str, Any]) -> dict[str, Any]:
    if isinstance(raw_args, dict):
        return raw_args
    try:
        return json.loads(raw_args or "{}")
    except json.JSONDecodeError:
        return {}
