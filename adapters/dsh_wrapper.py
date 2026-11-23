#!/usr/bin/env python3
"""dsh adapter: launch `dsh-tui` inside an hkit trace context (WS3c).

Invoked by `hkit run start --agent dsh` as:

    python3 adapters/dsh_wrapper.py --repo <worktree> --trace-file <run_dir>/trace.otlp.json

Contract:
  * `TRACEPARENT` / `TRACESTATE` are inherited from the environment (set by
    `hkit run start`); the wrapper does not mint its own root.
  * The child (`dsh-tui`, override with `DSH_BIN`) runs with `cwd=<repo>` and
    inherits stdio, so the interactive TUI works unchanged.
  * On exit, one `agent.task` span (OTLP/JSON, one line) is appended to
    `--trace-file`, parented to the TRACEPARENT span, carrying the exit code.
    `hkit run end` reads the same file to correlate the run.
  * The wrapper exits with the child's exit code (127 if dsh-tui is missing).
  * Span emission is best-effort: a telemetry failure never changes the
    child's exit code.
"""

from __future__ import annotations

import argparse
import json
import os
import random
import subprocess
import sys
import time


def _now_nanos() -> str:
    return str(time.time_ns())


def _parse_traceparent(raw: str | None):
    if not raw:
        return None
    parts = raw.strip().split("-")
    if len(parts) < 4 or parts[0] != "00":
        return None
    trace_id, span_id = parts[1], parts[2]
    if len(trace_id) != 32 or len(span_id) != 16:
        return None
    try:
        int(trace_id, 16)
        int(span_id, 16)
    except ValueError:
        return None
    try:
        flags = int(parts[3], 16)
    except ValueError:
        flags = 1
    return trace_id, span_id, flags


def _tracestate_value(key: str) -> str:
    raw = os.environ.get("TRACESTATE", "")
    for part in raw.split(","):
        if "=" in part:
            k, v = part.strip().split("=", 1)
            if k.strip() == key and v.strip():
                return v.strip()
    return ""


def _attr(key: str, value) -> dict:
    if isinstance(value, bool):
        v = {"boolValue": value}
    elif isinstance(value, (int, float)):
        v = {"intValue": str(int(value))}
    else:
        v = {"stringValue": str(value)}
    return {"key": key, "value": v}


def _append_span(trace_file: str, span: dict) -> None:
    payload = {
        "resourceSpans": [
            {
                "resource": {
                    "attributes": [
                        _attr("service.name", "agent.dsh"),
                        _attr("orca.agent", "dsh"),
                    ]
                },
                "scopeSpans": [
                    {"scope": {"name": "agent.dsh"}, "spans": [span]}
                ],
            }
        ]
    }
    directory = os.path.dirname(trace_file)
    if directory:
        os.makedirs(directory, exist_ok=True)
    with open(trace_file, "a", encoding="utf-8") as fh:
        fh.write(json.dumps(payload, separators=(",", ":")) + "\n")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo", required=True, help="worktree the dsh session runs in")
    parser.add_argument("--trace-file", required=True, help="OTLP/JSONL file to append the span to")
    args = parser.parse_args()

    repo = os.path.abspath(args.repo)
    if not os.path.isdir(repo):
        print(f"dsh_wrapper: repo not found: {repo}", file=sys.stderr)
        return 2

    dsh_bin = os.environ.get("DSH_BIN", "dsh-tui")
    seed = _parse_traceparent(os.environ.get("TRACEPARENT"))
    if seed:
        trace_id, parent_span_id, flags = seed
    else:  # no hkit context: start a fresh trace rather than crash
        trace_id, parent_span_id, flags = f"{random.getrandbits(128):032x}", "0000000000000000", 1

    started = _now_nanos()
    start_mono = time.monotonic()
    try:
        proc = subprocess.run([dsh_bin, "."], cwd=repo)
        exit_code = proc.returncode
    except FileNotFoundError:
        print(f"dsh_wrapper: '{dsh_bin}' not found on PATH (set DSH_BIN)", file=sys.stderr)
        exit_code = 127
    except KeyboardInterrupt:
        exit_code = 130
    duration_ms = int((time.monotonic() - start_mono) * 1000)

    session_id = os.environ.get("ORCA_AGENT_SESSION_ID", "").strip() or _tracestate_value("orcasess")
    span_attrs = [
        _attr("code.function", "dsh-tui"),
        _attr("code.namespace", "agent.dsh"),
        _attr("dsh.exit_code", exit_code),
        _attr("dsh.duration_ms", duration_ms),
    ]
    if session_id:
        span_attrs.append(_attr("orca.session_id", session_id))
    try:
        span = {
            "name": "agent.task",
            "traceId": trace_id,
            "spanId": f"{random.getrandbits(64):016x}",
            "parentSpanId": parent_span_id,
            "kind": 3,
            "flags": flags,
            "startTimeUnixNano": started,
            "endTimeUnixNano": _now_nanos(),
            "attributes": span_attrs,
            "events": [],
            "status": {"code": 1 if exit_code == 0 else 2},
        }
        _append_span(args.trace_file, span)
    except OSError as exc:
        print(f"dsh_wrapper: could not write span to {args.trace_file}: {exc}", file=sys.stderr)

    return exit_code


if __name__ == "__main__":
    sys.exit(main())
