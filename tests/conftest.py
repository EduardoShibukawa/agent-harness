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

        try:
            from etl.pipeline import run_medallion_pipeline
        except ModuleNotFoundError:
            pytest.skip("product ETL package (etl/) is not vendored in this repo")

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

    try:
        from src.main import create_app
    except ModuleNotFoundError as exc:
        pytest.skip(f"product package not importable in this repo: {exc}")

    def _factory(**overrides: Any) -> TestClient:
        return TestClient(create_app(make_settings(fresh_storage, **overrides), force_reset_oltp=True))

    return _factory


@pytest.fixture()
def altpay_engine_factory(fresh_storage: Path) -> Callable[..., Any]:
    """Build an AltPayEngine + bare /altpay router TestClient over the shared gold."""
    from fastapi import FastAPI
    from fastapi.testclient import TestClient

    try:
        from altpay.engine import AltPayEngine
        from altpay.router import create_altpay_router
        from src.receivables.repository import ReceivablesRepository
    except ModuleNotFoundError as exc:
        pytest.skip(f"product package not importable in this repo: {exc}")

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


# ---------------------------------------------------------------------------
# Missing product packages (altpay / etl / product scripts)
#
# This repo carries a *snapshot* of the product (src/, common/, tests/) but not
# the product packages themselves (altpay/, etl/, scripts/*.py from the product
# repo). Test modules that (transitively) import them cannot be collected here,
# so they are skipped explicitly instead of erroring. To run them, check out
# the product repo (alti) or vendor the packages.
# -------------------------------------------------------------------------------
import importlib.util  # noqa: E402
import re  # noqa: E402

_ROOT = Path(__file__).resolve().parents[1]
_TEST_DIR = Path(__file__).resolve().parent
_PRODUCT_TOP = ("altpay", "etl")
_PRODUCT_IMPORT_RE = re.compile(r"^(?:from|import)\s+(altpay|etl)(\.|\s|$)", re.M)
_FROM_RE = re.compile(r"^from\s+([A-Za-z_][\w.]*)\s+import\s+([^\n(]+|\()", re.M)
_IMPORT_RE = re.compile(r"^import\s+([A-Za-z_][\w.]*)", re.M)


def _mod_to_file(mod: str) -> Path | None:
    base = _ROOT.joinpath(*mod.split("."))
    if base.with_suffix(".py").is_file():
        return base.with_suffix(".py")
    if (base / "__init__.py").is_file():
        return base / "__init__.py"
    return None


def _imported_modules(text: str) -> list[tuple[str, list[str]]]:
    """Return (module, imported-names) pairs; names empty for plain `import a.b`."""
    out: list[tuple[str, list[str]]] = []
    for mod, names in _FROM_RE.findall(text):
        names = [n.strip().split(" as ")[0].strip() for n in names.split(",")] if names != "(" else []
        out.append((mod, [n for n in names if n and n != "*"]))
    for mod in _IMPORT_RE.findall(text):
        out.append((mod, []))
    return out


def _poisoned_files() -> set[Path]:
    files = [f for base in ("src", "common", "tests") for f in (_ROOT / base).rglob("*.py")]
    poisoned: set[Path] = set()
    texts: dict[Path, str] = {}
    for f in files:
        try:
            texts[f] = f.read_text(errors="ignore")
        except OSError:
            texts[f] = ""
        if _PRODUCT_IMPORT_RE.search(texts[f]):
            poisoned.add(f)
    # Fixpoint: a module importing a poisoned module is itself poisoned.
    changed = True
    while changed:
        changed = False
        for f in files:
            if f in poisoned:
                continue
            for mod, names in _imported_modules(texts[f]):
                candidates = [mod] + [f"{mod}.{n}" for n in names]
                if mod.startswith("scripts") or mod.split(".")[0] in ("scale_check", "route_diff", "reconcile_raw"):
                    candidates.append(mod)  # product-only script modules: unresolvable here
                for cand in candidates:
                    target = _mod_to_file(cand)
                    if target is not None and target in poisoned:
                        poisoned.add(f)
                        changed = True
                        break
                    if cand.split(".")[0] in _PRODUCT_TOP:
                        poisoned.add(f)
                        changed = True
                        break
                if f in poisoned:
                    break
    return poisoned


_POISONED = _poisoned_files()
_POISONED_MODS = {
    str(p.relative_to(_ROOT).with_suffix("")).replace("/", ".").replace(".__init__", "")
    for p in _POISONED
}


def _unavailable(mod: str, names: list[str]) -> bool:
    top = mod.split(".")[0]
    if top in _PRODUCT_TOP or top == "scripts" or top in ("scale_check", "route_diff", "reconcile_raw"):
        return _safe_spec(mod) is None
    candidates = [mod, *(f"{mod}.{n}" for n in names)]
    for cand in candidates:
        norm = cand[: -len(".__init__")] if cand.endswith(".__init__") else cand
        if norm in _POISONED_MODS:
            return True
    return False


def _safe_spec(mod: str):
    try:
        return importlib.util.find_spec(mod)
    except Exception:
        return None


# Repo-root-relative paths read at import/collection time that only exist in the product repo,
# plus product-only names that tests reference as string literals (dynamic import_module etc.).
_MISSING_MARKERS = (
    "Dockerfile",
    "scripts/preprod_e2e_ui.py",
    "scripts/verify_preprod.py",
    "scripts/export_ui_contract.py",
    "deploy/",
    "web/src",
    "web/dist",
    "web/package.json",
    "Makefile",
)
# Quoted product references: dynamic import_module("altpay.app") or repo paths ("etl/pipeline.py").
# Leading-slash strings like "/altpay/budget" (HTTP routes) deliberately do NOT match.
# Note: bare "altpay"/"etl" strings do NOT match (too many false positives, e.g.
# pytest.importorskip("altpay") guards); only dotted modules and paths do.
_PRODUCT_QUOTED_RES = [
    re.compile(r"[\'\"](?:altpay|etl)(?:\.[A-Za-z_][\w.]*|/[^\'\"]+)[\'\"]"),
]


def _missing_imports(text: str) -> list[str]:
    missing: list[str] = []
    for marker in _MISSING_MARKERS:
        if marker in text and not (_ROOT / marker).exists():
            missing.append(marker)
    for rx in _PRODUCT_QUOTED_RES:
        if rx.search(text):
            missing.append(rx.pattern)
    for mod, names in _imported_modules(text):
        if mod == "scripts":
            for n in names:
                if _safe_spec(f"scripts.{n}") is None:
                    missing.append(f"scripts.{n}")
            continue
        if _unavailable(mod, names):
            missing.append(mod)
    return missing


def _collect_ignored() -> list[str]:
    ignored = []
    for path in _TEST_DIR.rglob("test_*.py"):
        try:
            text = path.read_text(errors="ignore")
        except OSError:
            continue
        if _missing_imports(text):
            ignored.append(str(path.relative_to(_TEST_DIR)))
    return sorted(ignored)


collect_ignore = _collect_ignored()


def pytest_report_header(config):  # noqa: ANN001, ANN201 - pytest hook signature
    if collect_ignore:
        return [
            f"agent-harness: {len(collect_ignore)} test modules skipped "
            f"(product packages altpay/etl/scripts not vendored in this repo)"
        ]
    return []
