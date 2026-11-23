#!/usr/bin/env python3
"""Wrapper around ptop (https://github.com/trentas/ptop) for hkit's single-slot gate.

Usage: ptop.py <pid> [duration] [--no-ebpf]
  pid       target process (e.g. the ollama server)
  duration  capture window, e.g. "10s" (default "10s", max 5m per ptop)
  --no-ebpf force /proc-only mode (required on macOS; eBPF is Linux-only)

Prints a flat JSON object on stdout with the keys `hkit` consumes
(see crates/hkit-cli/src/ptop.rs):

  memory.rss_gb           float  (max RSS over the window, bytes -> GB)
  cpu.utilization_percent float  (mean CPU%% over the window)
  single_slot_valid       bool   (rss_max < 26 GB, the M3 Max single-slot cap)
  ptop.version            str    (best effort)

ptop reports no GPU probe, so `gpu.vram_gb` is intentionally absent; the Rust
side only attaches attributes that are present. Heap allocations/sec are not
exposed by ptop's `heap` probe either, so `heap.allocations_per_sec` is omitted.

ptop binary resolution order:
  1. $PTOP_BIN
  2. `ptop` on PATH (e.g. ~/.local/bin/ptop)
  3. /tmp/ptop/ptop (scratch checkout used during development)

Exit codes: 0 on success; 2 on bad usage; 1 when the probe fails. The Rust
single-slot gate treats any non-zero exit as "probe failed" and fails closed.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys

RSS_CAP_GB = 26.0


def find_ptop() -> str | None:
    env = os.environ.get("PTOP_BIN")
    if env:
        return env if os.path.isfile(env) and os.access(env, os.X_OK) else None
    on_path = shutil.which("ptop")
    if on_path:
        return on_path
    for candidate in (os.path.expanduser("~/.local/bin/ptop"), "/tmp/ptop/ptop"):
        if os.path.isfile(candidate) and os.access(candidate, os.X_OK):
            return candidate
    return None


def parse_duration_secs(duration: str) -> float:
    duration = duration.strip().lower()
    try:
        if duration.endswith("ms"):
            return float(duration[:-2]) / 1000.0
        if duration.endswith("s"):
            return float(duration[:-1])
        if duration.endswith("m"):
            return float(duration[:-1]) * 60.0
        return float(duration)
    except ValueError:
        return 10.0


def main(argv: list[str]) -> int:
    args = [a for a in argv[1:]]
    no_ebpf = "--no-ebpf" in args
    args = [a for a in args if a != "--no-ebpf"]
    if not args:
        print("usage: ptop.py <pid> [duration] [--no-ebpf]", file=sys.stderr)
        return 2
    try:
        pid = int(args[0])
    except ValueError:
        print(f"ptop.py: pid must be an integer, got {args[0]!r}", file=sys.stderr)
        return 2
    duration = args[1] if len(args) > 1 else "10s"

    binary = find_ptop()
    if binary is None:
        print(
            "ptop.py: ptop binary not found (set PTOP_BIN, or install to ~/.local/bin/ptop; "
            "see https://github.com/trentas/ptop)",
            file=sys.stderr,
        )
        return 1

    cmd = [binary, "--for", duration, "--pid", str(pid), "--probes", "cpu,memory"]
    if no_ebpf or sys.platform == "darwin":
        cmd.append("--no-ebpf")  # macOS has no eBPF; ptop uses libproc there

    timeout = parse_duration_secs(duration) + 30.0
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        print(f"ptop.py: ptop timed out after {timeout:.0f}s", file=sys.stderr)
        return 1
    if proc.returncode != 0:
        detail = (proc.stderr or proc.stdout).strip()
        print(f"ptop.py: ptop exited {proc.returncode}: {detail}", file=sys.stderr)
        return 1

    raw = proc.stdout
    start = raw.find("{")
    if start == -1:
        print("ptop.py: no JSON object in ptop output", file=sys.stderr)
        return 1
    try:
        report = json.loads(raw[start:])
    except json.JSONDecodeError as exc:
        print(f"ptop.py: could not parse ptop JSON: {exc}", file=sys.stderr)
        return 1

    def stat_max(section: dict, key: str) -> float | None:
        node = report.get(section, {}).get(key)
        if isinstance(node, dict):
            value = node.get("max", node.get("mean"))
            return float(value) if isinstance(value, (int, float)) else None
        return None

    rss_max = stat_max("memory", "rssBytes")
    if rss_max is None:
        print("ptop.py: ptop report has no memory.rssBytes", file=sys.stderr)
        return 1
    rss_gb = rss_max / 1e9

    cpu_mean = None
    cpu_node = report.get("cpu", {}).get("usagePct")
    if isinstance(cpu_node, dict):
        value = cpu_node.get("mean")
        cpu_mean = float(value) if isinstance(value, (int, float)) else None

    out = {
        "memory.rss_gb": round(rss_gb, 4),
        "single_slot_valid": rss_gb < RSS_CAP_GB,
    }
    if cpu_mean is not None:
        out["cpu.utilization_percent"] = round(cpu_mean, 4)
    version = (report.get("target", {}).get("ptop", {}) or {}).get("version")
    if version:
        out["ptop.version"] = version

    print(json.dumps(out))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
