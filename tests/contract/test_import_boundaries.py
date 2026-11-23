"""ARCH-32: AltPay is a vendor. It never imports the collections product (`src/`); the product reaches it
only through its public surface (`altpay`, `altpay.client`); `common/` holds the neutral leaves both
sides share and imports neither. The copilot store raises its own `StoreError`, never `LedgerError`."""

from __future__ import annotations

import ast
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]

pytestmark = pytest.mark.lint
ALTPAY_PUBLIC = {"altpay", "altpay.client"}


def _imports(directory: str) -> list[tuple[str, str]]:
    found = []
    for path in sorted((ROOT / directory).rglob("*.py")):
        tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                found += [(str(path.relative_to(ROOT)), alias.name) for alias in node.names]
            elif isinstance(node, ast.ImportFrom) and node.module and node.level == 0:
                found.append((str(path.relative_to(ROOT)), node.module))
    return found


def _top(module: str) -> str:
    return module.split(".", 1)[0]


def test_altpay_never_imports_the_product() -> None:
    bad = [(f, m) for f, m in _imports("altpay") if _top(m) in {"src", "etl"}]
    assert bad == [], f"the vendor imports the product: {bad}"


def test_the_product_reaches_altpay_only_through_its_public_surface() -> None:
    bad = [(f, m) for f, m in _imports("src") if _top(m) == "altpay" and m not in ALTPAY_PUBLIC]
    assert bad == [], f"src imports AltPay internals: {bad}"


def test_the_etl_never_imports_a_runtime_context() -> None:
    """The batch ETL is its own job (the Dockerfile `etl` target copies only etl/): it never imports src/ or altpay/."""
    bad = [(f, m) for f, m in _imports("etl") if _top(m) in {"src", "altpay"}]
    assert bad == [], f"the ETL imports a runtime context: {bad}"


def test_common_is_a_leaf() -> None:
    bad = [(f, m) for f, m in _imports("common") if _top(m) in {"src", "altpay", "etl"}]
    assert bad == [], f"common imports a context: {bad}"


def test_opentelemetry_is_isolated_to_common_tracing() -> None:
    """GOV-004 §3.4: `opentelemetry` may only be imported inside `common/tracing.py`.

    Every runtime context reaches tracing through that seam, so the SDK is never a hard
    dependency of the product, the vendor (`altpay/`), or the batch ETL.
    """
    allowed = {"common/tracing.py"}
    bad = [
        (path, module)
        for directory in ("src", "altpay", "etl", "common")
        for path, module in _imports(directory)
        if _top(module) == "opentelemetry" and path not in allowed
    ]
    assert bad == [], f"opentelemetry imported outside common/tracing.py: {bad}"


def test_the_copilot_store_owns_its_errors() -> None:
    from altpay.client import LedgerError
    from common.errors import DomainError
    from src.copilot.store.errors import StoreError
    from src.copilot.store.receipts import TurnInProgressError

    store_imports = [m for f, m in _imports("src/copilot/store")]
    assert not any(_top(m) == "altpay" for m in store_imports), store_imports
    assert issubclass(StoreError, DomainError) and issubclass(LedgerError, DomainError)
    assert not issubclass(StoreError, LedgerError) and issubclass(TurnInProgressError, StoreError)
