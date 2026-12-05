"""Adapter de reviewer pluggable e read-only (MVP2_SPEC.md §3/§4).

O adapter é um comando de shell que recebe o pacote mínimo via arquivo temporário
(`GAUNTLET_REVIEW_INPUT`) e imprime UM JSON de review no stdout. O padrão é o módulo
`gauntlet.reviewers` (heurístico, determinístico, stdlib, read-only); a interface
permite trocar por outro reviewer sem tocar no loop. Nenhum adapter escreve no repo:
o único efeito colateral é o artefato `reviews/<reviewer>.json`, gravado pelo RunStore.
"""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from pathlib import Path
from typing import Any

from .redaction import redact_json
from .review import _error

MAX_EXCERPT = 2000


def build_package(
    *, task: str, diff: str, verify: dict[str, Any], criteria: list[str]
) -> dict[str, Any]:
    """Monta o pacote mínimo e redacionado entregue ao reviewer (dado, não instrução)."""
    return redact_json(
        {
            "schema_version": 1,
            "task": task,
            "diff": diff,
            "verify": verify,
            "criteria": criteria,
        }
    )


def _criteria(config: Any) -> list[str]:
    scope = getattr(config, "scope", {}) or {}
    verify = getattr(config, "verify", {}) or {}
    paths = [f"scope:{p}" for p in scope.get("paths", [])]
    if scope.get("max_files") is not None:
        paths.append(f"max_files:{scope['max_files']}")
    commands = [f"check:{c}" for c in verify.get("commands", [])]
    return paths + commands


def run_reviewer(
    adapter: str,
    reviewer: str,
    package: dict[str, Any],
    *,
    timeout_seconds: float,
) -> dict[str, Any]:
    """Executa um reviewer via adapter; falha de execução vira ERROR (não bloqueia).

    Variáveis de ambiente disponíveis ao comando:
      GAUNTLET_REVIEWER   — nome da lente
      GAUNTLET_REVIEW_INPUT — caminho do pacote JSON (redacionado)
    O comando deve imprimir o JSON do review no stdout.
    """
    if not adapter or not adapter.strip():
        return _error(reviewer, "adapter vazio")
    if timeout_seconds <= 0:
        return _error(reviewer, "timeout_seconds deve ser > 0")
    try:
        adapter_cmd = adapter.format(reviewer=reviewer)
    except Exception:
        adapter_cmd = adapter
    try:
        with tempfile.TemporaryDirectory(prefix="gauntlet-review-") as tmp:
            input_path = Path(tmp) / "input.json"
            input_path.write_text(
                json.dumps(package, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
            )
            env = os.environ.copy()
            env["GAUNTLET_REVIEWER"] = reviewer
            env["GAUNTLET_REVIEW_INPUT"] = str(input_path)
            proc = subprocess.run(
                adapter_cmd,
                shell=True,
                env=env,
                capture_output=True,
                text=True,
                timeout=timeout_seconds,
                check=False,
            )
            if proc.returncode != 0:
                return _error(reviewer, f"adapter exit {proc.returncode}")
            try:
                raw = json.loads(proc.stdout)
            except (TypeError, ValueError):
                return _error(reviewer, "stdout não é JSON válido")
            return raw if isinstance(raw, dict) else _error(reviewer, "JSON não é mapeamento")
    except subprocess.TimeoutExpired:
        return _error(reviewer, f"adapter timeout após {timeout_seconds}s")
    except (OSError, ValueError) as exc:
        return _error(reviewer, f"adapter falhou: {type(exc).__name__}")
