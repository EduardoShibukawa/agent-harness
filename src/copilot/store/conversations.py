"""Conversation transcript (append-only turns) and its read models: the rail, one conversation, metadata.

Each assistant turn stores its validated `blocks/1` document (`blocks_json`); a legacy turn without one
is projected on read from `actions_json` (src/blocks.py), never rewritten."""

from __future__ import annotations

import json
import sqlite3
from typing import Any

from src.copilot.store.errors import StoreError
from src.blocks import with_blocks
from common.limits import APPROVAL_CLAIM_LEASE_SECONDS, CONVERSATION_ID_RE, HISTORY_MAX_LIMIT, SQLITE_MAX_INT
from src.copilot.store.approvals import build_approval_projection
from src.copilot.store.database import CopilotDatabase
from src.copilot.store.text import conversation_title, normalize_conversation_title, preview_text


def append_turn(
    db: CopilotDatabase,
    *,
    conversation_id: str,
    customer_id: str,
    role: str,
    content: str,
    actions: list[dict[str, Any]] | None = None,
    blocks: dict[str, Any] | None = None,
    model_cost_cents: int = 0,
    elapsed_ms: int = 0,
    created_at_utc: str,
    invoice_number: str | None = None,
    origin_tab: str | None = None,
) -> None:
    if role not in {"user", "assistant"}:
        raise StoreError(422, "role must be 'user' or 'assistant'.")
    if int(model_cost_cents) < 0 or int(elapsed_ms) < 0:
        raise StoreError(422, "model_cost_cents and elapsed_ms must be >= 0.")
    with db.immediate_transaction() as conn:
        if role == "user":
            # Continuing an archived conversation reopens it along with the new persisted turn.
            conn.execute(
                "UPDATE conversation_meta SET archived_at = NULL "
                "WHERE customer_id = ? AND conversation_id = ? AND archived_at IS NOT NULL",
                (customer_id, conversation_id),
            )
        if role == "user" and (invoice_number is not None or origin_tab is not None):
            # Only the first turn establishes context. Later turns and URL overrides do not rewrite it.
            conn.execute(
                """
                INSERT INTO conversation_meta (customer_id, conversation_id, invoice_number, origin_tab)
                SELECT ?, ?, ?, ? WHERE NOT EXISTS (
                    SELECT 1 FROM conversations WHERE customer_id = ? AND conversation_id = ?
                )
                ON CONFLICT (customer_id, conversation_id) DO NOTHING
                """,
                (customer_id, conversation_id, invoice_number, origin_tab, customer_id, conversation_id),
            )
        conn.execute(
            """
            INSERT INTO conversations (
                conversation_id, customer_id, role, content, actions_json, blocks_json,
                model_cost_cents, elapsed_ms, created_at_utc
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
            """,
            (
                conversation_id,
                customer_id,
                role,
                content,
                json.dumps(actions or [], ensure_ascii=False),
                # Stable, canonical serialization: a stored turn reopens byte-identically.
                json.dumps(blocks, ensure_ascii=False, sort_keys=True, separators=(",", ":")) if blocks else None,
                int(model_cost_cents),
                int(elapsed_ms),
                created_at_utc,
            ),
        )


def recent_messages(
    db: CopilotDatabase, customer_id: str, conversation_id: str, limit: int = 20
) -> list[dict[str, Any]]:
    with db.read_connection() as conn:
        rows = conn.execute(
            """
            SELECT message_id, conversation_id, customer_id, role, content, actions_json, blocks_json,
                   model_cost_cents, elapsed_ms, created_at_utc
            FROM conversations
            WHERE conversation_id = ? AND customer_id = ?
            ORDER BY message_id DESC
            LIMIT ?
            """,
            (conversation_id, customer_id, limit),
        ).fetchall()
    return [with_blocks(dict(r)) for r in reversed(rows)]


