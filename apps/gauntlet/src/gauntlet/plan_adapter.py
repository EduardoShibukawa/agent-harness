"""Adapter plugável para plan/council (comando de shell)."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from pathlib import Path
from typing import Any

from .plan import _error
from .redaction import redact_json


def build_package(*, task: str, criteria: list[str], mode: str) -> dict[str, Any]:
    return redact_json(
        {
            "schema_version": 1,
            "task": task,
            "criteria": criteria,
            "mode": mode,
        }
    )


def run_plan(adapter: str, package: dict[str, Any], *, timeout_seconds: float) -> dict[str, Any]:
    if not adapter or not adapter.strip():
        return _error("adapter vazio")
    if timeout_seconds <= 0:
        return _error("timeout_seconds deve ser > 0")
    try:
        with tempfile.TemporaryDirectory(prefix="gauntlet-plan-") as tmp:
            input_path = Path(tmp) / "input.json"
            input_path.write_text(
                json.dumps(package, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
            )
            env = os.environ.copy()
            env["GAUNTLET_PLAN_INPUT"] = str(input_path)
            proc = subprocess.run(
                adapter,
                shell=True,
                env=env,
                capture_output=True,
                text=True,
                timeout=timeout_seconds,
                check=False,
            )
            if proc.returncode != 0:
                return _error(f"adapter exit {proc.returncode}")
            try:
                raw = json.loads(proc.stdout)
            except (TypeError, ValueError):
                return _error("stdout não é JSON válido")
            return raw if isinstance(raw, dict) else _error("JSON não é mapeamento")
    except subprocess.TimeoutExpired:
        return _error(f"adapter timeout após {timeout_seconds}s")
    except (OSError, ValueError) as exc:
        return _error(f"adapter falhou: {type(exc).__name__}")
