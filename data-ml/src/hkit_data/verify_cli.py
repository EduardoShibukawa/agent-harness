"""Deterministic CLI/TUI verifier for `yaml probes` declared in a spec Design section."""

from __future__ import annotations

import argparse
import contextlib
import fcntl
import json
import os
import pty
import re
import select
import struct
import subprocess
import termios
import time
from pathlib import Path
from typing import Any

import yaml

from hkit_data.verify_common import build_report, exit_code, finding, print_verdict, write_report

DESIGN_HEADING = re.compile(r"^##\s+(?:\d+(?:\.\d+)*\.\s*)?Design\s*$", re.MULTILINE)
NEXT_SECTION = re.compile(r"^#{1,2}\s", re.MULTILINE)
FENCE = re.compile(r"^```([^\n]*)\n(.*?)^```[^\n]*$", re.MULTILINE | re.DOTALL)
CSI_FINAL = range(0x40, 0x7F)
STATUS_GLYPHS = frozenset("✓✔✗✘⚠")
PROBE_TIMEOUT = 30
TUI_READ_SECONDS = 1.5
TUI_QUIT_SECONDS = 2.0
TUI_QUIT_RESEND_SECONDS = 0.25


def _has_emoji(text: str) -> bool:
    return any(
        char not in STATUS_GLYPHS
        and ("\U0001f300" <= char <= "\U0001faff" or "\u2600" <= char <= "\u27bf")
        for char in text
    )


def _read_probes(spec: Path) -> list[dict[str, Any]]:
    text = spec.read_text(encoding="utf-8")
    heading = DESIGN_HEADING.search(text)
    if heading is None:
        raise ValueError("no Design section")
    section = text[heading.end() :]
    following = NEXT_SECTION.search(section)
    if following:
        section = section[: following.start()]
    for match in FENCE.finditer(section):
        if match.group(1).strip() != "yaml probes":
            continue
        probes = yaml.safe_load(match.group(2))
        if not isinstance(probes, list) or not all(isinstance(item, dict) for item in probes):
            raise ValueError("probes must be a list of mappings")
        return probes
    raise ValueError("no yaml probes block")


def _probe_env(probe: dict[str, Any], *, tui: bool = False) -> dict[str, str]:
    extra = probe.get("env", {})
    if not isinstance(extra, dict) or not all(
        isinstance(key, str) and isinstance(value, str) for key, value in extra.items()
    ):
        raise ValueError("env must be a mapping of strings to strings")
    env = dict(os.environ)
    env["NO_COLOR"] = "1"
    if tui:
        env["TERM"] = "xterm-256color"
    env.update(extra)
    return env


def _cursor_violation(output: str, cols: int, rows: int) -> bool:
    row, col = 1, 1
    index = 0
    while index < len(output):
        char = output[index]
        index += 1
        if char == "\x1b":
            if index >= len(output):
                break
            kind = output[index]
            index += 1
            if kind == "[":
                start = index
                while index < len(output) and ord(output[index]) not in CSI_FINAL:
                    index += 1
                if index >= len(output):
                    break
                final = output[index]
                params = output[start:index]
                index += 1
                if final in "Hf" and not params.startswith("?"):
                    numbers = [int(part) if part.isdigit() else 1 for part in params.split(";")]
                    target_row = numbers[0] if numbers else 1
                    target_col = numbers[1] if len(numbers) > 1 else 1
                    if target_col > cols or target_row > rows:
                        return True
                    row, col = target_row, target_col
            elif kind == "]":
                while index < len(output):
                    if output[index] == "\x07":
                        index += 1
                        break
                    if (
                        output[index] == "\x1b"
                        and index + 1 < len(output)
                        and output[index + 1] == "\\"
                    ):
                        index += 2
                        break
                    index += 1
            elif kind in "()#":
                index += 1
        elif char == "\r":
            col = 1
        elif char == "\n":
            row += 1
        elif char == "\b":
            col = max(1, col - 1)
        elif ord(char) >= 0x20 and char != "\x7f":
            if col > cols:
                return True
            col += 1
    return False


def _read_pty(master: int, deadline: float, chunks: list[bytes]) -> None:
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            return
        ready = select.select([master], [], [], min(0.05, remaining))[0]
        if not ready:
            continue
        try:
            data = os.read(master, 65536)
        except OSError:
            return
        if not data:
            return
        chunks.append(data)


