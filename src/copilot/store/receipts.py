"""Chat turn receipts (ARCH-21, ARCH-26): one atomic claim per client_request_id, before any effect."""

from __future__ import annotations

import json
import time
from typing import Any

from src.copilot.store.errors import StoreError
from src.copilot.store.database import CopilotDatabase

# A turn still running after this long is presumed dead (its process crashed): a retry may claim it.
# Longer than the slowest turn (Jev + a 45s+10s LLM call + execution).
TURN_RECEIPT_LEASE_SECONDS = 180.0
TURN_IN_PROGRESS_RETRY_AFTER_SECONDS = 2
# A stored answer a retry gets back: the turn finished, or it failed after something already ran.
REPLAYABLE = ("done", "failed_after_effect")


class TurnInProgressError(StoreError):
    """A duplicate of a chat turn that is still running: 409 + Retry-After, nothing run or charged."""

    def __init__(self) -> None:
        super().__init__(
            409,
            "This message is still being processed. Nothing was run or charged twice; retry in a few seconds "
            "to get its answer.",
        )
        self.retry_after_seconds = TURN_IN_PROGRESS_RETRY_AFTER_SECONDS


_KEY = "customer_id = ? AND conversation_id = ? AND client_request_id = ?"


def claim(
    db: CopilotDatabase, *, customer_id: str, conversation_id: str, client_request_id: str, message_sha256: str
) -> dict[str, Any]:
    """{"status": "claimed"} for the caller that must run the turn, or {"status": "done" |
    "failed_after_effect", "response": ...} for a retry of a turn that already answered or acted.

    A duplicate arriving while the first copy still runs is a 409 that says so (no charge, no effect);
    the same id with another message is a 409 too. A claim left by a crashed turn expires after
    TURN_RECEIPT_LEASE_SECONDS and can be claimed again."""
    key = (customer_id, conversation_id, client_request_id)
    now = time.time()
    with db.immediate_transaction() as conn:
        row = conn.execute(f"SELECT * FROM chat_turn_receipts WHERE {_KEY}", key).fetchone()
        if row is None:
            conn.execute(
                """
                INSERT INTO chat_turn_receipts (
                    customer_id, conversation_id, client_request_id, message_sha256, status, claimed_at_epoch
                ) VALUES (?, ?, ?, ?, 'in_progress', ?)
                """,
                (*key, message_sha256, now),
            )
            return {"status": "claimed"}
        if row["message_sha256"] != message_sha256:
            raise StoreError(
                409, "This client_request_id was already used for a different message in this conversation."
            )
        if row["status"] in REPLAYABLE:
            return {"status": row["status"], "response": json.loads(row["response_json"] or "{}")}
        if now - float(row["claimed_at_epoch"]) < TURN_RECEIPT_LEASE_SECONDS:
            raise TurnInProgressError()
        conn.execute(f"UPDATE chat_turn_receipts SET claimed_at_epoch = ? WHERE {_KEY}", (now, *key))
        return {"status": "claimed"}


def finish(
    db: CopilotDatabase,
    *,
    customer_id: str,
    conversation_id: str,
    client_request_id: str,
    response: dict[str, Any],
    status: str = "done",
) -> None:
    """Store the turn's response ('done', or 'failed_after_effect'), so a retry gets it back."""
    with db.immediate_transaction() as conn:
        conn.execute(
            f"UPDATE chat_turn_receipts SET status = ?, response_json = ?, completed_at_epoch = ? "
            f"WHERE {_KEY} AND status = 'in_progress'",
            (
                status,
                json.dumps(response, ensure_ascii=False, default=str),
                time.time(),
                customer_id,
                conversation_id,
                client_request_id,
            ),
        )


def release(db: CopilotDatabase, *, customer_id: str, conversation_id: str, client_request_id: str) -> None:
    """Drop an unfinished claim (the turn failed before any effect), so a retry can run it."""
    with db.immediate_transaction() as conn:
        conn.execute(
            f"DELETE FROM chat_turn_receipts WHERE {_KEY} AND status = 'in_progress'",
            (customer_id, conversation_id, client_request_id),
        )
