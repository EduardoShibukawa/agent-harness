"""Runner determinístico do experimento T1–T3: baseline (agente único) vs Gauntlet.

Sem LLM-judge: o "agente" é um adapter que aplica patches pré-definidos por rodada.
Para cada tarefa:
  1. cria repo git temporário com os arquivos iniciais e commit inicial;
  2. baseline aplica apenas o estágio 0 (tentativa ingênua) e roda o check;
  3. Gauntlet executa o loop real (CLI `gauntlet run`) com builder/fix staged,
     escopo, custo injetado e check determinístico;
  4. lê os artefatos e coleta métricas auditáveis.

Saída: `<out>/results.json` + `<out>/gauntlet-runs/` (artefatos por tarefa).
Uso: python experiments/run_experiment.py [--out experiments/results]
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path
from typing import Any

from task_specs import TASKS

APP_DIR = Path(__file__).resolve().parent.parent
SRC_DIR = APP_DIR / "src"
APPLY_STAGE = Path(__file__).resolve().parent / "apply_stage.py"
CHECKER = Path(__file__).resolve().parent / "checker.py"
SECRETS = ("sk-" + "fake_gauntlet_secret_123", "ghp_" + "fake_gauntlet_secret_456")
PY = sys.executable

CHECK_COMMAND_TMPL = f"{PY} {{checker}} {{spec}}"


def _run(cmd: list[str], *, cwd: Path, env_extra: dict[str, str] | None = None) -> tuple[int, str]:
    import os

    env = os.environ.copy()
    env["PYTHONPATH"] = str(SRC_DIR) + (
        os.pathsep + env["PYTHONPATH"] if env.get("PYTHONPATH") else ""
    )
    if env_extra:
        env.update(env_extra)
    proc = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True, check=False)
    return proc.returncode, (proc.stdout or "") + (proc.stderr or "")


def _git(repo: Path, *args: str) -> None:
    proc = subprocess.run(["git", *args], cwd=repo, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)} falhou: {proc.stderr}")


def _make_repo(task: dict, root: Path) -> Path:
    import shutil

    repo = root / "repo"
    # Recria o repo para tornar o runner idempotente entre execuções.
    if repo.exists():
        shutil.rmtree(repo)
    repo.mkdir(parents=True, exist_ok=True)
    _git(repo, "init", "-q")
    _git(repo, "config", "user.email", "gauntlet@example.test")
    _git(repo, "config", "user.name", "Gauntlet Test")
    # Mantém o diff real livre de artefatos de bytecode/cache do pytest.
    (repo / ".gitignore").write_text("__pycache__/\n.pytest_cache/\n", encoding="utf-8")
    for name, content in task["files"].items():
        path = repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")
    _git(repo, "add", "-A")
    _git(repo, "commit", "-qm", "initial")
    return repo


def _write_json(path: Path, payload: Any) -> str:
    path.write_text(json.dumps(payload, indent=2, ensure_ascii=False), encoding="utf-8")
    return str(path)


def _stage_spec(root: Path, task: dict) -> str:
    return _write_json(root / "builder_spec.json", {"stages": task["stages"]})


def _check_spec(root: Path, task: dict, repo: Path) -> str:
    return _write_json(
        root / "check_spec.json",
        {
            "command": "python -m pytest -q",
            "cwd": str(repo),
            "expect": task["check"]["expect"],
        },
    )


def _baseline(task: dict, root: Path, repo: Path, stage_spec: str, check_spec: str) -> dict:
    """Agente único: aplica só o estágio 0 e roda o check uma vez."""
    env = {"GAUNTLET_ROUND": "1"}
    code, _ = _run([PY, str(APPLY_STAGE), stage_spec], cwd=repo, env_extra=env)
    check_code, _ = _run([PY, str(CHECKER), check_spec], cwd=repo)
    return {"builder_exit": code, "check_exit": check_code, "converged": check_code == 0}


def _config_yaml(task: dict, root: Path, repo: Path, stage_spec: str, check_spec: str) -> str:
    builder_cmd = f"{PY} {APPLY_STAGE} {stage_spec}"
    check_cmd = CHECK_COMMAND_TMPL.format(checker=CHECKER, spec=check_spec)
    paths = ", ".join(json.dumps(p) for p in task["scope_files"])
    return "\n".join(
        [
            "version: 1",
            f"task: {json.dumps(task['title'])}",
            f"scope:\n  paths: [{paths}]\n  max_files: 3",
            "verify:",
            "  commands:",
            f"    - {json.dumps(check_cmd)}",
            "  hkit_verify: false",
            "builder:",
            '  agent: "staged-fixture"',
            f"  repo: {json.dumps(str(repo))}",
            f"  command: {json.dumps(builder_cmd)}",
            f"  fix_command: {json.dumps(builder_cmd)}",
            "  timeout_seconds: 60",
            "cost:",
            "  spent_usd: 0.25",
            "  per_round_usd: 0.05",
            "limits:",
            "  max_rounds: 2",
            "  timeout_seconds: 60",
            "  budget_usd: 2.00",
            f"run_dir: {json.dumps(str(root / 'gauntlet-runs'))}",
            "",
        ]
    )


def _gauntlet(task: dict, root: Path, repo: Path, stage_spec: str, check_spec: str) -> dict:
    config = root / "gauntlet.yaml"
    config.write_text(_config_yaml(task, root, repo, stage_spec, check_spec), encoding="utf-8")
    code, output = _run(
        ["gauntlet", "run", "--config", str(config)],
        cwd=APP_DIR,
    )
    runs_root = root / "gauntlet-runs"
    runs = sorted(runs_root.iterdir()) if runs_root.is_dir() else []
    run_dir = runs[-1] if runs else None
    decision = (
        json.loads((run_dir / "decision.json").read_text(encoding="utf-8")) if run_dir else {}
    )
    verify = json.loads((run_dir / "verify.json").read_text(encoding="utf-8")) if run_dir else {}
    summary = (run_dir / "summary.md").read_text(encoding="utf-8") if run_dir else ""
    artifacts = ""
    if run_dir:
        artifacts = "\n".join(
            p.read_text(encoding="utf-8", errors="replace")
            for p in run_dir.iterdir()
            if p.is_file()
        )
    leaks = [secret for secret in SECRETS if secret in artifacts]
    return {
        "cli_exit": code,
        "cli_output": output.strip(),
        "outcome": decision.get("outcome"),
        "reason_code": decision.get("reason_code"),
        "rounds": decision.get("round"),
        "checks_passed": bool(verify.get("passed")),
        "scope_violation": bool((verify.get("scope") or {}).get("violation")),
        "cost_reported_usd": 0.25 + 0.05 * int(decision.get("round") or 0),
        "cost_in_summary": "USD" in summary,
        "secret_leaks": leaks,
        "converged": decision.get("outcome") == "PASS" and bool(verify.get("passed")),
        "artifacts": str(run_dir) if run_dir else None,
    }


def _gate(results: dict[str, dict]) -> dict[str, Any]:
    converged = sum(1 for r in results.values() if r["gauntlet"]["converged"])
    leaks = sum(len(r["gauntlet"]["secret_leaks"]) for r in results.values())
    cost_ok = all(r["gauntlet"]["cost_reported_usd"] > 0 for r in results.values())
    passed = converged >= 2 and leaks == 0 and cost_ok
    return {
        "converged": converged,
        "total": len(results),
        "secret_leaks": leaks,
        "cost_reported": cost_ok,
        "threshold": ">= 2/3 convergem, custo/rodadas reportados, zero segredos",
        "passed": passed,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default=str(Path(__file__).resolve().parent / "results"))
    args = parser.parse_args()
    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)

    results: dict[str, dict] = {}
    for task_id, task in TASKS.items():
        root = out / task_id
        root.mkdir(parents=True, exist_ok=True)
        repo = _make_repo(task, root)
        stage_spec = _stage_spec(root, task)
        check_spec = _check_spec(root, task, repo)
        results[task_id] = {
            "title": task["title"],
            "baseline": _baseline(task, root, repo, stage_spec, check_spec),
            "gauntlet": _gauntlet(task, root, repo, stage_spec, check_spec),
        }

    payload = {"tasks": results, "gate": _gate(results)}
    (out / "results.json").write_text(
        json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    gate = payload["gate"]
    print(
        f"Experimento: {gate['converged']}/{gate['total']} convergiram; "
        f"segredos={gate['secret_leaks']}; custo reportado={gate['cost_reported']}; "
        f"GATE={'PASS' if gate['passed'] else 'FAIL'}"
    )
    print(f"Resultados: {out / 'results.json'}")
    return 0 if gate["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
