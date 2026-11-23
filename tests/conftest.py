"""Make the suite hermetic: never read model keys or tracing config from the developer's .env.

`src/config.py` and `altpay/config.py` call `load_dotenv(override=False)` at import time, so
setting these variables before any test module imports them makes the .env values lose.
Tests that need a remote model or Jev build their own `Settings` with mocked HTTP clients.
"""

from __future__ import annotations

import os
import subprocess

_HERMETIC_ENV = {
    "LLM_MODE": "deterministic",
    "LLM_API_KEY": "",
    "JEV_MODE": "off",
    "JEV_API_KEY": "",
    "ALTPAY_BASE_URL": "",
    "LANGFUSE_PUBLIC_KEY": "",
    "LANGFUSE_SECRET_KEY": "",
    # Starlette TestClient sends Host: testserver (TrustedHostMiddleware).
    "ALLOWED_HOSTS": "localhost,127.0.0.1,testserver",
}

for _key, _value in _HERMETIC_ENV.items():
    os.environ[_key] = _value


# ---------------------------------------------------------------------------
# Shared fixtures for regression tests: build the gold layer once per session and give every
# test its own OLTP (SQLite) directory that points at that read-only gold via a symlink.
# ---------------------------------------------------------------------------
from pathlib import Path  # noqa: E402
from typing import Any, Callable  # noqa: E402

import pytest  # noqa: E402


# ---------------------------------------------------------------------------
# Git-provenance guard (W6-Z1).
#
# A ZIP export (`git archive HEAD`) has no `.git` directory, so every check that compares a
# build/evidence sha against `git rev-parse HEAD` is meaningless there. Tests whose *only*
# subject is such provenance opt in with `@pytest.mark.requires_git`: they skip with a clear
# reason in a git-less export, and run unchanged (asserting real mismatches) in a work tree.
# ---------------------------------------------------------------------------
REQUIRES_GIT_SKIP_REASON = "requires a git work tree (no .git or `git rev-parse HEAD` failed)"


def _has_git_work_tree(root: Path) -> bool:
    if not (root / ".git").exists():  # a dir in a clone, a file in a linked worktree
        return False
    try:
        completed = subprocess.run(
            ["git", "rev-parse", "--verify", "HEAD"],
            cwd=root,
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError:
        return False
    return completed.returncode == 0 and bool(completed.stdout.strip())


def pytest_configure(config: Any) -> None:
    config.addinivalue_line(
        "markers",
        "requires_git: test needs a git work tree; skipped in a .git-less ZIP export",
    )


@pytest.fixture(autouse=True)
def _skip_requires_git(request: Any) -> None:
    if request.node.get_closest_marker("requires_git") and not _has_git_work_tree(Path(__file__).resolve().parents[1]):
        pytest.skip(REQUIRES_GIT_SKIP_REASON)


def make_settings(storage_dir: Path, **overrides: Any) -> Any:
    from src.config import BASE_DIR, Settings

    base: dict[str, Any] = dict(
        port=8000,
        llm_mode="deterministic",
        llm_base_url="https://api.openai.com/v1",
        llm_api_key="",
        llm_model="gpt-4o-mini",
        rate_limit_rpm=500,
        data_dir=BASE_DIR / "data",
        storage_dir=storage_dir,
    )
    base.update(overrides)
    return Settings(**base)


_SHARED_GOLD: dict[str, Path] = {}


def set_writable(root: Path, writable: bool) -> None:
    """Add or remove the write bits on a tree (the shared gold is read-only while tests run)."""
    for path in (root, *root.rglob("*")):
        mode = path.stat().st_mode
        path.chmod(mode | 0o200 if writable else mode & ~0o222)


def _remove_shared_gold(root: Path) -> None:
    import shutil

    if root.exists():
        set_writable(root, True)
        shutil.rmtree(root, ignore_errors=True)


def shared_gold() -> Path:
    """Storage dir holding gold built once per test process from data/ (read it, never write it).

    Building gold per test cost ~1.9 s each; tests/integration/test_etl_determinism.py proves every build of
    the same export is byte-identical, so a test that only reads gold loses nothing by sharing it.
    Tests about the pipeline itself (medallion, gold publish, export changes) still build their own.
    """
    if "storage" not in _SHARED_GOLD:
        import atexit
        import tempfile

        from etl.pipeline import run_medallion_pipeline

        root = Path(tempfile.mkdtemp(prefix="shared_gold_"))
        atexit.register(_remove_shared_gold, root)
        run_medallion_pipeline(make_settings(root / "storage"))
        # Read-only for the whole session: a test that writes to the shared gold (directly or through a
        # symlinked medallion/) fails at once instead of corrupting every later test (D10).
        set_writable(root / "storage" / "medallion", False)
        _SHARED_GOLD["storage"] = root / "storage"
    return _SHARED_GOLD["storage"]


def copy_shared_gold(target: Path) -> Path:
    """A private, writable copy of the shared medallion/ (or of one of its subdirectories)."""
    import shutil

    shutil.copytree(shared_gold() / "medallion", target)
    set_writable(target, True)
    return target


def link_shared_gold(storage_dir: Path) -> None:
    """Give `storage_dir` the shared gold (a symlinked medallion/) and its own OLTP and copilot dirs."""
    storage_dir.mkdir(parents=True, exist_ok=True)
    (storage_dir / "medallion").symlink_to(shared_gold() / "medallion", target_is_directory=True)


@pytest.fixture(scope="session")
def shared_gold_storage() -> Path:
    return shared_gold()


@pytest.fixture()
def fresh_storage(tmp_path: Path, shared_gold_storage: Path) -> Path:
    storage = tmp_path / "storage"
    storage.mkdir()
    (storage / "medallion").symlink_to(shared_gold_storage / "medallion", target_is_directory=True)
    return storage


@pytest.fixture()
def chat_app_factory(fresh_storage: Path) -> Callable[..., Any]:
    """Build an in-process copilot app (deterministic) over the shared gold and a fresh OLTP."""
    from fastapi.testclient import TestClient

    from src.main import create_app

    def _factory(**overrides: Any) -> TestClient:
        return TestClient(create_app(make_settings(fresh_storage, **overrides), force_reset_oltp=True))

    return _factory


@pytest.fixture()
def altpay_engine_factory(fresh_storage: Path) -> Callable[..., Any]:
    """Build an AltPayEngine + bare /altpay router TestClient over the shared gold."""
    from fastapi import FastAPI
    from fastapi.testclient import TestClient

    from altpay.engine import AltPayEngine
    from altpay.router import create_altpay_router
    from src.receivables.repository import ReceivablesRepository

    def _factory() -> tuple[TestClient, AltPayEngine]:
        cfg = make_settings(fresh_storage)
        store = ReceivablesRepository(cfg)
        store.ensure_loaded()
        engine = AltPayEngine(app_settings=cfg, store=store)
        engine.initialize(force_reset=True)
        app = FastAPI()
        app.state.altpay_engine = engine
        app.include_router(create_altpay_router())
        return TestClient(app), engine

    return _factory
