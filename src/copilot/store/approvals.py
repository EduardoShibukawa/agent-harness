"""HITL approval ledger and its execution state machine (ADR-003), owned by the copilot (ARCH-10).

Two append-only tables, both refusing UPDATE/DELETE by trigger:

* ``approval_events``: issued -> consumed | rejected | superseded (one terminal event per draft);
* ``approval_attempts``: claimed -> succeeded | failed (one live claim and one success per draft).

A draft is claimed before it runs (BEGIN IMMEDIATE), so two concurrent approvals execute once. A claim
has a bounded lease (``APPROVAL_CLAIM_LEASE_SECONDS``, wall clock or AltPay's virtual clock): a crashed
claim reconciles to ``failed`` and the collector can retry it. Every write a draft performs carries the
deterministic ``apr_<approval_id>`` idempotency key, so a retry replays instead of sending twice.

``now_utc`` is always passed in by the store facade (AltPay's virtual clock when it is reachable).
"""

from __future__ import annotations

import json
import sqlite3
import time
import uuid
from collections.abc import Sequence
from typing import Any

from common.limits import APPROVAL_CLAIM_LEASE_SECONDS, CONVERSATION_ID_RE, HISTORY_MAX_LIMIT, SQLITE_MAX_INT
from common.money import fmt_money
from common.utc import parse_utc_iso
from src.copilot.store.database import CopilotDatabase
from src.copilot.store.errors import StoreError
from src.copilot.store.text import conversation_title

LEASE_EXPIRED_ERROR = "Execution interrupted before completion (claim lease expired); ready to retry."
# A claim found live at process start: the process that held it is gone (ARCH-34).
INTERRUPTED_CLAIM_ERROR = "Execution interrupted before completion (the process restarted); ready to retry."
VALID_APPROVAL_STATES = {"open", "failed", "recent"}

_LIVE_CLAIM_FILTER = """
    c.status = 'claimed'
    AND NOT EXISTS (
        SELECT 1 FROM approval_attempts t
        WHERE t.approval_id = c.approval_id AND t.attempt_no = c.attempt_no AND t.status IN ('succeeded', 'failed')
    )
    AND NOT EXISTS (
        SELECT 1 FROM approval_events e WHERE e.approval_id = c.approval_id AND e.event <> 'issued'
    )
"""


def approval_idempotency_key(approval_id: str) -> str:
    """Stable idempotency key derived from `approval_id`, threaded through every write the draft performs."""
    return f"apr_{approval_id}"


# --- Projection ---------------------------------------------------------------------------------
def is_claim_expired(
    claim_row: sqlite3.Row | dict[str, Any],
    now_utc: str,
    lease_seconds: float = APPROVAL_CLAIM_LEASE_SECONDS,
    now_epoch: float | None = None,
) -> bool:
    """True when a live 'claimed' row has exceeded its bounded execution lease (wall clock or virtual clock)."""
    if lease_seconds <= 0:
        return True
    claimed_epoch = claim_row["claimed_at_epoch"]
    if claimed_epoch is None:
        return True
    epoch = time.time() if now_epoch is None else now_epoch
    if (epoch - float(claimed_epoch)) >= lease_seconds:
        return True
    try:
        virtual_elapsed = (parse_utc_iso(now_utc) - parse_utc_iso(str(claim_row["created_at_utc"]))).total_seconds()
        if virtual_elapsed >= lease_seconds:
            return True
    except Exception:
        pass
    return False


def reconcile_expired_claims_in_tx(
    conn: sqlite3.Connection,
    *,
    now_utc: str,
    customer_id: str | None = None,
    conversation_id: str | None = None,
    approval_id: str | None = None,
    lease_seconds: float = APPROVAL_CLAIM_LEASE_SECONDS,
    error: str = LEASE_EXPIRED_ERROR,
) -> list[str]:
    """Append a 'failed' row for any 'claimed' attempt whose bounded lease has expired.

    `lease_seconds=0` fails every live claim: the startup reconciliation (`CopilotStore.initialize`)."""
    clauses = [_LIVE_CLAIM_FILTER]
    params: list[Any] = []
    for column, value in (
        ("customer_id", customer_id),
        ("conversation_id", conversation_id),
        ("approval_id", approval_id),
    ):
        if value is not None:
            clauses.append(f"c.{column} = ?")
            params.append(value)
    rows = conn.execute(
        f"""
        SELECT c.approval_id, c.customer_id, c.conversation_id, c.attempt_no, c.idempotency_key,
               c.created_at_utc, c.claimed_at_epoch
        FROM approval_attempts c
        WHERE {" AND ".join(clauses)}
        ORDER BY c.attempt_id ASC
        """,
        tuple(params),
    ).fetchall()
    now_epoch = time.time()
    reconciled: list[str] = []
    for row in rows:
        if is_claim_expired(row, now_utc, lease_seconds, now_epoch=now_epoch):
            _append_attempt(conn, row, "failed", now_utc, error=error)
            reconciled.append(str(row["approval_id"]))
    return reconciled


