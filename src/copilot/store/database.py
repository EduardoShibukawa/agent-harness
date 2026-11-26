"""The copilot's own SQLite WAL file (ARCH-10): conversations, the HITL approval ledger, turn receipts.

AltPay keeps mechanisms, budget, holds, clock and simulator in `.storage/oltp/state.db`; everything the
chat product needs to remember lives here, in `.storage/copilot/copilot.db`. Same discipline as AltPay:
BEGIN IMMEDIATE writes, an append-only `approval_events` ledger enforced by triggers, and the file is
archived (never overwritten) when the gold export it was built for changes.
"""

from __future__ import annotations

import logging
from pathlib import Path
from typing import Protocol

from common.sqlite_wal import WalDatabase, archive_sqlite_file, gold_fingerprint

_logger = logging.getLogger("copilot.store")


class CopilotStoreSettings(Protocol):
    @property
    def medallion_dir(self) -> Path: ...

    @property
    def copilot_dir(self) -> Path: ...

    @property
    def copilot_db_path(self) -> Path: ...


SCHEMA_SQL = """
-- Which gold export this file belongs to: a different export archives the file at startup.
CREATE TABLE IF NOT EXISTS state_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS conversations (
    message_id INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation_id TEXT NOT NULL,
    customer_id TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
    content TEXT NOT NULL,
    actions_json TEXT,
    -- The validated blocks/1 turn document (src/blocks.py); NULL for a legacy turn, projected on read.
    blocks_json TEXT,
    model_cost_cents INTEGER NOT NULL DEFAULT 0 CHECK (model_cost_cents >= 0),
    elapsed_ms INTEGER NOT NULL DEFAULT 0 CHECK (elapsed_ms >= 0),
    created_at_utc TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_conv_id ON conversations(conversation_id, customer_id, message_id);
CREATE INDEX IF NOT EXISTS idx_conv_customer ON conversations(customer_id, conversation_id, message_id);

CREATE TABLE IF NOT EXISTS conversation_meta (
    customer_id TEXT NOT NULL,
    conversation_id TEXT NOT NULL,
    invoice_number TEXT,
    origin_tab TEXT,
    title TEXT,
    archived_at TEXT,
    PRIMARY KEY (customer_id, conversation_id)
);

-- Append-only HITL approval ledger (ADR-003). Only the agent issues drafts; an approval executes
-- only if the server issued it for this customer + conversation and no terminal event exists yet.
CREATE TABLE IF NOT EXISTS approval_events (
    event_id INTEGER PRIMARY KEY AUTOINCREMENT,
    approval_id TEXT NOT NULL,
    customer_id TEXT NOT NULL,
    conversation_id TEXT NOT NULL,
    event TEXT NOT NULL CHECK (event IN ('issued', 'consumed', 'rejected', 'superseded')),
    payload_json TEXT,
    created_at_utc TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_approval_conv ON approval_events(customer_id, conversation_id, event_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_approval_issued ON approval_events(approval_id) WHERE event = 'issued';
CREATE UNIQUE INDEX IF NOT EXISTS idx_approval_terminal ON approval_events(approval_id) WHERE event <> 'issued';

-- Append-only execution attempt ledger for HITL approvals (claimed -> succeeded | failed). A claim
-- has a bounded lease (APPROVAL_CLAIM_LEASE_SECONDS, wall or virtual clock): a crashed claim reconciles
-- to 'failed' and the draft can be retried under the same idempotency key (apr_<approval_id>).
CREATE TABLE IF NOT EXISTS approval_attempts (
    attempt_id INTEGER PRIMARY KEY AUTOINCREMENT,
    approval_id TEXT NOT NULL,
    customer_id TEXT NOT NULL,
    conversation_id TEXT NOT NULL,
    attempt_no INTEGER NOT NULL DEFAULT 1,
    status TEXT NOT NULL CHECK (status IN ('claimed', 'succeeded', 'failed')),
    idempotency_key TEXT NOT NULL,
    error TEXT,
    created_at_utc TEXT NOT NULL,
    claimed_at_epoch REAL
);
CREATE INDEX IF NOT EXISTS idx_approval_attempts_conv ON approval_attempts(customer_id, conversation_id, approval_id, attempt_id);
CREATE INDEX IF NOT EXISTS idx_approval_attempts_aid ON approval_attempts(approval_id, attempt_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_approval_attempt_claimed ON approval_attempts(approval_id, attempt_no) WHERE status = 'claimed';
CREATE UNIQUE INDEX IF NOT EXISTS idx_approval_attempt_terminal ON approval_attempts(approval_id, attempt_no) WHERE status IN ('succeeded', 'failed');
CREATE UNIQUE INDEX IF NOT EXISTS idx_approval_attempt_succeeded ON approval_attempts(approval_id) WHERE status = 'succeeded';

-- Chat turn receipts (ARCH-21): one row per (customer, conversation, client_request_id), claimed in
-- BEGIN IMMEDIATE before any model call or side effect: 'in_progress' -> 'done' (stored response), or
-- 'failed_after_effect' (ARCH-26: the turn failed after something ran; the stored response says what).
-- A mutable projection, not a ledger. A crashed turn's claim expires after a wall-clock lease.
CREATE TABLE IF NOT EXISTS chat_turn_receipts (
    customer_id TEXT NOT NULL,
    conversation_id TEXT NOT NULL,
    client_request_id TEXT NOT NULL,
    message_sha256 TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('in_progress', 'done', 'failed_after_effect')),
    response_json TEXT,
    claimed_at_epoch REAL NOT NULL,
    completed_at_epoch REAL,
    PRIMARY KEY (customer_id, conversation_id, client_request_id)
);

CREATE TRIGGER IF NOT EXISTS trg_approval_events_no_update BEFORE UPDATE ON approval_events
BEGIN SELECT RAISE(ABORT, 'approval_events is append-only'); END;
CREATE TRIGGER IF NOT EXISTS trg_approval_events_no_delete BEFORE DELETE ON approval_events
BEGIN SELECT RAISE(ABORT, 'approval_events is append-only'); END;
CREATE TRIGGER IF NOT EXISTS trg_approval_attempts_no_update BEFORE UPDATE ON approval_attempts
BEGIN SELECT RAISE(ABORT, 'approval_attempts is append-only'); END;
CREATE TRIGGER IF NOT EXISTS trg_approval_attempts_no_delete BEFORE DELETE ON approval_attempts
BEGIN SELECT RAISE(ABORT, 'approval_attempts is append-only'); END;
"""