def list_conversations(
    db: CopilotDatabase,
    customer_id: str,
    *,
    q: str = "",
    include_archived: bool = False,
    limit: int = 50,
    offset: int = 0,
) -> list[dict[str, Any]]:
    """The account's conversation rail, built in SQL (never every message in Python)."""
    if not 1 <= limit <= HISTORY_MAX_LIMIT or not 0 <= offset <= SQLITE_MAX_INT:
        raise StoreError(422, "Invalid history pagination.")
    with db.read_connection() as conn:
        conn.create_function(
            "recoverable_id", 1, lambda value: bool(CONVERSATION_ID_RE.fullmatch(value)), deterministic=True
        )
        conn.create_function("default_title", 1, conversation_title, deterministic=True)
        conn.create_function("preview", 1, preview_text, deterministic=True)
        conn.create_function("casefold", 1, str.casefold, deterministic=True)
        # instr uses a literal substring rather than interpreting '%' and '_' as LIKE wildcards.
        rows = conn.execute(
            """
            WITH grouped AS (
                SELECT customer_id, conversation_id, MAX(message_id) AS last_id, COUNT(*) AS message_count,
                       MIN(CASE WHEN role = 'user' THEN message_id END) AS first_user_id
                FROM conversations WHERE customer_id = :customer GROUP BY conversation_id
            ), summaries AS (
                SELECT g.*, COALESCE(meta.title, default_title(first.content)) AS title,
                       preview(last.content) AS last_message_preview, last.created_at_utc AS last_message_at_utc,
                       meta.invoice_number, meta.origin_tab, meta.archived_at
                FROM grouped g JOIN conversations last ON last.message_id = g.last_id
                LEFT JOIN conversations first ON first.message_id = g.first_user_id
                LEFT JOIN conversation_meta meta
                  ON meta.customer_id = g.customer_id AND meta.conversation_id = g.conversation_id
                WHERE recoverable_id(g.conversation_id) AND (:include_archived OR meta.archived_at IS NULL)
            )
            SELECT conversation_id, message_count, title, last_message_preview, last_message_at_utc,
                   invoice_number, origin_tab, archived_at,
                   EXISTS (
                       SELECT 1 FROM approval_events i
                       WHERE i.customer_id = s.customer_id
                         AND i.conversation_id = s.conversation_id AND i.event = 'issued'
                         AND NOT EXISTS (
                             SELECT 1 FROM approval_events t
                             WHERE t.approval_id = i.approval_id AND t.event <> 'issued'
                         )
                   ) AS pending_approval
            FROM summaries s
            WHERE (:q = '' OR instr(casefold(title), :q) OR instr(casefold(last_message_preview), :q))
            ORDER BY last_message_at_utc DESC, last_id DESC LIMIT :limit OFFSET :offset
            """,
            {
                "customer": customer_id,
                "include_archived": include_archived,
                "q": q.strip().casefold(),
                "limit": limit,
                "offset": offset,
            },
        ).fetchall()
    return [
        {
            **dict(row),
            "archived": row["archived_at"] is not None,
            "pending_approval": bool(row["pending_approval"]),
            "status": "archived" if row["archived_at"] else "active",
        }
        for row in rows
    ]