def build_approval_projection(
    issued_row: sqlite3.Row | dict[str, Any],
    terminal_row: sqlite3.Row | dict[str, Any] | None,
    attempt_rows: Sequence[sqlite3.Row | dict[str, Any]],
    *,
    now_utc: str,
    lease_seconds: float = APPROVAL_CLAIM_LEASE_SECONDS,
) -> dict[str, Any]:
    """Project an approval's full execution state from append-only approval_events + approval_attempts."""
    payload = json.loads(issued_row["payload_json"] or "{}")
    approval_id = str(issued_row["approval_id"])

    attempt_count = 0
    last_error: str | None = None
    latest_attempt_status: str | None = None
    latest_claim_row: sqlite3.Row | dict[str, Any] | None = None
    for row in attempt_rows:
        st = str(row["status"])
        if st == "claimed":
            attempt_count += 1
            latest_attempt_status = "claimed"
            latest_claim_row = row
        elif st == "failed":
            latest_attempt_status = "failed"
            last_error = str(row["error"] or "Approval execution failed.")
        elif st == "succeeded":
            latest_attempt_status = "succeeded"
            last_error = None

    if latest_attempt_status == "claimed" and terminal_row is None and latest_claim_row is not None:
        if is_claim_expired(latest_claim_row, now_utc, lease_seconds):
            latest_attempt_status = "failed"
            last_error = LEASE_EXPIRED_ERROR

    if terminal_row is not None:
        state = str(terminal_row["event"])
        if state == "consumed":
            last_error = None
    elif latest_attempt_status == "claimed":
        state = "executing"
    elif latest_attempt_status == "failed":
        state = "failed"
    elif latest_attempt_status == "succeeded":
        state = "consumed"
        last_error = None
    else:
        state = "open"

    cost_cents = int(payload.get("cost_cents") or 0)
    updated_at_utc = (
        str(terminal_row["created_at_utc"])
        if terminal_row is not None
        else (str(attempt_rows[-1]["created_at_utc"]) if attempt_rows else str(issued_row["created_at_utc"]))
    )
    return {
        **payload,
        "approval_id": approval_id,
        "customer_id": str(issued_row["customer_id"]),
        "conversation_id": str(issued_row["conversation_id"]),
        "state": state,
        "status": str(terminal_row["event"]) if terminal_row is not None else "issued",
        "title": str(payload.get("title") or ""),
        "cost_cents": cost_cents,
        "cost_label": str(payload.get("cost_label") or fmt_money(cost_cents, "")),
        "summary": str(payload.get("summary") or ""),
        "created_at_utc": str(issued_row["created_at_utc"]),
        "updated_at_utc": updated_at_utc,
        "last_error": last_error,
        "attempt_count": attempt_count,
        "idempotency_key": approval_idempotency_key(approval_id),
    }


def get_approval_projection(
    conn: sqlite3.Connection,
    customer_id: str,
    conversation_id: str,
    approval_id: str,
    *,
    now_utc: str,
    lease_seconds: float = APPROVAL_CLAIM_LEASE_SECONDS,
) -> tuple[dict[str, Any], dict[str, Any]] | None:
    """(projection, raw_payload) for one approval scoped to (customer_id, conversation_id), or None."""
    events = conn.execute(
        """
        SELECT approval_id, customer_id, conversation_id, event, payload_json, created_at_utc
        FROM approval_events WHERE customer_id = ? AND conversation_id = ? AND approval_id = ?
        ORDER BY event_id ASC
        """,
        (customer_id, conversation_id, approval_id),
    ).fetchall()
    issued_row = next((r for r in events if r["event"] == "issued"), None)
    if issued_row is None:
        return None
    terminal_row = next((r for r in reversed(events) if r["event"] != "issued"), None)
    attempts = conn.execute(
        """
        SELECT attempt_id, approval_id, customer_id, conversation_id, attempt_no, status,
               idempotency_key, error, created_at_utc, claimed_at_epoch
        FROM approval_attempts WHERE customer_id = ? AND conversation_id = ? AND approval_id = ?
        ORDER BY attempt_id ASC
        """,
        (customer_id, conversation_id, approval_id),
    ).fetchall()
    proj = build_approval_projection(
        issued_row, terminal_row, list(attempts), now_utc=now_utc, lease_seconds=lease_seconds
    )
    return proj, json.loads(issued_row["payload_json"] or "{}")


