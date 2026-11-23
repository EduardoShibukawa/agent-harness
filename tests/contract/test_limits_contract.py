"""Phase 4 single-source-of-truth contract for cross-layer limits.

The same bound must never be declared twice and must agree at every layer: the
shared module, the FastAPI annotations, the middleware/Pydantic fields and the
append-only ledger checks.  These tests are fast (no model call, no budget spent).
"""

from __future__ import annotations

import ast
from pathlib import Path
from typing import Any

import pytest

from common import limits

ROOT = Path(__file__).resolve().parent.parent.parent
SOURCE_DIRS = (ROOT / "src", ROOT / "altpay", ROOT / "etl", ROOT / "common")
LIMITS_FILE = ROOT / "common" / "limits.py"

# name -> (module, attribute) that must be the *same object* as the shared constant.
SHARED_USAGES = (
    ("MAX_MESSAGE_CHARS", "src.copilot.app", "MAX_MESSAGE_CHARS"),
    ("MAX_BODY_BYTES", "src.copilot.app", "MAX_BODY_BYTES"),
    ("CONVERSATION_ID_RE", "src.copilot.app", "CONVERSATION_ID_RE"),
    # The history read models and the approval ledger moved to the copilot's own store (ARCH-10).
    ("CONVERSATION_ID_RE", "src.copilot.store.conversations", "CONVERSATION_ID_RE"),
    ("CONVERSATION_ID_RE", "src.copilot.store.approvals", "CONVERSATION_ID_RE"),
    ("HISTORY_MAX_LIMIT", "src.copilot.app", "HISTORY_MAX_LIMIT"),
    ("SQLITE_MAX_INT", "src.copilot.app", "SQLITE_MAX_INT"),
    ("MAX_ADVANCE_DAYS", "altpay.router", "MAX_ADVANCE_DAYS"),
    ("HISTORY_MAX_LIMIT", "src.copilot.store.conversations", "HISTORY_MAX_LIMIT"),
    ("SQLITE_MAX_INT", "src.copilot.store.conversations", "SQLITE_MAX_INT"),
    ("HISTORY_MAX_LIMIT", "src.copilot.store.approvals", "HISTORY_MAX_LIMIT"),
    ("MAX_BODY_BYTES", "src.copilot.app", "BodySizeLimitMiddleware"),  # checked via default below
    ("APPROVAL_CLAIM_LEASE_SECONDS", "src.copilot.store.approvals", "APPROVAL_CLAIM_LEASE_SECONDS"),
    ("APPROVAL_CLAIM_LEASE_SECONDS", "src.copilot.store", "APPROVAL_CLAIM_LEASE_SECONDS"),
    ("WEEKLY_BUDGET_CENTS", "altpay.infrastructure.ledger", "WEEKLY_BUDGET_CENTS"),
)

# Consumer files must not re-declare their bound as a literal.  Unrelated settings that happen to
# use the same number (e.g. prompt_max_section_chars=4000, a 30s sqlite timeout) are not included.
NO_LITERAL = {
    "src/copilot/app.py": ("4000", "64 * 1024", "[A-Za-z0-9_-]{1,128}", "2**63 - 1", "le=100"),
    "altpay/router.py": ("366.0",),
    "altpay/infrastructure/ledger.py": ("50000",),
    "src/copilot/store/conversations.py": ("2**63 - 1", "[A-Za-z0-9_-]{1,128}", "= 100"),
    "src/copilot/store/approvals.py": ("2**63 - 1", "[A-Za-z0-9_-]{1,128}", "= 30.0", "= 100"),
    "src/copilot/store/__init__.py": ("= 30.0",),
}


def _import(path: str) -> Any:
    import importlib

    return importlib.import_module(path)


def _constraints(metadata: list[Any]) -> dict[str, float]:
    """Flatten pydantic Ge/Le/MaxLen metadata into {'ge': 1, 'le': 100, ...}."""
    out: dict[str, float] = {}
    for item in metadata or []:
        for key in ("ge", "gt", "le", "lt", "max_length", "min_length"):
            if hasattr(item, key):
                out[key] = getattr(item, key)
    return out


def test_shared_values_are_pinned() -> None:
    """The shared module itself is pinned so a silent edit cannot move every layer at once."""
    assert limits.MAX_MESSAGE_CHARS == 4000
    assert limits.MAX_BODY_BYTES == 64 * 1024
    assert limits.CONVERSATION_ID_RE.pattern == r"[A-Za-z0-9_-]{1,128}"
    assert limits.HISTORY_MAX_LIMIT == 100
    assert limits.SQLITE_MAX_INT == 2**63 - 1
    assert limits.MAX_ADVANCE_DAYS == 366.0
    assert limits.APPROVAL_CLAIM_LEASE_SECONDS == 30.0
    assert limits.WEEKLY_BUDGET_CENTS == 50000


