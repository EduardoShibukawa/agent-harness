"""Review finding #21: Makefile / mise operational safety (static checks; behaviour verified by hand)."""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def _target(makefile: str, name: str) -> str:
    match = re.search(rf"^{re.escape(name)}:.*?(?=^\S|\Z)", makefile, flags=re.M | re.S)
    assert match, name
    return match.group(0)


def test_review_21_makefile_run_stop_and_targets() -> None:
    mk = (ROOT / "Makefile").read_text()
    run = _target(mk, "run")
    # preflight (PID + PORT) runs before the pipeline; the pipeline is not a prerequisite of run
    assert run.splitlines()[0].strip() == "run: sync"
    assert run.index("preflight PORT=$(PORT)") < run.index("pipeline")
    assert "nohup" not in mk and "scripts/serve_detached.py" in run
    # stop and preflight only act on a PID that is verified to be this app
    assert (
        "src.main:app" in mk and "$(IS_OURS_FN)" in _target(mk, "stop") and "$(IS_OURS_FN)" in _target(mk, "preflight")
    )
    # test-all covers every test file
    assert "$(VENV_PYTEST) -q tests/" in _target(mk, "test-all")
    # mise installs the pinned toolchain on first bootstrap, and uv is pinned
    assert "$(MISE) install" in _target(mk, "sync")
    assert re.search(r'^uv = "\d+\.\d+\.\d+"$', (ROOT / "mise.toml").read_text(), flags=re.M)


def test_consolidated_21_stop_keeps_pidfile_when_kill_answers_eperm(tmp_path: Path) -> None:
    """PID 1 is alive but not ours to signal (EPERM): `make stop` must not call it dead or drop the pidfile."""
    import shutil
    import subprocess

    if shutil.which("make") is None:
        import pytest

        pytest.skip("make not installed")
    probe = subprocess.run(["bash", "-c", "kill -0 1"], capture_output=True, text=True)
    if probe.returncode == 0:
        import pytest

        pytest.skip("running as root: kill -0 1 succeeds, EPERM cannot be reproduced")
    shutil.copy(ROOT / "Makefile", tmp_path / "Makefile")
    (tmp_path / ".server.pid").write_text("1\n")
    res = subprocess.run(["make", "--no-print-directory", "stop"], cwd=tmp_path, capture_output=True, text=True)
    assert res.returncode != 0, res.stdout + res.stderr
    assert "cannot be verified" in res.stdout
    assert "was not running" not in res.stdout
    assert (tmp_path / ".server.pid").read_text().strip() == "1"


def _fake_docker_checkout(tmp_path: Path, *, docker_up: bool) -> tuple[dict[str, str], Path]:
    """A copy of the Makefile plus a fake `docker` on PATH that logs every call."""
    import os
    import shutil

    shutil.copy(ROOT / "Makefile", tmp_path / "Makefile")
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    log = tmp_path / "docker.log"
    fake = bin_dir / "docker"
    fake.write_text(
        "#!/bin/bash\n"
        f'echo "$*" >> "{log}"\n'
        f'if [ "$1 $2 $3" = "compose ps -q" ]; then {"echo c0ffee" if docker_up else "true"}; fi\n'
        "exit 0\n"
    )
    fake.chmod(0o755)
    env = {**os.environ, "PATH": f"{bin_dir}:{os.environ['PATH']}"}
    return env, log


def _make(tmp_path: Path, env: dict[str, str], *targets: str):
    import subprocess

    # -o sync: never bootstrap a virtualenv inside the temporary checkout.
    return subprocess.run(
        ["make", "--no-print-directory", "-o", "sync", *targets], cwd=tmp_path, env=env, capture_output=True, text=True
    )


def test_guard_make_run_and_pipeline_refuse_while_docker_stack_is_up(tmp_path: Path) -> None:
    import shutil

    import pytest

    if shutil.which("make") is None:
        pytest.skip("make not installed")
    env, log = _fake_docker_checkout(tmp_path, docker_up=True)
    for target in ("preflight", "pipeline"):
        res = _make(tmp_path, env, target)
        assert res.returncode != 0, target
        assert "make docker-stop" in res.stdout, res.stdout + res.stderr
    assert "compose ps -q" in log.read_text()

    down = tmp_path / "down"
    down.mkdir()
    env_down, _ = _fake_docker_checkout(down, docker_up=False)
    res = _make(down, env_down, "preflight")
    assert "make docker-stop" not in res.stdout


def test_guard_docker_run_and_etl_refuse_while_local_server_is_up(tmp_path: Path) -> None:
    import shutil
    import subprocess

    import pytest

    if shutil.which("make") is None:
        pytest.skip("make not installed")
    if subprocess.run(["bash", "-c", "kill -0 1"], capture_output=True).returncode == 0:
        pytest.skip("running as root: PID 1 cannot stand in for an unverifiable local server")
    env, log = _fake_docker_checkout(tmp_path, docker_up=False)
    (tmp_path / ".server.pid").write_text("1\n")  # alive, cannot be verified -> treated as running
    for target in ("docker-run", "docker-etl"):
        res = _make(tmp_path, env, target)
        assert res.returncode != 0, target
        assert "make stop" in res.stdout, res.stdout + res.stderr
    assert not log.exists() or "up" not in log.read_text().split()

    (tmp_path / ".server.pid").unlink()
    res = _make(tmp_path, env, "docker-run")
    assert res.returncode == 0, res.stdout + res.stderr
    assert "compose up --build -d toolbox chat" in log.read_text()


def test_guard_docker_uses_its_own_oltp_directory() -> None:
    compose = (ROOT / "docker-compose.yml").read_text()
    assert "./.storage/oltp-docker:/app/.storage/oltp" in compose
    assert "./.storage/oltp:/app/.storage/oltp" not in compose


def test_consolidated_22_ds_store_is_not_tracked() -> None:
    import subprocess

    tracked = subprocess.run(["git", "ls-files", ".DS_Store"], cwd=ROOT, capture_output=True, text=True).stdout
    assert tracked.strip() == ""
