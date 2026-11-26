"""The copilot's own repository (ARCH-10): conversations, the HITL approval ledger and turn receipts.

Callers pass canonical customer ids (the chat service resolves aliases before any store call). Times
come from `clock` (AltPay's virtual clock in the app, so a draft, a claim lease and an archive stamp
follow the simulated time the collector sees), falling back to wall-clock UTC when it is unreachable."""

from __future__ import annotations

from datetime import datetime, timezone
from typing import Any, Callable

from common.limits import APPROVAL_CLAIM_LEASE_SECONDS
from src.copilot.store import approvals, conversations, receipts
from src.copilot.store.approvals import approval_idempotency_key
from src.copilot.store.database import CopilotDatabase, CopilotStoreSettings
from src.copilot.store.receipts import TURN_RECEIPT_LEASE_SECONDS, TurnInProgressError


def _utc_now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


class CopilotStore:
    """One façade over the copilot's SQLite file; every write is one BEGIN IMMEDIATE transaction."""

    def __init__(
        self,
        settings: CopilotStoreSettings,
        db: CopilotDatabase | None = None,
        *,
        clock: Callable[[], str] | None = None,
    ) -> None:
        self.db = db or CopilotDatabase(settings)
        self._clock = clock
        # Bounded execution lease of a claimed approval (tests shorten it to simulate a crash).
        self.claim_lease_seconds = APPROVAL_CLAIM_LEASE_SECONDS

    def initialize(self, force_reset: bool = False) -> None:
        """Create or migrate copilot.db; then, unless reset, fail every claim a previous process left live
        (it cannot still be running), with the same reconciliation as an expired lease and the facade's
        virtual clock, so the ledger never mixes wall-clock and virtual timestamps (ARCH-34)."""
        self.db.ensure_initialized(force_reset=force_reset)
        if not force_reset:
            with self.db.immediate_transaction() as conn:
                approvals.reconcile_expired_claims_in_tx(
                    conn, now_utc=self.now_utc(), lease_seconds=0, error=approvals.INTERRUPTED_CLAIM_ERROR
                )

    def set_clock(self, clock: Callable[[], str] | None) -> None:
        self._clock = clock

    def now_utc(self) -> str:
        if self._clock is not None:
            try:
                return str(self._clock())
            except Exception:  # AltPay unreachable: wall clock rather than no history at all
                pass
        return _utc_now()

    def _lease(self) -> dict[str, Any]:
        return {"lease_seconds": float(self.claim_lease_seconds)}

    # Conversations -------------------------------------------------------------------------------
    def append_turn(
        self,
        *,
        customer_id: str,
        conversation_id: str,
        role: str,
        content: str,
        actions: list[dict[str, Any]] | None = None,
        blocks: dict[str, Any] | None = None,
        model_cost_cents: int = 0,
        elapsed_ms: int = 0,
        created_at_utc: str | None = None,
        invoice_number: str | None = None,
        origin_tab: str | None = None,
    ) -> None:
        conversations.append_turn(
            self.db,
            conversation_id=conversation_id,
            customer_id=customer_id,
            role=role,
            content=content,
            actions=actions,
            blocks=blocks,
            model_cost_cents=model_cost_cents,
            elapsed_ms=elapsed_ms,
            created_at_utc=created_at_utc or self.now_utc(),
            invoice_number=invoice_number,
            origin_tab=origin_tab,
        )

    def recent_messages(self, customer_id: str, conversation_id: str, limit: int = 20) -> list[dict[str, Any]]:
        return conversations.recent_messages(self.db, customer_id, conversation_id, limit)

    def list_conversations(
        self, customer_id: str, *, q: str = "", include_archived: bool = False, limit: int = 50, offset: int = 0
    ) -> list[dict[str, Any]]:
        return conversations.list_conversations(
            self.db, customer_id, q=q, include_archived=include_archived, limit=limit, offset=offset
        )

    def conversation_detail(
        self, customer_id: str, conversation_id: str, *, before_message_id: int | None = None, limit: int = 50
    ) -> dict[str, Any]:
        return conversations.conversation_detail(
            self.db,
            customer_id,
            conversation_id,
            now_utc=self.now_utc(),
            before_message_id=before_message_id,
            limit=limit,
            **self._lease(),
        )

    def update_conversation_meta(
        self, customer_id: str, conversation_id: str, *, title: str | None = None, archived: bool | None = None
    ) -> dict[str, Any]:
        return conversations.update_conversation_meta(
            self.db, customer_id, conversation_id, now_utc=self.now_utc(), title=title, archived=archived
        )

    # Approvals (issued -> consumed | rejected | superseded; claimed -> succeeded | failed) -----------
    def issue_approval(
        self, *, customer_id: str, conversation_id: str, pending: dict[str, Any], at_utc: str | None = None
    ) -> dict[str, Any]:
        return approvals.issue(
            self.db,
            customer_id=customer_id,
            conversation_id=conversation_id,
            pending=pending,
            now_utc=at_utc or self.now_utc(),
            **self._lease(),
        )

    def get_open_approval(self, customer_id: str, conversation_id: str) -> dict[str, Any] | None:
        return approvals.open_draft(self.db, customer_id, conversation_id, now_utc=self.now_utc(), **self._lease())

    def claim_approval(self, *, customer_id: str, conversation_id: str, approval_id: str) -> dict[str, Any]:
        """Atomically claim an open (or failed) server-issued draft for execution."""
        return approvals.claim(
            self.db,
            customer_id=customer_id,
            conversation_id=conversation_id,
            approval_id=approval_id,
            now_utc=self.now_utc(),
            **self._lease(),
        )

    def retry_approval(self, *, customer_id: str, conversation_id: str, approval_id: str) -> dict[str, Any]:
        """Claim a failed (or lease-expired) draft again; its writes replay under the same idempotency key."""
        return approvals.claim(
            self.db,
            customer_id=customer_id,
            conversation_id=conversation_id,
            approval_id=approval_id,
            now_utc=self.now_utc(),
            retry_only=True,
            **self._lease(),
        )

    def complete_approval(self, *, customer_id: str, conversation_id: str, approval_id: str) -> dict[str, Any]:
        return approvals.complete(
            self.db,
            customer_id=customer_id,
            conversation_id=conversation_id,
            approval_id=approval_id,
            now_utc=self.now_utc(),
            **self._lease(),
        )

    def fail_approval(self, *, customer_id: str, conversation_id: str, approval_id: str, error: str) -> dict[str, Any]:
        return approvals.fail(
            self.db,
            customer_id=customer_id,
            conversation_id=conversation_id,
            approval_id=approval_id,
            error=error,
            now_utc=self.now_utc(),
            **self._lease(),
        )

    def resolve_approval(
        self, *, customer_id: str, conversation_id: str, approval_id: str, decision: str, at_utc: str | None = None
    ) -> dict[str, Any]:
        return approvals.resolve(
            self.db,
            customer_id=customer_id,
            conversation_id=conversation_id,
            approval_id=approval_id,
            decision=decision,
            now_utc=at_utc or self.now_utc(),
            **self._lease(),
        )

    def list_approvals(
        self, customer_id: str, *, state: str = "recent", limit: int = 50, offset: int = 0
    ) -> list[dict[str, Any]]:
        return approvals.list_customer_approvals(
            self.db, customer_id, state=state, limit=limit, offset=offset, now_utc=self.now_utc(), **self._lease()
        )

    # Turn receipts -------------------------------------------------------------------------------
    def claim_turn_receipt(
        self, *, customer_id: str, conversation_id: str, client_request_id: str, message_sha256: str
    ) -> dict[str, Any]:
        return receipts.claim(
            self.db,
            customer_id=customer_id,
            conversation_id=conversation_id,
            client_request_id=client_request_id,
            message_sha256=message_sha256,
        )

    def complete_turn_receipt(
        self, *, customer_id: str, conversation_id: str, client_request_id: str, response: dict[str, Any]
    ) -> None:
        receipts.finish(
            self.db,
            customer_id=customer_id,
            conversation_id=conversation_id,
            client_request_id=client_request_id,
            response=response,
        )

    def fail_turn_receipt_after_effect(
        self, *, customer_id: str, conversation_id: str, client_request_id: str, response: dict[str, Any]
    ) -> None:
        receipts.finish(
            self.db,
            customer_id=customer_id,
            conversation_id=conversation_id,
            client_request_id=client_request_id,
            response=response,
            status="failed_after_effect",
        )

    def release_turn_receipt(self, *, customer_id: str, conversation_id: str, client_request_id: str) -> None:
        receipts.release(
            self.db, customer_id=customer_id, conversation_id=conversation_id, client_request_id=client_request_id
        )


__all__ = [
    "CopilotDatabase",
    "CopilotStore",
    "TURN_RECEIPT_LEASE_SECONDS",
    "TurnInProgressError",
    "approval_idempotency_key",
]