def test_each_limit_is_declared_once_and_imported_everywhere() -> None:
    names = set(limits.__all__)
    declarations: list[tuple[str, str]] = []
    for directory in SOURCE_DIRS:
        for path in directory.rglob("*.py"):
            tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
            for node in ast.walk(tree):
                targets: list[ast.expr] = []
                if isinstance(node, ast.Assign):
                    targets = node.targets
                elif isinstance(node, ast.AnnAssign):
                    targets = [node.target]
                for target in targets:
                    if isinstance(target, ast.Name) and target.id in names and path != LIMITS_FILE:
                        declarations.append((str(path.relative_to(ROOT)), target.id))
    assert declarations == [], f"limits re-declared outside limits.py: {declarations}"

    for name, module_path, attr in SHARED_USAGES:
        if attr == "BodySizeLimitMiddleware":
            continue  # its default is checked against MAX_BODY_BYTES below
        module = _import(module_path)
        assert getattr(module, attr) is getattr(limits, name), f"{module_path}.{attr} is not shared"

    for rel, literals in NO_LITERAL.items():
        text = (ROOT / rel).read_text(encoding="utf-8")
        for literal in literals:
            assert literal not in text, f"{rel} re-declares literal {literal!r}"


def test_router_annotations_and_app_fields_use_the_shared_bounds() -> None:
    router = _import("altpay.router")
    app = _import("src.copilot.app")

    # History query annotations live with the history routes, on the chat service (ARCH-10).
    for alias, expected in (
        (app.HistoryLimit, {"ge": 1, "le": limits.HISTORY_MAX_LIMIT}),
        (app.HistoryOffset, {"ge": 0, "le": limits.SQLITE_MAX_INT}),
        (app.HistoryBefore, {"ge": 1, "le": limits.SQLITE_MAX_INT}),
    ):
        meta = alias.__metadata__[0]
        assert _constraints(meta.metadata) == expected

    assert _constraints(router.ClockUpdateRequest.model_fields["advance_days"].metadata) == {
        "ge": 0,
        "le": limits.MAX_ADVANCE_DAYS,
    }
    assert _constraints(router.ClockUpdateRequest.model_fields["advance_hours"].metadata) == {
        "ge": 0,
        "le": limits.MAX_ADVANCE_DAYS * 24,
    }
    assert _constraints(app.ChatRequest.model_fields["message"].metadata) == {
        "max_length": limits.MAX_MESSAGE_CHARS,
    }
    assert app.BodySizeLimitMiddleware.__init__.__defaults__ == (limits.MAX_BODY_BYTES,)


def test_ledger_checks_use_the_same_bounds_before_touching_the_db() -> None:
    from common.errors import DomainError as LedgerError
    from src.copilot.store.approvals import list_customer_approvals
    from src.copilot.store.conversations import conversation_detail, list_conversations

    class NoDB:
        def read_connection(self) -> Any:
            raise AssertionError("the store must reject bad pagination before opening a connection")

    for kwargs in (
        {"limit": limits.HISTORY_MAX_LIMIT + 1},
        {"offset": limits.SQLITE_MAX_INT + 1},
        {"limit": 0},
        {"offset": -1},
    ):
        with pytest.raises(LedgerError) as err:
            list_conversations(NoDB(), "cus_x", **kwargs)  # type: ignore[arg-type]
        assert err.value.status_code == 422
        with pytest.raises(LedgerError) as err:
            list_customer_approvals(NoDB(), "cus_x", now_utc="2031-03-31T14:00:00Z", **kwargs)  # type: ignore[arg-type]
        assert err.value.status_code == 422
    for kwargs in ({"limit": limits.HISTORY_MAX_LIMIT + 1}, {"before_message_id": limits.SQLITE_MAX_INT + 1}):
        with pytest.raises(LedgerError) as err:
            conversation_detail(NoDB(), "cus_x", "c", now_utc="2031-03-31T14:00:00Z", **kwargs)  # type: ignore[arg-type]
        assert err.value.status_code == 422


def test_http_enforces_the_same_bounds(chat_app_factory: Any) -> None:
    client = chat_app_factory()
    headers = {"X-Customer-Id": "cus_iufrdrca"}

    # Shared message length: 4001 chars is refused by the Pydantic field (no model call).
    too_long = client.post("/chat", headers=headers, json={"message": "x" * (limits.MAX_MESSAGE_CHARS + 1)})
    assert too_long.status_code == 422

    # Shared conversation id pattern: an invalid id is refused before rate limiting or model.
    bad_id = client.post("/chat", headers=headers, json={"message": "hello", "conversation_id": "a" * 129})
    assert bad_id.status_code == 400

    # Shared body size: the middleware rejects before validation.
    huge = client.post("/chat", headers=headers, content=b"x" * (limits.MAX_BODY_BYTES + 1))
    assert huge.status_code == 413

    # Shared history limit: the router annotation refuses above the ledger's own bound.
    over = client.get(
        "/api/customers/cus_iufrdrca/conversations",
        params={"limit": limits.HISTORY_MAX_LIMIT + 1},
    )
    assert over.status_code == 422