def _run_tui(
    probe: dict[str, Any],
    repo: Path,
    findings: list[dict[str, str]],
    location: str,
    env: dict[str, str],
) -> None:
    tui = probe["tui"]
    cols, rows = int(tui.get("cols", 80)), int(tui.get("rows", 24))
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
    # Disable echo on the slave before spawn so a late quit key cannot be
    # echoed into the captured output (which would trip HG-TUI-WIDTH).
    try:
        _attrs = termios.tcgetattr(slave)
        _attrs[3] &= ~termios.ECHO
        termios.tcsetattr(slave, termios.TCSANOW, _attrs)
    except (termios.error, OSError):
        pass
    chunks: list[bytes] = []
    try:
        child = subprocess.Popen(
            list(probe["argv"]),
            cwd=repo,
            stdin=slave,
            stdout=slave,
            stderr=slave,
            env=env,
            close_fds=True,
        )
        os.close(slave)
        slave = -1
        try:
            _read_pty(master, time.monotonic() + TUI_READ_SECONDS, chunks)
            quit_key = str(tui.get("quit", "q")).encode()
            deadline = time.monotonic() + TUI_QUIT_SECONDS
            # A slow child may still be in canonical mode when the first key is
            # sent; its later tty.setraw(TCSAFLUSH) would discard that key. Resend
            # until the child exits or the bounded quit deadline expires.
            while True:
                with contextlib.suppress(OSError):  # slave already closed
                    os.write(master, quit_key)
                now = time.monotonic()
                _read_pty(master, min(now + TUI_QUIT_RESEND_SECONDS, deadline), chunks)
                if child.poll() is not None or time.monotonic() >= deadline:
                    break
            if child.poll() is None:
                findings.append(
                    finding("HG-TUI-QUIT", "error", "quit key did not exit child", location)
                )
                child.kill()
            child.wait(timeout=1)
        except (OSError, subprocess.SubprocessError) as exc:
            findings.append(finding("HG-TUI-QUIT", "error", str(exc)[:200], location))
            if child.poll() is None:
                child.kill()
                child.wait(timeout=1)
    finally:
        if slave != -1:
            os.close(slave)
        os.close(master)
    output = b"".join(chunks).decode("utf-8", errors="replace")
    if _cursor_violation(output, cols, rows):
        findings.append(finding("HG-TUI-WIDTH", "error", f"cursor past {cols}x{rows}", location))


def _run_cli(
    probe: dict[str, Any],
    repo: Path,
    findings: list[dict[str, str]],
    location: str,
    env: dict[str, str],
) -> None:
    expect = probe.get("expect", "ok")
    wants_json = bool(probe.get("json", False))
    try:
        result = subprocess.run(
            list(probe["argv"]), cwd=repo, capture_output=True, timeout=PROBE_TIMEOUT, env=env
        )
        code, out = result.returncode, result.stdout
        err = result.stderr
    except (OSError, subprocess.SubprocessError) as exc:
        code, out, err = 1, b"", str(exc).encode()
    stdout = out.decode("utf-8", errors="replace")
    stderr = err.decode("utf-8", errors="replace")
    if expect == "help" and (code != 0 or not stdout.strip()):
        findings.append(
            finding("HG-CLI-HELP", "error", "help probe produced no stdout or failed", location)
        )
    if "\x1b[" in stdout or "\x1b[" in stderr:
        findings.append(finding("HG-CLI-ANSI", "error", "ANSI escape with NO_COLOR=1", location))
    if wants_json:
        try:
            json.loads(stdout.strip())
        except ValueError:
            findings.append(
                finding("HG-CLI-JSON", "error", "stdout is not one JSON document", location)
            )
    if expect == "fail" and (code == 0 or (not wants_json and not stderr.strip())):
        findings.append(
            finding("HG-CLI-STDERR", "error", "failure probe exited 0 or empty stderr", location)
        )
    if _has_emoji(stdout + stderr):
        findings.append(finding("HG-CLI-EMOJI", "error", "decorative emoji", location))
    if expect in {"ok", "help"} and code != 0:
        findings.append(
            finding("HG-CLI-EXIT", "error", f"exit {code} for expect {expect}", location)
        )


def verify_cli(*, spec: Path, repo: Path) -> dict[str, Any]:
    started = time.monotonic()
    findings: list[dict[str, str]] = []
    try:
        probes = _read_probes(spec)
    except (OSError, ValueError, yaml.YAMLError) as exc:
        probes = []
        findings.append(finding("HG-CLI-NO-PROBES", "error", str(exc)[:200], str(spec)))
    failed = 0
    for probe in probes:
        argv = probe.get("argv")
        valid_argv = (
            isinstance(argv, list) and bool(argv) and all(isinstance(item, str) for item in argv)
        )
        if not valid_argv:
            findings.append(finding("HG-CLI-EXIT", "error", "invalid probe argv", str(spec)))
            failed += 1
            continue
        before = len(findings)
        location = " ".join(argv)
        try:
            env = _probe_env(probe, tui=bool(probe.get("tui")))
        except ValueError as exc:
            findings.append(finding("HG-CLI-BAD-PROBE", "error", f"{exc}: {location}", location))
            failed += 1
            continue
        if probe.get("tui"):
            _run_tui(probe, repo, findings, location, env)
        else:
            _run_cli(probe, repo, findings, location, env)
        failed += len(findings) > before
    metrics = {"probes_run": len(probes), "probes_failed": failed}
    return build_report(
        layer="cli",
        findings=findings,
        metrics=metrics,
        summary=f"CLI verify: probes={len(probes)} failed={failed} findings={len(findings)}",
        started=started,
        repo=repo,
        artifacts=[str(spec)],
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="hkit CLI/TUI verifier")
    parser.add_argument("--spec", type=Path, required=True)
    parser.add_argument("--repo", type=Path, default=Path("."))
    parser.add_argument("--out", type=Path)
    args = parser.parse_args(argv)
    report = verify_cli(spec=args.spec, repo=args.repo)
    target = write_report(report, args.out, args.repo)
    print_verdict(report, target)
    return exit_code(report)


if __name__ == "__main__":
    raise SystemExit(main())
