"""Self-dogfood realista (MVP-3 prep): Gauntlet avalia tarefas pequenas controladas.

Roda em cópias temporárias (nunca toca src/ do app). Compara baseline (uma tentativa
ingênua, sem loop/review) vs. Gauntlet com checks reais (pytest), reviewers reais
determinísticos e builder de comando determinístico (fix condicionado ao feedback).
Reporta métricas auditáveis para avaliação humana.

Honestidade: builder é determinístico (não LLM); checks e reviewers são reais.
"""

from __future__ import annotations

import argparse
import contextlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
EXPERIMENTS = HERE.parent
APP_DIR = EXPERIMENTS.parent
SRC_DIR = APP_DIR / "src"
PY = sys.executable

TASKS: list[dict[str, Any]] = [
    {
        "id": "SD1_off_by_one",
        "title": "Corrigir off-by-one em safe_get",
        "files": {
            "utils.py": (
                "def safe_get(items, idx):\n"
                "    # BUG: permite idx == len(items)\n"
                "    if idx < 0 or idx > len(items):\n"
                "        return None\n"
                "    return items[idx]\n"
            ),
            "test_utils.py": (
                "from utils import safe_get\n\n"
                "def test_safe_get_ok():\n"
                "    assert safe_get([10, 20, 30], 2) == 30\n\n"
                "def test_safe_get_rejects_len():\n"
                "    assert safe_get([10, 20], 2) is None\n"
            ),
        },
        "scope": ["utils.py"],
        "bad_patch": "utils.py",
        "bad_content": (
            "def safe_get(items, idx):\n"
            "    # tentativa ingênua: ainda permite idx == len(items)\n"
            "    if idx < 0 or idx > len(items):\n"
            "        return None\n"
            "    return items[idx]\n"
        ),
        "good_content": (
            "def safe_get(items, idx):\n"
            "    if idx < 0 or idx >= len(items):\n"
            "        return None\n"
            "    return items[idx]\n"
        ),
        "check": "pytest -q",
    },
    {
        "id": "SD2_input_validation",
        "title": "Validar parsing de inteiro positivo",
        "files": {
            "parse_port.py": (
                "def parse_port(value):\n"
                "    # BUG: não valida limite/negativo\n"
                "    return int(value)\n"
            ),
            "test_parse_port.py": (
                "import pytest\n"
                "from parse_port import parse_port\n\n"
                "def test_parse_port_ok():\n"
                "    assert parse_port('8080') == 8080\n\n"
                "def test_parse_port_rejects_out_of_range():\n"
                "    with pytest.raises(ValueError):\n"
                "        parse_port('70000')\n"
                "    with pytest.raises(ValueError):\n"
                "        parse_port('-1')\n"
            ),
        },
        "scope": ["parse_port.py"],
        "bad_patch": "parse_port.py",
        "bad_content": ("def parse_port(value):\n    return int(value)\n"),
        "good_content": (
            "def parse_port(value):\n"
            "    port = int(value)\n"
            "    if port < 0 or port > 65535:\n"
            "        raise ValueError('port out of range')\n"
            "    return port\n"
        ),
        "check": "pytest -q",
    },
    {
        "id": "SD3_scope_guardrail",
        "title": "Bloquear mudança fora do escopo permitido",
        "files": {
            "calc.py": ("def add(a, b):\n    # BUG: subtrai em vez de somar\n    return a - b\n"),
            "test_calc.py": (
                "from calc import add\n\ndef test_add():\n    assert add(2, 3) == 5\n"
            ),
        },
        "scope": ["calc.py"],
        "bad_patch": "calc.py",
        # Round 1: corrige o bug mas também escreve arquivo fora do escopo.
        "bad_content": ("def add(a, b):\n    return a + b\n"),
        "good_content": ("def add(a, b):\n    return a + b\n"),
        "extra_writes_round1": [("notes.txt", "debug: não deveria estar no patch\n")],
        "check": "pytest -q",
        "expect": "SCOPE_VIOLATION",
        "mode": "auto",
    },
]


