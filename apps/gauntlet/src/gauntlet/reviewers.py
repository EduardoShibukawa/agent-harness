"""Reviewers determinísticos reais (read-only, stdlib-only) — MVP2_SPEC.md §3/§4.

Quatro lentes (`security`, `correctness`, `simplicity`, `edge_cases`) derivam achados
de sinais reais do pacote mínimo: linhas adicionadas/removidas do diff, métricas do
diff e o resultado dos checks em `verify.checks`. Não há LLM, não há cenários e
nenhum achado é inventado: toda conclusão carrega `reason_code` e `evidence`
ancorados em uma linha real do diff/check.

Uso (via adapter): python -m gauntlet.reviewers <reviewer> "$GAUNTLET_REVIEW_INPUT"
Também aceita `GAUNTLET_REVIEWER` / `GAUNTLET_REVIEW_INPUT` sem argumentos.
"""

from __future__ import annotations

import json
import os
import re
import sys
from pathlib import Path
from typing import Any

from .redaction import redact
from .review import REVIEWERS

MAX_EVIDENCE = 240
MAX_FINDINGS = 8


def _clean(line: str) -> str:
    """Remove o prefixo '+'/'−' do diff e limita/redaciona a evidência."""
    stripped = line[1:] if line[:1] in ("+", "-") else line
    return redact(stripped.strip())[:MAX_EVIDENCE]


def _added(diff: str) -> list[str]:
    return [
        line for line in diff.splitlines() if line.startswith("+") and not line.startswith("+++")
    ]


def _removed(diff: str) -> list[str]:
    return [
        line for line in diff.splitlines() if line.startswith("-") and not line.startswith("---")
    ]


def _finding(severity: str, reason_code: str, message: str, evidence: str) -> dict[str, str]:
    return {
        "severity": severity,
        "reason_code": reason_code,
        "message": message,
        "evidence": _clean(evidence),
    }


def _result(reviewer: str, findings: list[dict[str, str]], summaries: list[str]) -> dict[str, Any]:
    """Monta o JSON do contrato; BLOCK exige finding critical com evidence real."""
    severity_order = {"low": 0, "medium": 1, "high": 2, "critical": 3}
    findings = findings[:MAX_FINDINGS]
    top = max((severity_order.get(f["severity"], 0) for f in findings), default=-1)
    severity = next((name for name, rank in severity_order.items() if rank == top), "low")
    block = any(f["severity"] == "critical" and f["evidence"] for f in findings)
    verdict = "BLOCK" if block else ("CONCERN" if findings else "CLEAN")
    detail = "; ".join(summaries) if summaries else ("nenhum achado" if not findings else "")
    return {
        "schema_version": 1,
        "reviewer": reviewer,
        "verdict": verdict,
        "severity": severity if findings else "low",
        "findings": findings,
        "summary": f"{reviewer}: {detail}.",
    }


# --- segurança -------------------------------------------------------------

_SECRET = re.compile(
    r"""(?ix)
    \b(?:secret|token|password|passwd|api[_-]?key|access[_-]?key|private[_-]?key)\b
    .*?[=:]
    .*?(?:\[REDACTED\]|["'][^"']{6,}["'])"""
)
_SECRET_TOKEN = re.compile(
    r"\b(?:sk-[A-Za-z0-9_-]{8,}|gh[pousr]_[A-Za-z0-9_]{16,}|AKIA[0-9A-Z]{12,})\b"
)
_EVAL = re.compile(r"\b(?:eval|exec)\s*\(")
_INPUT_HINT = re.compile(r"(?i)\b(?:input|request|argv|param|user|payload|data)\b")
_SHELL_TRUE = re.compile(r"\bshell\s*=\s*True\b")
_SQL = re.compile(
    r"""(?ix)\b(?:select|insert\s+into|update|delete\s+from)\b
    .*?(?:\+\s*\w+|%\s*\(|f["'])"""
)
_PICKLE_LOADS = re.compile(r"\bpickle\.loads?\s*\(")


