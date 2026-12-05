"""Executa comandos de verificação determinísticos com timeout e monta verify.json."""

from __future__ import annotations

import subprocess
import time
from collections.abc import Mapping
from datetime import UTC, datetime
from typing import Any

from .redaction import redact

MAX_EXCERPT = 2000


def _excerpt(text: str) -> str:
    """Redaction antes de qualquer coisa; limita tamanho do trecho gravado."""
    return redact(text).strip()[-MAX_EXCERPT:]


def _normalize(command: str | Mapping[str, str]) -> tuple[str, str]:
    """Aceita `str` (name == command) ou `{"name": ..., "command": ...}`."""
    if isinstance(command, str):
        return command, command
    return str(command.get("name", command["command"])), str(command["command"])


def run_commands(
    commands: list[str | Mapping[str, str]],
    *,
    run_id: str,
    round_number: int,
    timeout_seconds: float,
    dry_run: bool = False,
    cwd: str | None = None,
) -> dict[str, Any]:
    """Roda cada comando via shell; timeout é por comando e limitado pelo timeout do run."""
    round_started = time.monotonic()
    started_at = datetime.now(UTC).isoformat()
    checks: list[dict[str, Any]] = []
    for item in commands:
        name, command = _normalize(item)
        started = time.monotonic()
        if dry_run:
            checks.append(
                {
                    "name": name,
                    "command": command,
                    "exit_code": None,
                    "passed": True,
                    "duration_ms": 0,
                    "excerpt": "[dry-run]",
                    "dry_run": True,
                }
            )
            continue
        try:
            proc = subprocess.run(
                command,
                shell=True,
                capture_output=True,
                text=True,
                timeout=timeout_seconds,
                check=False,
                cwd=cwd,
            )
            exit_code = proc.returncode
            output = (proc.stdout or "") + (proc.stderr or "")
        except subprocess.TimeoutExpired as exc:
            exit_code = 124
            output = f"TIMEOUT após {timeout_seconds}s"
            if exc.output:
                output += "\n" + (
                    exc.output
                    if isinstance(exc.output, str)
                    else exc.output.decode("utf-8", "replace")
                )
        except OSError as exc:
            exit_code = 127
            output = f"EXEC ERROR: {exc}"
        checks.append(
            {
                "name": name,
                "command": command,
                "exit_code": exit_code,
                "passed": exit_code == 0,
                "duration_ms": int((time.monotonic() - started) * 1000),
                "excerpt": _excerpt(output),
                "dry_run": False,
            }
        )
    ended_at = datetime.now(UTC).isoformat()
    return {
        "schema_version": 1,
        "run_id": run_id,
        "round": round_number,
        "passed": all(check["passed"] for check in checks),
        "checks": checks,
        "timing": {
            "started_at": started_at,
            "ended_at": ended_at,
            "duration_seconds": round(time.monotonic() - round_started, 6),
        },
        "dry_run": dry_run,
        "redacted": True,
    }


DEFAULT_HKIT_COMMAND = "hkit verify --diff --ratchet --layer all"


def hkit_check(config: Any) -> dict[str, str] | None:
    """Check extra opcional; None se desabilitado. Binário ausente falha (127), nunca crash."""
    # Aceita tanto um dict quanto o dataclass Config (que expõe .verify).
    verify = config.verify or {} if hasattr(config, "verify") else config.get("verify") or {}
    if not verify.get("hkit_verify"):
        return None
    command = verify.get("hkit_command") or DEFAULT_HKIT_COMMAND
    return {"name": "hkit-verify", "command": str(command)}