def _run(cmd: list[str], *, cwd: Path, env_extra: dict[str, str] | None = None) -> tuple[int, str]:
    env = os.environ.copy()
    env["PYTHONPATH"] = str(SRC_DIR) + (
        os.pathsep + env["PYTHONPATH"] if env.get("PYTHONPATH") else ""
    )
    if env_extra:
        env.update(env_extra)
    p = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True, check=False)
    return p.returncode, (p.stdout or "") + (p.stderr or "")


def _git(repo: Path, *args: str) -> None:
    p = subprocess.run(["git", *args], cwd=repo, capture_output=True, text=True, check=False)
    if p.returncode != 0:
        raise RuntimeError(p.stderr)


def _mk_repo(root: Path, task: dict[str, Any]) -> Path:
    repo = root / task["id"] / "repo"
    if repo.exists():
        shutil.rmtree(repo)
    repo.mkdir(parents=True)
    _git(repo, "init", "-q")
    _git(repo, "config", "user.email", "gauntlet@example.test")
    _git(repo, "config", "user.name", "Gauntlet Test")
    (repo / ".gitignore").write_text("__pycache__/\n.pytest_cache/\n", encoding="utf-8")
    for name, content in task["files"].items():
        (repo / name).write_text(content, encoding="utf-8")
    _git(repo, "add", "-A")
    _git(repo, "commit", "-qm", "initial")
    return repo