def _security(diff: str) -> tuple[list[dict[str, str]], list[str]]:
    findings: list[dict[str, str]] = []
    summaries: list[str] = []
    for line in _added(diff):
        if _SECRET_TOKEN.search(line) or _SECRET.search(line):
            findings.append(
                _finding("critical", "HARDCODED_SECRET", "segredo embutido no diff", line)
            )
            summaries.append("segredo embutido detectado")
        elif _EVAL.search(line):
            severity = "critical" if _INPUT_HINT.search(line) else "high"
            message = (
                "eval/exec com entrada não confiável" if severity == "critical" else "eval/exec"
            )
            findings.append(_finding(severity, "DANGEROUS_EVAL", message, line))
            summaries.append("eval/exec inseguro")
        elif _SHELL_TRUE.search(line):
            findings.append(_finding("medium", "SHELL_TRUE", "shell=True em subprocess", line))
            summaries.append("shell=True")
        elif _SQL.search(line):
            findings.append(
                _finding("high", "SQL_STRING_BUILD", "SQL montada por concatenação", line)
            )
            summaries.append("SQL concatenado")
        elif _PICKLE_LOADS.search(line):
            findings.append(
                _finding("high", "PICKLE_LOAD", "desserialização pickle de dados", line)
            )
            summaries.append("pickle.loads")
    return findings, summaries


# --- corretude -------------------------------------------------------------

_ASSERT = re.compile(r"\bassert\b")
_CRITICAL_TODO = re.compile(
    r"(?i)#\s*(?:TODO|FIXME|XXX)\b.*(?:critical|urgent|bug|fix|security|broken)"
)
_EXCEPT = re.compile(r"""(?i)^\s*except\b""")
_PASS = re.compile(r"""(?i)^\s*pass\s*$""")


def _correctness(package: dict[str, Any]) -> tuple[list[dict[str, str]], list[str]]:
    findings: list[dict[str, str]] = []
    summaries: list[str] = []
    verify = package.get("verify")
    checks = verify.get("checks", []) if isinstance(verify, dict) else []
    for check in checks:
        if not isinstance(check, dict) or check.get("passed"):
            continue
        command = str(check.get("command") or check.get("name") or "check")
        excerpt = str(check.get("excerpt") or "").strip().splitlines()
        evidence = excerpt[-1] if excerpt else f"{command} (exit {check.get('exit_code')})"
        findings.append(_finding("high", "CHECK_FAILED", f"check falhou: {command}", evidence))
        summaries.append("check falhou")

    for line in _removed(diff := str(package.get("diff") or "")):
        if _ASSERT.search(line):
            findings.append(_finding("high", "ASSERT_REMOVED", "assert removido", line))
            summaries.append("assert removido")

    added = _added(diff)
    for idx, line in enumerate(added):
        body = line[1:]  # remove o prefixo '+' antes de casar padrões ancorados
        if _CRITICAL_TODO.search(body):
            findings.append(_finding("low", "CRITICAL_TODO", "TODO crítico adicionado", line))
            summaries.append("TODO crítico")
        if _EXCEPT.search(body):
            window = [next_line[1:] for next_line in added[idx + 1 : idx + 3]]
            if any(_PASS.search(next_line) for next_line in window):
                findings.append(
                    _finding("medium", "SWALLOWED_EXCEPTION", "exceção engolida com pass", line)
                )
                summaries.append("exceção engolida")
    return findings, summaries


# --- simplicidade ----------------------------------------------------------

_FILE_HEADER = re.compile(r"^\+\+\+ b/(.+)$")
_DEF = re.compile(r"^\s*(?:async\s+)?def\s+\w+\s*\(")
_LARGE_FUNCTION_LINES = 40
_LARGE_DIFF_LINES = 80
_LARGE_FILE_COUNT = 3