# Columns added after a copilot.db was created (CREATE TABLE IF NOT EXISTS keeps old tables).
_ADDED_COLUMNS = (
    ("conversations", "blocks_json", "TEXT"),
    ("conversation_meta", "title", "TEXT"),
    ("conversation_meta", "archived_at", "TEXT"),
)

TABLES = (
    "conversations",
    "conversation_meta",
    "approval_events",
    "approval_attempts",
    "chat_turn_receipts",
    "state_meta",
)


class CopilotDatabase(WalDatabase):
    """The copilot's copilot.db (BEGIN IMMEDIATE writes, shared WAL plumbing in src/sqlite_wal.py)."""

    def __init__(self, settings: CopilotStoreSettings) -> None:
        super().__init__()
        self._settings = settings

    @property
    def path(self) -> Path:
        return self._settings.copilot_db_path

    def _archive_if_gold_changed(self, current: str) -> None:
        if not self.path.exists():
            return
        conn = self._connect()
        try:
            tables = {r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type = 'table'").fetchall()}
            row = (
                conn.execute("SELECT value FROM state_meta WHERE key = 'gold_fingerprint'").fetchone()
                if "state_meta" in tables
                else None
            )
        finally:
            conn.close()
        if bool(tables) and (row is None or row[0] != current):
            self.archived_path = archive_sqlite_file(self.path)
            _logger.warning("Copilot state was built for another gold export; archived it to %s.", self.archived_path)

    def ensure_initialized(self, force_reset: bool = False) -> None:
        if self._initialized and not force_reset:
            return
        with self._write_lock:
            if self._initialized and not force_reset:
                return
            current = gold_fingerprint(self._settings.medallion_dir)
            if not force_reset:
                self._archive_if_gold_changed(current)
            conn = self._connect()
            try:
                if force_reset:
                    for table in TABLES:
                        conn.execute(f"DROP TABLE IF EXISTS {table};")
                conn.executescript(SCHEMA_SQL)
                for table, column, ddl in _ADDED_COLUMNS:
                    if column not in {r[1] for r in conn.execute(f"PRAGMA table_info({table})").fetchall()}:
                        conn.execute(f"ALTER TABLE {table} ADD COLUMN {column} {ddl}")
                conn.execute(
                    "INSERT INTO state_meta (key, value) VALUES ('gold_fingerprint', ?) "
                    "ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    (current,),
                )
                self._initialized = True
            finally:
                conn.close()
