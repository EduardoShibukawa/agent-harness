from gauntlet.config import Config
from gauntlet.loop import execute
from gauntlet.store import RunStore, read_json


def _config(commands: list[str], max_rounds: int = 2, **overrides) -> Config:
    defaults = dict(
        version=1,
        task="tarefa",
        scope={"paths": [], "max_files": 5},
        verify={"commands": commands},
        builder={},
        limits={"max_rounds": max_rounds, "timeout_seconds": 10, "budget_usd": 1.0},
        cost={"spent_usd": 0.0, "per_round_usd": 0.0},
        review={
            "enabled": False,
            "reviewers": ["correctness", "security", "simplicity", "edge_cases"],
            "timeout_seconds": 60,
            "adapter": "python -m gauntlet.reviewers {reviewer} $GAUNTLET_REVIEW_INPUT",
        },
        plan={
            "enabled": False,
            "timeout_seconds": 60,
            "adapter": "python -m gauntlet.planner $GAUNTLET_PLAN_INPUT",
        },
        mode="loop",
        best_of_n={"enabled": False, "n": 1, "max_attempts": 3},
        policies={"require_clean_scope": True, "max_critical_findings": None, "auto_merge": False},
        lanes=[],
        repo=".",
        base_dir="/tmp/gauntlet-test-runs",
        run_dir="/tmp/gauntlet-test-runs",
    )
    defaults.update(overrides)
    return Config(**defaults)


def test_pass_on_first_round(tmp_path):
    store = RunStore(tmp_path, "pass")
    code, decision = execute(_config(["true"]), store)
    assert code == 0
    assert decision["outcome"] == "PASS"
    assert decision["round"] == 1
    verify = read_json(store.path / "verify.json")
    assert verify["round"] == 1
    assert verify["passed"] is True


def test_fix_then_max_rounds(tmp_path):
    store = RunStore(tmp_path, "max")
    code, decision = execute(_config(["false"], max_rounds=2), store)
    assert code == 1  # STOP
    assert decision["outcome"] == "STOP"
    assert decision["reason_code"] == "MAX_ROUNDS"
    assert decision["round"] == 2
    assert (store.path / "summary.md").exists()


def test_dry_run_stops_without_executing(tmp_path):
    store = RunStore(tmp_path, "dry")
    code, decision = execute(_config(["false"]), store, dry_run=True)
    assert code == 1
    assert decision["reason_code"] == "DRY_RUN"
    verify = read_json(store.path / "verify.json")
    assert verify["dry_run"] is True
    assert verify["passed"] is True  # dry-run não executa 'false'


def _git_repo(tmp_path):
    """Repo mínimo com commit inicial para captura de diff real."""
    repo = tmp_path / "repo"
    repo.mkdir()
    (repo / "seed.txt").write_text("initial\n", encoding="utf-8")
    import subprocess

    subprocess.run(["git", "init", "-q"], cwd=repo, check=True)
    subprocess.run(["git", "add", "."], cwd=repo, check=True)
    subprocess.run(
        ["git", "-c", "user.name=t", "-c", "user.email=t@e", "commit", "-qm", "init"],
        cwd=repo,
        check=True,
    )
    return repo


def test_builder_command_captures_real_diff(tmp_path):
    repo = _git_repo(tmp_path)
    builder_cmd = "printf 'mudanca\\n' >> changed.txt"
    cfg = _config(
        ["true"],
        max_rounds=1,
        builder={"command": builder_cmd},
        repo=str(repo),
    )
    store = RunStore(tmp_path, "build-real")
    code, decision = execute(cfg, store)
    assert code == 0 and decision["outcome"] == "PASS"
    patch = (store.path / "changes.patch").read_text(encoding="utf-8")
    assert "changed.txt" in patch
    verify = read_json(store.path / "verify.json")
    assert verify["builder"]["exit_code"] == 0
    assert verify["builder"]["command"] == builder_cmd


def test_fix_command_receives_feedback(tmp_path):
    repo = _git_repo(tmp_path)
    # O check depende de um marker criado pelo fix_command: rodada 1 falha,
    # rodada 2 passa. Assim o feedback realmente influencia a convergência.
    feedback_file = tmp_path / "feedback.txt"
    marker = tmp_path / "fixed.marker"
    fix_command = f"printf '%s' \"$GAUNTLET_FEEDBACK\" > {feedback_file}; touch {marker}"
    cfg = _config(
        [f"test -f {marker}"],
        max_rounds=2,
        builder={
            "command": "true",  # rodada 1: não cria o marker
            "fix_command": fix_command,
        },
        repo=str(repo),
    )
    store = RunStore(tmp_path, "feedback")
    code, decision = execute(cfg, store)
    assert code == 0 and decision["outcome"] == "PASS"
    assert decision["round"] == 2
    assert feedback_file.exists()
    assert "Checks falharam" in feedback_file.read_text(encoding="utf-8")


def test_scope_violation_escalates_without_running_checks(tmp_path):
    repo = _git_repo(tmp_path)
    cfg = _config(
        ["false"],  # se rodasse, falharia; escopo deve preceder
        max_rounds=2,
        builder={"command": "printf 'x\\n' > forbidden.txt"},
        repo=str(repo),
        scope={"paths": ["src/**/*.py"], "max_files": 5},
    )
    store = RunStore(tmp_path, "scope")
    code, decision = execute(cfg, store)
    assert code == 1
    assert decision["outcome"] == "ESCALATE"
    assert decision["reason_code"] == "SCOPE_VIOLATION"
    assert decision["scope"]["outside"] == ["forbidden.txt"]


def test_hkit_verify_is_named_check_and_missing_binary_fails_closed(tmp_path, monkeypatch):
    monkeypatch.setenv("PATH", str(tmp_path))  # nenhum binário hkit disponível
    cfg = _config(
        ["true"],
        max_rounds=1,
        verify={"commands": ["true"], "hkit_verify": True, "hkit_command": "hkit verify"},
    )
    store = RunStore(tmp_path, "hkit")
    code, decision = execute(cfg, store)
    # Comando inexistente → exit 127 → check falha → FIX → MAX_ROUNDS → STOP.
    assert code == 1
    assert decision["reason_code"] == "MAX_ROUNDS"
    verify = read_json(store.path / "verify.json")
    hkit = [c for c in verify["checks"] if c["name"] == "hkit-verify"][0]
    assert hkit["exit_code"] == 127
    assert hkit["passed"] is False


def test_cost_is_reported_deterministically(tmp_path):
    cfg = _config(
        ["false"],
        max_rounds=2,
        cost={"spent_usd": 0.25, "per_round_usd": 0.10},
    )
    store = RunStore(tmp_path, "cost")
    code, decision = execute(cfg, store)
    assert code == 1 and decision["reason_code"] == "MAX_ROUNDS"
    summary = (store.path / "summary.md").read_text(encoding="utf-8")
    assert "0.4500 USD" in summary  # 0.25 + 0.10*2