def conversation_detail(
    db: CopilotDatabase,
    customer_id: str,
    conversation_id: str,
    *,
    now_utc: str,
    before_message_id: int | None = None,
    limit: int = 50,
    lease_seconds: float = APPROVAL_CLAIM_LEASE_SECONDS,
) -> dict[str, Any]:
    if not 1 <= limit <= HISTORY_MAX_LIMIT or (
        before_message_id is not None and not 1 <= before_message_id <= SQLITE_MAX_INT
    ):
        raise StoreError(422, "Invalid history pagination.")
    key = (customer_id, conversation_id)
    # A single read snapshot keeps draft lifecycle and transcript consistent with one another.
    with db.read_connection() as conn:
        conn.execute("BEGIN")
        before = " AND message_id < ?" if before_message_id is not None else ""
        messages = [
            dict(row)
            for row in conn.execute(
                "SELECT * FROM conversations WHERE customer_id = ? AND conversation_id = ?"
                + before
                + " ORDER BY message_id DESC LIMIT ?",
                (*key, *((before_message_id,) if before else ()), limit + 1),
            )
        ]
        events = conn.execute(
            """
            SELECT approval_id, customer_id, conversation_id, event, payload_json, created_at_utc
            FROM approval_events WHERE customer_id = ? AND conversation_id = ? ORDER BY event_id
            """,
            key,
        ).fetchall()
        attempts = conn.execute(
            """
            SELECT attempt_id, approval_id, customer_id, conversation_id, attempt_no, status,
                   idempotency_key, error, created_at_utc, claimed_at_epoch
            FROM approval_attempts WHERE customer_id = ? AND conversation_id = ? ORDER BY attempt_id
            """,
            key,
        ).fetchall()
        if (
            not messages
            and not events
            and not conn.execute(
                "SELECT 1 FROM conversations WHERE customer_id = ? AND conversation_id = ? LIMIT 1",
                key,
            ).fetchone()
        ):
            raise StoreError(404, "Conversation not found for this customer.")
        meta = conn.execute(
            "SELECT invoice_number, origin_tab, title, archived_at FROM conversation_meta "
            "WHERE customer_id = ? AND conversation_id = ?",
            key,
        ).fetchone()
        title = meta["title"] if meta else None
        if title is None:
            first = conn.execute(
                "SELECT content FROM conversations WHERE customer_id = ? AND conversation_id = ? AND role = 'user' "
                "ORDER BY message_id LIMIT 1",
                key,
            ).fetchone()
            title = conversation_title(first["content"] if first else None)
    archived_at = meta["archived_at"] if meta else None

    issued_by_id: dict[str, sqlite3.Row] = {}
    terminal_by_id: dict[str, sqlite3.Row] = {}
    last_event_by_id: dict[str, sqlite3.Row] = {}
    order: list[str] = []
    for row in events:
        aid = str(row["approval_id"])
        last_event_by_id[aid] = row
        if row["event"] == "issued":
            issued_by_id[aid] = row
            order.append(aid)
        else:
            terminal_by_id[aid] = row
    attempts_by_id: dict[str, list[sqlite3.Row]] = {}
    for a_row in attempts:
        attempts_by_id.setdefault(str(a_row["approval_id"]), []).append(a_row)

    open_drafts: dict[str, Any] = {}
    approvals: list[dict[str, Any]] = []
    projections: list[dict[str, Any]] = []
    for aid in order:
        issued_row = issued_by_id[aid]
        term_row = terminal_by_id.get(aid)
        proj = build_approval_projection(
            issued_row, term_row, attempts_by_id.get(aid, []), now_utc=now_utc, lease_seconds=lease_seconds
        )
        projections.append(proj)
        last_ev = last_event_by_id[aid]
        approvals.append(
            {
                "approval_id": aid,
                "status": last_ev["event"],
                "state": proj["state"],
                "title": proj["title"],
                "cost_cents": proj["cost_cents"],
                "cost_label": proj["cost_label"],
                "summary": proj["summary"],
                "created_at_utc": last_ev["created_at_utc"],
                "last_error": proj["last_error"],
                "attempt_count": proj["attempt_count"],
            }
        )
        if term_row is None:
            raw_payload = json.loads(issued_row["payload_json"])
            open_drafts[aid] = raw_payload if proj["state"] == "open" else proj

    return {
        "customer_id": customer_id,
        "conversation_id": conversation_id,
        "invoice_number": meta["invoice_number"] if meta else None,
        "origin_tab": meta["origin_tab"] if meta else None,
        "title": title,
        "archived_at": archived_at,
        "archived": archived_at is not None,
        "messages": [with_blocks(row) for row in reversed(messages[:limit])],
        "has_more_before": len(messages) > limit,
        "pending_approval": next(reversed(open_drafts.values()), None),
        "approval": projections[-1] if projections else None,
        "approvals": approvals,
    }


def update_conversation_meta(
    db: CopilotDatabase,
    customer_id: str,
    conversation_id: str,
    *,
    now_utc: str,
    title: str | None = None,
    archived: bool | None = None,
) -> dict[str, Any]:
    if title is not None:
        try:
            title = normalize_conversation_title(title)
        except ValueError as err:
            raise StoreError(422, str(err)) from err
    if title is None and archived is None:
        raise StoreError(422, "Provide title, archived, or both.")
    key = (customer_id, conversation_id)
    with db.immediate_transaction() as conn:
        first = conn.execute(
            "SELECT content FROM conversations WHERE customer_id = ? AND conversation_id = ? AND role = 'user' "
            "ORDER BY message_id LIMIT 1",
            key,
        ).fetchone()
        if (
            not first
            and not conn.execute(
                "SELECT 1 FROM conversations WHERE customer_id = ? AND conversation_id = ? LIMIT 1",
                key,
            ).fetchone()
            and not conn.execute(
                "SELECT 1 FROM approval_events WHERE customer_id = ? AND conversation_id = ? LIMIT 1",
                key,
            ).fetchone()
        ):
            raise StoreError(404, "Conversation not found for this customer.")
        row = conn.execute(
            """
            INSERT INTO conversation_meta (customer_id, conversation_id, title, archived_at)
            VALUES (?, ?, ?, ?)
            ON CONFLICT (customer_id, conversation_id) DO UPDATE SET
                title = COALESCE(excluded.title, conversation_meta.title),
                archived_at = CASE WHEN ? THEN COALESCE(conversation_meta.archived_at, excluded.archived_at)
                                   WHEN ? THEN NULL ELSE conversation_meta.archived_at END
            RETURNING title, archived_at
            """,
            (*key, title, now_utc if archived else None, archived is True, archived is False),
        ).fetchone()
        return {
            "title": row["title"] or conversation_title(first["content"] if first else None),
            "archived": row["archived_at"] is not None,
            "archived_at": row["archived_at"],
        }
