"""Planner/Council determinístico padrão (stdlib, read-only).

Lê pacote JSON de GAUNTLET_PLAN_INPUT (ou argv[1]) e imprime plan.json no stdout.
Não é LLM: gera síntese determinística a partir de task/criteria/mode.
"""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path
from typing import Any


def plan(package: dict[str, Any]) -> dict[str, Any]:
    task = str(package.get("task") or "").strip()
    criteria = package.get("criteria") or []
    mode = str(package.get("mode") or "loop")
    criteria = [str(c) for c in criteria if str(c).strip()] if isinstance(criteria, list) else []
    title = task.splitlines()[0][:120] if task else "tarefa"
    proposals = [
        {
            "title": "mudança mínima",
            "summary": (
                "Aplicar a menor mudança que satisfaça os checks determinísticos e o escopo."
            ),
        },
        {
            "title": "mudança defensiva",
            "summary": (
                "Além do fix, adicionar guarda/validação quando evidenciado por checks "
                "ou critérios."
            ),
        },
    ]
    selected = proposals[0]
    synthesis = (
        f"Modo {mode}: executar '{title}' com foco em checks determinísticos. "
        f"Critérios considerados: {len(criteria)}. "
        "Selecionada proposta de mudança mínima; escalar se houver violação de escopo "
        "ou bloqueio crítico."
    )
    return {
        "schema_version": 1,
        "status": "OK",
        "proposals": proposals,
        "selected": selected,
        "synthesis": synthesis,
        "criteria": criteria,
    }


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)
    input_path = args[0] if args else os.environ.get("GAUNTLET_PLAN_INPUT", "")
    if not input_path:
        print("uso: planner.py <input.json>", file=sys.stderr)
        return 2
    try:
        package = json.loads(Path(input_path).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        print("input.json inválido", file=sys.stderr)
        return 2
    if not isinstance(package, dict):
        package = {}
    print(json.dumps(plan(package), indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
