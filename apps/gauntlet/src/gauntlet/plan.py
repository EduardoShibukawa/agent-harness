"""Guardrails puros para estágio de plan/council (opcional). Sem I/O."""

from __future__ import annotations

from typing import Any


def _error(reason: str) -> dict[str, Any]:
    return {
        "schema_version": 1,
        "status": "ERROR",
        "proposals": [],
        "synthesis": f"plan inválido ({reason}); ignorado",
        "selected": None,
    }


def normalize_plan(raw: Any) -> dict[str, Any]:
    if not isinstance(raw, dict):
        return _error("payload não é mapeamento")
    proposals = raw.get("proposals", [])
    if not isinstance(proposals, list):
        return _error("proposals deve ser lista")
    synthesis = raw.get("synthesis", "")
    if not isinstance(synthesis, str) or not synthesis.strip():
        synthesis = "sem síntese"
    selected = raw.get("selected")
    if selected is not None and not isinstance(selected, dict):
        selected = None
    clean_props: list[dict[str, Any]] = []
    for p in proposals[:10]:
        if not isinstance(p, dict):
            continue
        title = str(p.get("title") or "proposal").strip() or "proposal"
        summary = str(p.get("summary") or "").strip()
        clean_props.append({"title": title, "summary": summary})
    return {
        "schema_version": 1,
        "status": "OK",
        "proposals": clean_props,
        "synthesis": synthesis.strip(),
        "selected": selected,
    }