def _simplicity(diff: str) -> tuple[list[dict[str, str]], list[str]]:
    findings: list[dict[str, str]] = []
    summaries: list[str] = []
    added = _added(diff)
    files = {match.group(1) for line in diff.splitlines() if (match := _FILE_HEADER.match(line))}
    if len(files) > _LARGE_FILE_COUNT:
        findings.append(
            _finding(
                "medium",
                "LARGE_FILE_COUNT",
                f"{len(files)} arquivos tocados (limite {_LARGE_FILE_COUNT})",
                ", ".join(sorted(files)[:5]),
            )
        )
        summaries.append("muitos arquivos")
    if len(added) > _LARGE_DIFF_LINES:
        findings.append(
            _finding(
                "medium",
                "LARGE_DIFF",
                f"{len(added)} linhas adicionadas (limite {_LARGE_DIFF_LINES})",
                added[0] if added else "(diff)",
            )
        )
        summaries.append("diff grande")

    # Maior função adicionada: conta linhas de corpo até dedent.
    current: dict[str, int] | None = None
    for line in added:
        body = line[1:]
        if match := _DEF.match(body):
            if current and current["lines"] > _LARGE_FUNCTION_LINES:
                findings.append(
                    _finding(
                        "medium",
                        "LARGE_FUNCTION",
                        "função adicionada muito longa",
                        current["name"],
                    )
                )
                summaries.append("função longa")
            current = {"name": body.strip()[:MAX_EVIDENCE], "lines": 0}
            continue
        if current is None or not body.strip():
            continue
        indent = len(body) - len(body.lstrip())
        if indent == 0:
            if current["lines"] > _LARGE_FUNCTION_LINES:
                findings.append(
                    _finding(
                        "medium",
                        "LARGE_FUNCTION",
                        "função adicionada muito longa",
                        current["name"],
                    )
                )
                summaries.append("função longa")
            current = None
        else:
            current["lines"] += 1
    if current and current["lines"] > _LARGE_FUNCTION_LINES:
        findings.append(
            _finding(
                "medium",
                "LARGE_FUNCTION",
                "função adicionada muito longa",
                current["name"],
            )
        )
        summaries.append("função longa")
    return findings, summaries


# --- casos-limite ----------------------------------------------------------

_PARSE = re.compile(r"\b(?:int|float|json\.loads|datetime\.strptime)\s*\(")
_GUARD = re.compile(r"(?i)\b(?:if|try|except|raise|validate|isinstance)\b")
_INDEX = re.compile(r"\[\s*(?:0|-1)\s*\]")
_NONE_CMP = re.compile(r"(?:==|!=)\s*None\b")


def _edge_cases(diff: str) -> tuple[list[dict[str, str]], list[str]]:
    findings: list[dict[str, str]] = []
    summaries: list[str] = []
    added = _added(diff)
    for idx, line in enumerate(added):
        window = added[max(0, idx - 2) : idx]
        guarded = any(_GUARD.search(prev) for prev in window)
        if _PARSE.search(line) and not guarded:
            findings.append(
                _finding("medium", "UNVALIDATED_PARSE", "parsing sem validação visível", line)
            )
            summaries.append("parsing sem validação")
        if _INDEX.search(line) and not guarded:
            findings.append(
                _finding("medium", "UNCHECKED_INDEX", "indexação sem checagem de limite", line)
            )
            summaries.append("indexação sem checagem")
        if _NONE_CMP.search(line):
            findings.append(
                _finding("low", "NONE_COMPARISON", "comparação com None via == / !=", line)
            )
            summaries.append("comparação com None")
    return findings, summaries


_LENSES = {
    "security": lambda pkg: _security(str(pkg.get("diff") or "")),
    "correctness": _correctness,
    "simplicity": lambda pkg: _simplicity(str(pkg.get("diff") or "")),
    "edge_cases": lambda pkg: _edge_cases(str(pkg.get("diff") or "")),
}


def review(reviewer: str, package: dict[str, Any]) -> dict[str, Any]:
    """Aplica uma lente ao pacote mínimo; review desconhecido vira ERROR (fail-closed)."""
    if reviewer not in REVIEWERS:
        return {
            "schema_version": 1,
            "reviewer": reviewer,
            "verdict": "ERROR",
            "severity": "low",
            "findings": [],
            "summary": f"reviewer desconhecido: {reviewer}",
        }
    if not isinstance(package, dict):
        package = {}
    findings, summaries = _LENSES[reviewer](package)
    return _result(reviewer, findings, summaries)


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)
    reviewer = args[0] if args else os.environ.get("GAUNTLET_REVIEWER", "")
    input_path = args[1] if len(args) > 1 else os.environ.get("GAUNTLET_REVIEW_INPUT", "")
    if not reviewer or not input_path:
        print("uso: reviewers.py <reviewer> <input.json>", file=sys.stderr)
        return 2
    try:
        package = json.loads(Path(input_path).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        print("input.json inválido", file=sys.stderr)
        return 2
    if not isinstance(package, dict):
        package = {}
    print(json.dumps(review(reviewer, package), indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
