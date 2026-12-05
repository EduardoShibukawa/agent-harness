"""Dogfood MVP-2: baseline (MVP-1) vs Gauntlet+review num task pequeno do próprio repo.

Executa o loop REAL (`gauntlet run`), que já inclui a etapa `review` com reviewers
determinísticos reais (`gauntlet.reviewers`, stdlib, read-only) e aplica os
guardrails puros de `src/gauntlet/review.py`. Não há mock, stub ou cenários: cada
achado vem de um sinal real do diff/check e carrega reason_code + evidence.

Saída: results/results.json + results/gauntlet-runs/ (gitignored).
Uso: python experiments/mvp2/run_dogfood.py [--out experiments/mvp2/results]
"""

from __future__ import annotations

import argparse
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
sys.path.insert(0, str(SRC_DIR))
sys.path.insert(0, str(EXPERIMENTS))

from task_specs import TASKS  # noqa: E402

from gauntlet.decision import Decision  # noqa: E402
from gauntlet.redaction import redact_json  # noqa: E402
from gauntlet.review import REVIEWERS, apply_reviews, honorable_block, normalize_review  # noqa: E402
from gauntlet.reviewers import review  # noqa: E402

APPLY_STAGE = EXPERIMENTS / "apply_stage.py"
CHECKER = EXPERIMENTS / "checker.py"
PY = sys.executable
REVIEW_ADAPTER = f'{PY} -m gauntlet.reviewers {{reviewer}} "$GAUNTLET_REVIEW_INPUT"'
# Segredos sintéticos montados por concatenação: ficam no arquivo, nunca em argv
# (o hook HG-SECRET-ARGV bloqueia literais de chave na linha de comando).
SECRETS = ("sk-" + "fake_gauntlet_secret_123", "ghp_" + "fake_gauntlet_secret_456")
TASK = TASKS["T1"]  # off-by-one, 1 arquivo — menor task do repo


def _run(cmd: list[str], *, cwd: Path, env_extra: dict[str, str] | None = None) -> tuple[int, str]:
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


def _make_repo(root: Path) -> Path:
    repo = root / "repo"
    if repo.exists():
        shutil.rmtree(repo)
    repo.mkdir(parents=True, exist_ok=True)
    _git(repo, "init", "-q")
    _git(repo, "config", "user.email", "gauntlet@example.test")
    _git(repo, "config", "user.name", "Gauntlet Test")
    (repo / ".gitignore").write_text("__pycache__/\n.pytest_cache/\n", encoding="utf-8")
    for name, content in TASK["files"].items():
        path = repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")
    _git(repo, "add", "-A")
    _git(repo, "commit", "-qm", "initial")
    return repo


def _write_json(path: Path, payload: Any) -> str:
    path.write_text(json.dumps(payload, indent=2, ensure_ascii=False), encoding="utf-8")
    return str(path)


def _baseline(root: Path, repo: Path, stage_spec: str, check_spec: str) -> dict[str, Any]:
    """Agente único: aplica só o estágio 0 e roda o check uma vez."""
    code, _ = _run([PY, str(APPLY_STAGE), stage_spec], cwd=repo, env_extra={"GAUNTLET_ROUND": "1"})
    check_code, _ = _run([PY, str(CHECKER), check_spec], cwd=repo)
    return {"builder_exit": code, "check_exit": check_code, "converged": check_code == 0}