# --- Writes -------------------------------------------------------------------------------------
def _open_rows(conn: sqlite3.Connection, customer_id: str, conversation_id: str) -> list[sqlite3.Row]:
    return conn.execute(
        """
        SELECT i.approval_id, i.payload_json, i.created_at_utc
        FROM approval_events i
        WHERE i.customer_id = ? AND i.conversation_id = ? AND i.event = 'issued'
          AND NOT EXISTS (SELECT 1 FROM approval_events t WHERE t.approval_id = i.approval_id AND t.event <> 'issued')
        ORDER BY i.event_id DESC
        """,
        (customer_id, conversation_id),
    ).fetchall()


def _append_event(
    conn: sqlite3.Connection,
    approval_id: str,
    customer_id: str,
    conversation_id: str,
    event: str,
    payload: dict[str, Any] | None,
    at_utc: str,
) -> None:
    conn.execute(
        """
        INSERT INTO approval_events (approval_id, customer_id, conversation_id, event, payload_json, created_at_utc)
        VALUES (?, ?, ?, ?, ?, ?)
        """,
        (
            approval_id,
            customer_id,
            conversation_id,
            event,
            json.dumps(payload, ensure_ascii=False) if payload is not None else None,
            at_utc,
        ),
    )


def _append_attempt(
    conn: sqlite3.Connection, claim: sqlite3.Row | dict[str, Any], status: str, at_utc: str, *, error: str | None = None
) -> None:
    conn.execute(
        """
        INSERT INTO approval_attempts (
            approval_id, customer_id, conversation_id, attempt_no, status,
            idempotency_key, error, created_at_utc, claimed_at_epoch
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, NULL)
        """,
        (
            claim["approval_id"],
            claim["customer_id"],
            claim["conversation_id"],
            int(claim["attempt_no"]),
            status,
            claim["idempotency_key"],
            error,
            at_utc,
        ),
    )


def _with_payload(proj: dict[str, Any], raw_payload: dict[str, Any], *, event: str | None = None) -> dict[str, Any]:
    result: dict[str, Any] = {**proj, "approval": dict(proj), "pending_approval": raw_payload}
    if event is not None:
        result["event"] = event
    return result


def _not_open(approval_id: str) -> StoreError:
    return StoreError(409, f"Approval '{approval_id}' is not an open draft issued for this customer and conversation.")


def issue(
    db: CopilotDatabase,
    *,
    customer_id: str,
    conversation_id: str,
    pending: dict[str, Any],
    now_utc: str,
    lease_seconds: float = APPROVAL_CLAIM_LEASE_SECONDS,
) -> dict[str, Any]:
    """Record a server-issued draft; any older open/failed draft in the conversation is superseded."""
    approval_id = str(pending.get("approval_id") or f"apr_{uuid.uuid4().hex[:12]}")
    payload = {**pending, "approval_id": approval_id, "customer_id": customer_id}
    with db.immediate_transaction() as conn:
        reconcile_expired_claims_in_tx(
            conn, now_utc=now_utc, customer_id=customer_id, conversation_id=conversation_id, lease_seconds=lease_seconds
        )
        open_rows = _open_rows(conn, customer_id, conversation_id)
        for old_row in open_rows:
            old_id = str(old_row["approval_id"])
            found = get_approval_projection(
                conn, customer_id, conversation_id, old_id, now_utc=now_utc, lease_seconds=lease_seconds
            )
            if found is not None and found[0]["state"] == "executing":
                raise StoreError(409, f"Approval '{old_id}' is currently executing in this conversation.")
        superseded = [str(r["approval_id"]) for r in open_rows]
        for old_id in superseded:
            _append_event(conn, old_id, customer_id, conversation_id, "superseded", None, now_utc)
        try:
            _append_event(conn, approval_id, customer_id, conversation_id, "issued", payload, now_utc)
        except sqlite3.IntegrityError as exc:
            raise StoreError(409, f"Approval '{approval_id}' was already issued.") from exc
        found_new = get_approval_projection(
            conn, customer_id, conversation_id, approval_id, now_utc=now_utc, lease_seconds=lease_seconds
        )
        assert found_new is not None
        proj, _ = found_new
    return {
        **proj,
        "approval_id": approval_id,
        "pending_approval": payload,
        "approval": dict(proj),
        "superseded": superseded,
    }