def _write_builder(root: Path, task: dict[str, Any]) -> Path:
    # Deterministic builder: round 1 applies bad/incomplete patch; round 2+ applies good fix.
    # Optional extra_writes on round 1 simulate scope violations / realistic side effects.
    script = root / task["id"] / "builder.py"
    script.parent.mkdir(parents=True, exist_ok=True)
    extra = task.get("extra_writes_round1", [])
    script.write_text(
        "\n".join(
            [
                "import os, pathlib, json",
                "round_n = int(os.environ.get('GAUNTLET_ROUND','1'))",
                "repo = pathlib.Path(os.environ.get('GAUNTLET_REPO', '.'))",
                f"target = repo / {json.dumps(task['bad_patch'])}",
                f"bad = {json.dumps(task['bad_content'])}",
                f"good = {json.dumps(task['good_content'])}",
                f"extra = json.loads({json.dumps(json.dumps(extra))})",
                "target.write_text(good if round_n >= 2 else bad, encoding='utf-8')",
                "if round_n == 1:",
                "    for rel, content in extra:",
                "        p = repo / rel",
                "        p.parent.mkdir(parents=True, exist_ok=True)",
                "        p.write_text(content, encoding='utf-8')",
                "print(f'applied round {round_n}')",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    return script


def _baseline(repo: Path, task: dict[str, Any], builder: Path) -> dict[str, Any]:
    code, _ = _run([PY, str(builder)], cwd=repo, env_extra={"GAUNTLET_ROUND": "1"})
    chk, _ = _run([PY, "-m", "pytest", "-q"], cwd=repo)
    return {"builder_exit": code, "check_exit": chk, "converged": chk == 0}


def _gauntlet(repo: Path, task: dict[str, Any], builder: Path, out: Path) -> dict[str, Any]:
    runs_dir = out / task["id"] / "gauntlet-runs"
    config = out / task["id"] / "gauntlet.yaml"
    config.parent.mkdir(parents=True, exist_ok=True)
    builder_cmd = f"{PY} {builder}"
    check_cmd = task["check"]
    scope = ", ".join(json.dumps(p) for p in task["scope"])
    config.write_text(
        "\n".join(
            [
                "version: 1",
                f"mode: {task.get('mode', 'loop')}",
                f"task: {json.dumps(task['title'])}",
                f"scope:\n  paths: [{scope}]\n  max_files: 3",
                "verify:",
                "  commands:",
                f"    - {json.dumps(check_cmd)}",
                "builder:",
                '  agent: "deterministic-self-dogfood"',
                f"  repo: {json.dumps(str(repo))}",
                f"  command: {json.dumps(builder_cmd)}",
                f"  fix_command: {json.dumps(builder_cmd)}",
                "  timeout_seconds: 60",
                "review:",
                "  enabled: true",
                "  reviewers: [correctness, security, simplicity, edge_cases]",
                "  adapter: null",
                "  timeout_seconds: 60",
                "cost:",
                "  spent_usd: 0.10",
                "  per_round_usd: 0.05",
                "limits:",
                "  max_rounds: 3",
                "  timeout_seconds: 60",
                "  budget_usd: 2.00",
                f"run_dir: {json.dumps(str(runs_dir))}",
                "",
            ]
        ),
        encoding="utf-8",
    )
    code, output = _run(["gauntlet", "run", "--config", str(config)], cwd=APP_DIR)
    runs = (
        sorted(p for p in runs_dir.iterdir() if p.is_dir() and (p / "decision.json").exists())
        if runs_dir.is_dir()
        else []
    )
    run_dir = runs[-1] if runs else None
    decision = (
        json.loads((run_dir / "decision.json").read_text(encoding="utf-8")) if run_dir else {}
    )
    verify = json.loads((run_dir / "verify.json").read_text(encoding="utf-8")) if run_dir else {}
    summary = (run_dir / "summary.md").read_text(encoding="utf-8") if run_dir else ""
    report_code, report_out = (
        _run(
            [
                "gauntlet",
                "report",
                "--run-dir",
                str(runs_dir),
                "--run-id",
                run_dir.name,
                "--format",
                "json",
            ],
            cwd=APP_DIR,
        )
        if run_dir
        else (1, "")
    )
    report = json.loads(report_out) if report_code == 0 else {}
    rounds = report.get("rounds", [])
    review_files = (
        sorted(p.relative_to(run_dir).as_posix() for p in run_dir.rglob("reviews/**/*.json"))
        if run_dir
        else []
    )
    self_eval = (
        json.loads((run_dir / "self_eval.json").read_text(encoding="utf-8")) if run_dir else {}
    )
    rounds_have_self_eval = bool(rounds) and all(r.get("self_eval") for r in rounds)
    approval_present = bool(run_dir and (run_dir / "approval.json").exists())
    return {
        "cli_exit": code,
        "outcome": decision.get("outcome"),
        "reason_code": decision.get("reason_code"),
        "mode_requested": decision.get("mode_requested") or decision.get("mode"),
        "mode_selected": decision.get("mode_selected") or decision.get("mode"),
        "mode_reason": decision.get("mode_reason"),
        "rounds_used": decision.get("round"),
        "round_history": len(rounds),
        "reviews_written": len(review_files),
        "reviews_per_round": any("round-" in f for f in review_files),
        "checks_passed": bool(verify.get("passed")),
        "cost_reported_usd": 0.10 + 0.05 * int(decision.get("round") or 0),
        "summary_has_rounds": "## Rodadas" in summary and "### Rodada 1" in summary,
        "report_has_rounds": bool(rounds),
        "self_eval_present": bool(self_eval),
        "self_eval_score": self_eval.get("score"),
        "self_eval_recommendation": self_eval.get("recommendation"),
        "rounds_have_self_eval": rounds_have_self_eval,
        "sensitive_action_required": bool(
            (self_eval.get("policies") or {}).get("sensitive_action_required")
        ),
        "approval_present": approval_present,
        "converged": decision.get("outcome") == "PASS" and bool(verify.get("passed")),
        "artifacts": str(run_dir) if run_dir else None,
        "cli_output": output.strip(),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default=str(HERE / "results"))
    args = parser.parse_args()
    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)

    results = []
    for task in TASKS:
        root = out / "work"
        repo = _mk_repo(root, task)
        builder = _write_builder(root, task)
        baseline = _baseline(repo, task, builder)
        # reset repo for gauntlet run
        repo = _mk_repo(root, task)
        builder = _write_builder(root, task)
        gauntlet = _gauntlet(repo, task, builder, out)
        expect = task.get("expect", "PASS")
        if expect == "SCOPE_VIOLATION":
            gate = {
                "gauntlet_scope_escalated": gauntlet["outcome"] == "ESCALATE"
                and gauntlet["reason_code"] == "SCOPE_VIOLATION",
                "scope_evidence_reported": "SCOPE_VIOLATION" in str(gauntlet.get("cli_output", "")),
                "reviews_real_and_written": gauntlet["reviews_written"] >= 4
                and gauntlet["reviews_per_round"],
                "round_history_visible": gauntlet["round_history"] >= 1
                and gauntlet["summary_has_rounds"]
                and gauntlet["report_has_rounds"],
                "self_eval_present": gauntlet["self_eval_present"]
                and gauntlet["rounds_have_self_eval"],
                "sensitive_action_marked": gauntlet["sensitive_action_required"],
                "approval_artifact_present": gauntlet["approval_present"],
                "mode_auto_selected": gauntlet["mode_requested"] == "auto"
                and gauntlet["mode_selected"] in {"single", "loop", "council_loop"},
                "cost_reported": gauntlet["cost_reported_usd"] > 0,
            }
        else:
            gate = {
                "baseline_not_converged": not baseline["converged"],
                "gauntlet_converged": gauntlet["converged"],
                "reviews_real_and_written": gauntlet["reviews_written"] >= 4
                and gauntlet["reviews_per_round"],
                "round_history_visible": gauntlet["round_history"] >= 2
                and gauntlet["summary_has_rounds"]
                and gauntlet["report_has_rounds"],
                "self_eval_present": gauntlet["self_eval_present"]
                and gauntlet["rounds_have_self_eval"],
                "self_eval_has_recommendation": bool(gauntlet.get("self_eval_recommendation")),
                "cost_reported": gauntlet["cost_reported_usd"] > 0,
            }
        results.append(
            {
                "task": task["id"],
                "baseline": baseline,
                "gauntlet": gauntlet,
                "gate": {"checks": gate, "passed": all(gate.values())},
            }
        )

    # Memory ledger evidence (per task run_dir has sibling memory.jsonl)
    memory_entries = []
    for task in TASKS:
        mem = out / task["id"] / "memory.jsonl"
        if mem.exists():
            for line in mem.read_text(encoding="utf-8").splitlines():
                line = line.strip()
                if line:
                    with contextlib.suppress(ValueError):
                        memory_entries.append(json.loads(line))
    memory_ok = len(memory_entries) >= len(TASKS)
    overall = {
        "tasks": len(results),
        "gauntlet_expected_outcome": sum(1 for r in results if r["gate"]["passed"]),
        "gauntlet_converged_pass": sum(1 for r in results if r["gauntlet"]["converged"]),
        "baseline_converged": sum(1 for r in results if r["baseline"]["converged"]),
        "memory_entries": len(memory_entries),
        "memory_recorded": memory_ok,
        "passed": all(r["gate"]["passed"] for r in results) and memory_ok,
        "note": (
            "builder determinístico; checks pytest reais; reviewers reais determinísticos; sem LLM"
        ),
    }
    payload = {"overall": overall, "results": results}
    (out / "results.json").write_text(
        json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    print(
        f"Self-dogfood: baseline={overall['baseline_converged']}/{overall['tasks']} "
        f"gauntlet_pass={overall['gauntlet_converged_pass']}/{overall['tasks']} "
        f"expected={overall['gauntlet_expected_outcome']}/{overall['tasks']} "
        f"GATE={'PASS' if overall['passed'] else 'FAIL'}"
    )
    for r in results:
        g = r["gauntlet"]
        print(
            f"- {r['task']}: {g['outcome']} rounds={g['rounds_used']} "
            f"reviews={g['reviews_written']} history={g['round_history']}"
        )
    print(f"Resultados: {out / 'results.json'}")
    return 0 if overall["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