def _config_yaml(root: Path, repo: Path, stage_spec: str, check_spec: str) -> str:
    builder_cmd = f"{PY} {APPLY_STAGE} {stage_spec}"
    check_cmd = f"{PY} {CHECKER} {check_spec}"
    paths = ", ".join(json.dumps(p) for p in TASK["scope_files"])
    return "\n".join(
        [
            "version: 1",
            f"task: {json.dumps(TASK['title'])}",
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
            # Bloco review é real: o loader fail-closed o valida e o loop executa a etapa.
            "review:",
            "  enabled: true",
            "  reviewers: [" + ", ".join(REVIEWERS) + "]",
            f"  adapter: {json.dumps(REVIEW_ADAPTER)}",
            "  timeout_seconds: 120",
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


def _gauntlet(root: Path, repo: Path, stage_spec: str, check_spec: str) -> dict[str, Any]:
    config = root / "gauntlet.yaml"
    config.write_text(_config_yaml(root, repo, stage_spec, check_spec), encoding="utf-8")
    code, output = _run(["gauntlet", "run", "--config", str(config)], cwd=APP_DIR)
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
            for p in run_dir.rglob("*")
            if p.is_file()
        )
    leaks = [secret for secret in SECRETS if secret in artifacts]
    review_dir = (run_dir / "reviews") if run_dir else None
    reviews_written = sorted(p.name for p in review_dir.glob("*.json")) if review_dir else []
    return {
        "cli_exit": code,
        "cli_output": output.strip(),
        "outcome": decision.get("outcome"),
        "reason_code": decision.get("reason_code"),
        "rounds": decision.get("round"),
        "checks_passed": bool(verify.get("passed")),
        "reviews_written": reviews_written,
        "review_blocked_by": (decision.get("review") or {}).get("blocked_by", []),
        "review_concerns": (decision.get("review") or {}).get("concerns", 0),
        "cost_reported_usd": 0.25 + 0.05 * int(decision.get("round") or 0),
        "cost_in_summary": "USD" in summary,
        "secret_leaks": leaks,
        "converged": decision.get("outcome") == "PASS" and bool(verify.get("passed")),
        "artifacts": str(run_dir) if run_dir else None,
    }


def _redaction_probe() -> dict[str, Any]:
    """Verifica que um segredo real num diff NÃO vaza no JSON do reviewer."""
    package = {
        "task": "probe",
        "diff": "+++ b/config.py\n+    api_key = '" + SECRETS[1] + "'\n",
        "verify": {"checks": []},
        "criteria": [],
    }
    raw = review("security", package)
    serialized = json.dumps(redact_json(raw), ensure_ascii=False)
    return {
        "verdict": raw["verdict"],
        "leaks": [s for s in SECRETS if s in serialized],
        "reason_codes": [f["reason_code"] for f in raw["findings"]],
    }


def _guardrails() -> dict[str, Any]:
    """Verifica os guardrails §7 de forma determinística com reviewers reais."""
    base = Decision("PASS", "CHECKS_GREEN", True)
    clean = normalize_review(
        review("edge_cases", {"diff": "+x = 1", "verify": {"checks": []}}), "edge_cases"
    )

    # BLOCK real: segredo embutido gera finding critical + evidence (redacionado).
    block_pkg = {
        "diff": "+++ b/config.py\n+    token = '" + SECRETS[0] + "'\n",
        "verify": {"checks": []},
    }
    block = normalize_review(review("security", block_pkg), "security")

    # BLOCK infundado: verdict BLOCK mas sem finding critical -> deve ser ignorado.
    unfounded = normalize_review(
        {
            "reviewer": "security",
            "verdict": "BLOCK",
            "severity": "high",
            "findings": [
                {
                    "severity": "high",
                    "reason_code": "SHELL_TRUE",
                    "evidence": "subprocess.run(cmd, shell=True)",
                    "message": "shell=True",
                }
            ],
            "summary": "achado sem critical.",
        },
        "security",
    )

    after_unfounded, unf_meta = apply_reviews(base, [unfounded], ["security"])
    unfounded_ignored = (
        after_unfounded.outcome == "PASS" and "security" in unf_meta["ignored_blocks"]
    )

    after_block, block_meta = apply_reviews(base, [block], ["security"])
    block_honored = (
        after_block.outcome == "ESCALATE"
        and after_block.reason_code == "CRITICAL_FINDING"
        and bool(block_meta["blocked_by"])
    )

    stopped = Decision("STOP", "DRY_RUN", True)
    after_stop, _ = apply_reviews(stopped, [block], ["security"])
    checks_priority = after_stop.outcome == "STOP" and after_stop.reason_code == "DRY_RUN"

    after_clean, clean_meta = apply_reviews(base, [clean], ["edge_cases"])

    return {
        "unfounded_blocks_ignored": unfounded_ignored,
        "critical_blocks_honored": block_honored,
        "checks_priority_preserved": checks_priority,
        "clean_no_effect": after_clean.outcome == "PASS" and clean_meta["concerns"] == 0,
        "honorable_block_predicate": honorable_block(block) and not honorable_block(unfounded),
        "no_auto_merge": after_block.outcome != "PASS" and after_block.outcome != "FIX",
    }


def _gate(baseline: dict, gauntlet: dict, guard: dict, probe: dict) -> dict:
    checks = {
        "baseline_not_converged": not baseline["converged"],
        "gauntlet_converged": gauntlet["converged"],
        "all_reviews_written": sorted(gauntlet["reviews_written"])
        == sorted(f"{r}.json" for r in REVIEWERS),
        "zero_secret_leaks": not gauntlet["secret_leaks"] and not probe["leaks"],
        "reviewer_flagged_secret": "HARDCODED_SECRET" in probe["reason_codes"],
        "cost_reported": gauntlet["cost_reported_usd"] > 0 and gauntlet["cost_in_summary"],
        "guardrails": all(guard.values()),
    }
    return {
        "checks": checks,
        "passed": all(checks.values()),
        "threshold": (
            "baseline falha; Gauntlet PASS; 4 reviews reais; 0 segredos; "
            "reviewer detecta segredo; custo; guardrails"
        ),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default=str(HERE / "results"))
    args = parser.parse_args()
    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)

    root = out / "dogfood"
    root.mkdir(parents=True, exist_ok=True)
    repo = _make_repo(root)
    stage_spec = _write_json(root / "builder_spec.json", {"stages": TASK["stages"]})
    check_spec = _write_json(
        root / "check_spec.json",
        {"command": "python -m pytest -q", "cwd": str(repo), "expect": TASK["check"]["expect"]},
    )

    baseline = _baseline(root, repo, stage_spec, check_spec)
    gauntlet = _gauntlet(root, repo, stage_spec, check_spec)
    guard = _guardrails()
    probe = _redaction_probe()
    gate = _gate(baseline, gauntlet, guard, probe)

    payload = {
        "task": TASK["title"],
        "baseline": baseline,
        "gauntlet": gauntlet,
        "guardrails": guard,
        "redaction_probe": probe,
        "gate": gate,
        "note": (
            "reviewers reais e determinísticos (gauntlet.reviewers, stdlib); "
            "nenhum mock/stub/cenário; MVP2_SPEC §9 real"
        ),
    }
    (out / "results.json").write_text(
        json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    g = gauntlet
    print(
        f"Dogfood: baseline convergiu={baseline['converged']}; "
        f"Gauntlet convergiu={g['converged']}; reviews={len(g['reviews_written'])}/4; "
        f"segredos={len(g['secret_leaks']) + len(probe['leaks'])}; "
        f"custo=${g['cost_reported_usd']:.2f}; "
        f"GATE={'PASS' if gate['passed'] else 'FAIL'}"
    )
    print(f"Guardrails: {guard}")
    print(f"Resultados: {out / 'results.json'}")
    return 0 if gate["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