def open_draft(
    db: CopilotDatabase,
    customer_id: str,
    conversation_id: str,
    *,
    now_utc: str,
    lease_seconds: float = APPROVAL_CLAIM_LEASE_SECONDS,
) -> dict[str, Any] | None:
    """The latest server-issued draft for this customer + conversation that is not yet terminal."""
    with db.read_connection() as conn:
        rows = _open_rows(conn, customer_id, conversation_id)
        if not rows:
            return None
        found = get_approval_projection(
            conn,
            customer_id,
            conversation_id,
            str(rows[0]["approval_id"]),
            now_utc=now_utc,
            lease_seconds=lease_seconds,
        )
    if found is None:
        return None
    proj, raw_payload = found
    if proj["state"] == "open":
        return raw_payload
    return {
        **raw_payload,
        "state": proj["state"],
        "last_error": proj["last_error"],
        "attempt_count": proj["attempt_count"],
        "idempotency_key": proj["idempotency_key"],
    }


def claim(
    db: CopilotDatabase,
    *,
    customer_id: str,
    conversation_id: str,
    approval_id: str,
    now_utc: str,
    retry_only: bool = False,
    lease_seconds: float = APPROVAL_CLAIM_LEASE_SECONDS,
) -> dict[str, Any]:
    """Atomically claim an open (or failed) draft for execution; `retry_only` claims a failed one only."""
    target_id = str(approval_id or "").strip()
    if not target_id:
        raise StoreError(404, "Approval ID is required.")
    with db.immediate_transaction() as conn:
        reconcile_expired_claims_in_tx(
            conn,
            now_utc=now_utc,
            customer_id=customer_id,
            conversation_id=conversation_id,
            approval_id=target_id,
            lease_seconds=lease_seconds,
        )
        found = get_approval_projection(
            conn, customer_id, conversation_id, target_id, now_utc=now_utc, lease_seconds=lease_seconds
        )
        if found is None:
            raise _not_open(target_id)
        state = found[0]["state"]
        if retry_only and state != "failed":
            raise StoreError(409, f"Approval '{target_id}' is in state '{state}' and cannot be retried.")
        if state not in {"open", "failed"}:
            raise StoreError(409, f"Approval '{target_id}' is in state '{state}' and cannot be claimed.")
        next_attempt_no = int(found[0]["attempt_count"]) + 1
        idem_key = approval_idempotency_key(target_id)
        try:
            conn.execute(
                """
                INSERT INTO approval_attempts (
                    approval_id, customer_id, conversation_id, attempt_no, status,
                    idempotency_key, error, created_at_utc, claimed_at_epoch
                ) VALUES (?, ?, ?, ?, 'claimed', ?, NULL, ?, ?)
                """,
                (target_id, customer_id, conversation_id, next_attempt_no, idem_key, now_utc, time.time()),
            )
        except sqlite3.IntegrityError as exc:
            raise StoreError(409, f"Approval '{target_id}' is already claimed for execution.") from exc
        updated = get_approval_projection(
            conn, customer_id, conversation_id, target_id, now_utc=now_utc, lease_seconds=lease_seconds
        )
        assert updated is not None
        proj, raw_payload = updated
    return _with_payload(
        proj,
        {
            **raw_payload,
            "idempotency_key": idem_key,
            "attempt_count": next_attempt_no,
            "state": proj["state"],
            "last_error": proj["last_error"],
        },
        event="claimed",
    )


def _live_claim(
    conn: sqlite3.Connection, customer_id: str, conversation_id: str, approval_id: str
) -> sqlite3.Row | None:
    return conn.execute(
        f"""
        SELECT c.approval_id, c.customer_id, c.conversation_id, c.attempt_no, c.idempotency_key
        FROM approval_attempts c
        WHERE c.customer_id = ? AND c.conversation_id = ? AND c.approval_id = ? AND {_LIVE_CLAIM_FILTER}
        ORDER BY c.attempt_id DESC LIMIT 1
        """,
        (customer_id, conversation_id, approval_id),
    ).fetchone()


