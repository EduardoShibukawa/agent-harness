import json
from pathlib import Path

from gauntlet.cli import main

CONFIG = (
    "version: 1\ntask: 't'\nverify:\n  commands: ['true']\n"
    "limits:\n  max_rounds: 1\n  timeout_seconds: 10\n  budget_usd: 1.0\n"
)


def _config(tmp_path: Path, commands: str = "['true']", task: str = "'t'") -> str:
    cfg = tmp_path / "gauntlet.yaml"
    cfg.write_text(
        f"version: 1\ntask: {task}\nverify:\n  commands: {commands}\n"
        f"run_dir: {tmp_path / 'runs'}\n"
        "limits:\n  max_rounds: 2\n  timeout_seconds: 10\n  budget_usd: 1.0\n",
        encoding="utf-8",
    )
    return str(cfg)


def test_run_writes_artifacts_and_returns_pass(tmp_path, capsys):
    code = main(["run", "--config", _config(tmp_path)])
    assert code == 0  # PASS
    assert "PASS" in capsys.readouterr().out
    runs = list((tmp_path / "runs").iterdir())
    assert len(runs) == 1
    assert {p.name for p in runs[0].iterdir()} >= {
        "task.md",
        "changes.patch",
        "verify.json",
        "decision.json",
        "summary.md",
    }
    decision = json.loads((runs[0] / "decision.json").read_text())
    assert decision["outcome"] == "PASS"


def test_run_dry_run_is_stop(tmp_path, capsys):
    code = main(["run", "--config", _config(tmp_path), "--dry-run"])
    assert code == 1  # STOP
    assert "STOP" in capsys.readouterr().out


def test_failed_command_exits_1(tmp_path, capsys):
    code = main(["run", "--config", _config(tmp_path, commands="['false']")])
    assert code == 1  # STOP via MAX_ROUNDS (BUILD/verify falha → FIX → MAX_ROUNDS)
    assert "STOP" in capsys.readouterr().out


def test_status_and_report(tmp_path, capsys):
    main(["run", "--config", _config(tmp_path)])
    capsys.readouterr()
    assert main(["status", "--run-dir", str(tmp_path / "runs"), "--json"]) == 0
    runs = json.loads(capsys.readouterr().out)
    assert runs[0]["outcome"] == "PASS"
    run_id = runs[0]["run_id"]

    assert main(["report", "--run-dir", str(tmp_path / "runs"), "--run-id", run_id]) == 0
    assert "# Summary" in capsys.readouterr().out

    assert (
        main(
            ["report", "--run-dir", str(tmp_path / "runs"), "--run-id", run_id, "--format", "json"]
        )
        == 0
    )
    assert json.loads(capsys.readouterr().out)["decision"]["outcome"] == "PASS"


def test_report_missing_run_exits_2(tmp_path, capsys):
    assert main(["report", "--run-dir", str(tmp_path / "runs"), "--run-id", "nope"]) == 2
    assert "nao encontrado" in capsys.readouterr().err


def test_invalid_config_exits_2(tmp_path, capsys):
    bad = tmp_path / "gauntlet.yaml"
    bad.write_text("version: 99\n", encoding="utf-8")
    assert main(["run", "--config", str(bad)]) == 2
    assert "configuracao invalida" in capsys.readouterr().err


def test_mutually_exclusive_task_flags_exit_2(tmp_path, capsys):
    assert (
        main(
            [
                "run",
                "--config",
                _config(tmp_path),
                "--task",
                "a",
                "--from-file",
                "b.md",
            ]
        )
        == 2
    )
    assert "exclusivos" in capsys.readouterr().err


def test_report_json_includes_round_history(tmp_path, capsys):
    main(["run", "--config", _config(tmp_path)])
    capsys.readouterr()
    runs = json.loads(
        (tmp_path / "runs").iterdir().__next__().joinpath("decision.json").read_text()
    )
    # get run id from filesystem
    run_id = next((tmp_path / "runs").iterdir()).name
    assert runs["outcome"] == "PASS"

    assert (
        main(
            ["report", "--run-dir", str(tmp_path / "runs"), "--run-id", run_id, "--format", "json"]
        )
        == 0
    )
    payload = json.loads(capsys.readouterr().out)
    assert payload["decision"]["outcome"] == "PASS"
    assert isinstance(payload["rounds"], list)
    assert payload["rounds"]
    assert payload["rounds"][0]["round"] == 1
    assert "checks" in (payload["rounds"][0]["verify"] or {})


def test_summary_includes_per_round_section(tmp_path, capsys):
    code = main(["run", "--config", _config(tmp_path)])
    assert code == 0
    capsys.readouterr()
    run_id = next((tmp_path / "runs").iterdir()).name
    assert main(["report", "--run-dir", str(tmp_path / "runs"), "--run-id", run_id]) == 0
    summary = capsys.readouterr().out
    assert "## Rodadas" in summary
    assert "### Rodada 1" in summary
    assert "Decisão:" in summary


def test_report_round_filter_json(tmp_path, capsys):
    main(["run", "--config", _config(tmp_path)])
    capsys.readouterr()
    run_id = next((tmp_path / "runs").iterdir()).name
    code = main(
        [
            "report",
            "--run-dir",
            str(tmp_path / "runs"),
            "--run-id",
            run_id,
            "--format",
            "json",
            "--round",
            "1",
        ]
    )
    assert code == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload["round"] == 1
    assert len(payload["rounds"]) == 1
    assert payload["rounds"][0]["round"] == 1
    assert "patch_summary" in payload["rounds"][0]
    assert "patch_artifact" in payload["rounds"][0]


def test_report_round_filter_md(tmp_path, capsys):
    main(["run", "--config", _config(tmp_path)])
    capsys.readouterr()
    run_id = next((tmp_path / "runs").iterdir()).name
    code = main(
        [
            "report",
            "--run-dir",
            str(tmp_path / "runs"),
            "--run-id",
            run_id,
            "--format",
            "md",
            "--round",
            "1",
        ]
    )
    assert code == 0
    out = capsys.readouterr().out
    assert "# Round 1" in out
    assert "Patch:" in out


def test_report_round_missing_exits_2(tmp_path, capsys):
    main(["run", "--config", _config(tmp_path)])
    capsys.readouterr()
    run_id = next((tmp_path / "runs").iterdir()).name
    code = main(
        [
            "report",
            "--run-dir",
            str(tmp_path / "runs"),
            "--run-id",
            run_id,
            "--round",
            "99",
        ]
    )
    assert code == 2
    assert "nao encontrado" in capsys.readouterr().err