def complete(
    db: CopilotDatabase,
    *,
    customer_id: str,
    conversation_id: str,
    approval_id: str,
    now_utc: str,
    lease_seconds: float = APPROVAL_CLAIM_LEASE_SECONDS,
) -> dict[str, Any]:
    """Record a successful execution: 'succeeded' in approval_attempts and 'consumed' in approval_events."""
    target_id = str(approval_id or "").strip()
    if not target_id:
        raise StoreError(404, "Approval ID is required.")
    with db.immediate_transaction() as conn:
        if (
            get_approval_projection(
                conn, customer_id, conversation_id, target_id, now_utc=now_utc, lease_seconds=lease_seconds
            )
            is None
        ):
            raise _not_open(target_id)
        claim_row = _live_claim(conn, customer_id, conversation_id, target_id)
        if claim_row is None:
            raise StoreError(409, f"Approval '{target_id}' has no active execution claim to complete.")
        try:
            _append_attempt(conn, claim_row, "succeeded", now_utc)
            _append_event(conn, target_id, customer_id, conversation_id, "consumed", None, now_utc)
        except sqlite3.IntegrityError as exc:
            raise StoreError(409, f"Approval '{target_id}' was already resolved.") from exc
        updated = get_approval_projection(
            conn, customer_id, conversation_id, target_id, now_utc=now_utc, lease_seconds=lease_seconds
        )
        assert updated is not None
    return _with_payload(*updated, event="consumed")


def fail(
    db: CopilotDatabase,
    *,
    customer_id: str,
    conversation_id: str,
    approval_id: str,
    error: str,
    now_utc: str,
    lease_seconds: float = APPROVAL_CLAIM_LEASE_SECONDS,
) -> dict[str, Any]:
    """Record a failed attempt without consuming the draft, so it can be retried safely."""
    target_id = str(approval_id or "").strip()
    if not target_id:
        raise StoreError(404, "Approval ID is required.")
    error_text = (str(error or "Approval execution failed.").strip() or "Approval execution failed.")[:500]
    with db.immediate_transaction() as conn:
        if (
            get_approval_projection(
                conn, customer_id, conversation_id, target_id, now_utc=now_utc, lease_seconds=lease_seconds
            )
            is None
        ):
            raise _not_open(target_id)
        claim_row = _live_claim(conn, customer_id, conversation_id, target_id)
        if claim_row is None:
            raise StoreError(409, f"Approval '{target_id}' has no active execution claim to mark failed.")
        try:
            _append_attempt(conn, claim_row, "failed", now_utc, error=error_text)
        except sqlite3.IntegrityError as exc:
            raise StoreError(409, f"Approval '{target_id}' attempt was already resolved.") from exc
        updated = get_approval_projection(
            conn, customer_id, conversation_id, target_id, now_utc=now_utc, lease_seconds=lease_seconds
        )
        assert updated is not None
    return _with_payload(*updated, event="failed")


def resolve(
    db: CopilotDatabase,
    *,
    customer_id: str,
    conversation_id: str,
    approval_id: str,
    decision: str,
    now_utc: str,
    lease_seconds: float = APPROVAL_CLAIM_LEASE_SECONDS,
) -> dict[str, Any]:
    """Reject / supersede a draft (or approve: claim + complete, kept for callers without execution)."""
    norm = decision.strip().lower()
    common = {
        "customer_id": customer_id,
        "conversation_id": conversation_id,
        "approval_id": approval_id,
        "now_utc": now_utc,
        "lease_seconds": lease_seconds,
    }
    if norm in {"approve", "consumed"}:
        with db.read_connection() as conn:
            found = get_approval_projection(
                conn, customer_id, conversation_id, approval_id, now_utc=now_utc, lease_seconds=lease_seconds
            )
        if found is None:
            raise _not_open(approval_id)
        if found[0]["state"] in {"open", "failed"}:
            claim(db, **common)
        return complete(db, **common)

    event = {"reject": "rejected", "rejected": "rejected", "supersede": "superseded", "superseded": "superseded"}.get(
        norm
    )
    if event is None:
        raise StoreError(422, f"Unknown approval decision '{decision}'.")
    with db.immediate_transaction() as conn:
        reconcile_expired_claims_in_tx(
            conn,
            now_utc=now_utc,
            customer_id=customer_id,
            conversation_id=conversation_id,
            approval_id=approval_id,
            lease_seconds=lease_seconds,
        )
        found = get_approval_projection(
            conn, customer_id, conversation_id, approval_id, now_utc=now_utc, lease_seconds=lease_seconds
        )
        if found is None or found[0]["state"] not in {"open", "failed"}:
            raise _not_open(approval_id)
        try:
            _append_event(conn, approval_id, customer_id, conversation_id, event, None, now_utc)
        except sqlite3.IntegrityError as exc:
            raise _not_open(approval_id) from exc
        updated = get_approval_projection(
            conn, customer_id, conversation_id, approval_id, now_utc=now_utc, lease_seconds=lease_seconds
        )
        assert updated is not None
    return _with_payload(*updated, event=event)


# --- Inbox --------------------------------------------------------------------------------------
def list_customer_approvals(
    db: CopilotDatabase,
    customer_id: str,
    *,
    state: str = "recent",
    limit: int = 50,
    offset: int = 0,
    now_utc: str,
    lease_seconds: float = APPROVAL_CLAIM_LEASE_SECONDS,
) -> list[dict[str, Any]]:
    """Approval projections across conversations for one customer (`state`: open | failed | recent)."""
    state_norm = (state or "recent").strip().lower()
    if state_norm not in VALID_APPROVAL_STATES:
        raise StoreError(422, f"Invalid approval state '{state}'. Expected one of: open, failed, recent.")
    if not 1 <= limit <= HISTORY_MAX_LIMIT or not 0 <= offset <= SQLITE_MAX_INT:
        raise StoreError(422, "Invalid approval pagination.")
    with db.read_connection() as conn:
        conn.execute("BEGIN")
        issued_rows = conn.execute(
            """
            SELECT i.event_id, i.approval_id, i.customer_id, i.conversation_id, i.payload_json, i.created_at_utc,
                   t.event AS terminal_event, t.created_at_utc AS terminal_created_at_utc,
                   meta.title AS meta_title, meta.invoice_number, meta.origin_tab,
                   (
                       SELECT c.content FROM conversations c
                       WHERE c.customer_id = i.customer_id AND c.conversation_id = i.conversation_id AND c.role = 'user'
                       ORDER BY c.message_id ASC LIMIT 1
                   ) AS first_user_message
            FROM approval_events i
            LEFT JOIN approval_events t
              ON t.approval_id = i.approval_id AND t.customer_id = i.customer_id
             AND t.conversation_id = i.conversation_id AND t.event <> 'issued'
            LEFT JOIN conversation_meta meta
              ON meta.customer_id = i.customer_id AND meta.conversation_id = i.conversation_id
            WHERE i.customer_id = ? AND i.event = 'issued'
            ORDER BY i.event_id DESC
            """,
            (customer_id,),
        ).fetchall()
        attempt_rows = conn.execute(
            """
            SELECT attempt_id, approval_id, customer_id, conversation_id, attempt_no, status,
                   idempotency_key, error, created_at_utc, claimed_at_epoch
            FROM approval_attempts WHERE customer_id = ? ORDER BY attempt_id ASC
            """,
            (customer_id,),
        ).fetchall()

    attempts_by_aid: dict[str, list[sqlite3.Row]] = {}
    for a_row in attempt_rows:
        attempts_by_aid.setdefault(str(a_row["approval_id"]), []).append(a_row)

    results: list[dict[str, Any]] = []
    for row in issued_rows:
        if not CONVERSATION_ID_RE.fullmatch(str(row["conversation_id"])):
            continue
        term_row = (
            {"event": row["terminal_event"], "created_at_utc": row["terminal_created_at_utc"]}
            if row["terminal_event"] is not None
            else None
        )
        proj = build_approval_projection(
            row,
            term_row,
            attempts_by_aid.get(str(row["approval_id"]), []),
            now_utc=now_utc,
            lease_seconds=lease_seconds,
        )
        if state_norm in {"open", "failed"} and proj["state"] != state_norm:
            continue
        results.append(
            {
                **proj,
                "conversation_title": row["meta_title"] or conversation_title(row["first_user_message"]),
                "invoice_number": row["invoice_number"],
                "origin_tab": row["origin_tab"],
            }
        )
    return results[offset : offset + limit]
