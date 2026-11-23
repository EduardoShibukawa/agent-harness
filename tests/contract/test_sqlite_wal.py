"""ARCH-30: one SQLite WAL plumbing (src/sqlite_wal.py), two owners with their own schema and triggers."""

from __future__ import annotations

import sqlite3
from pathlib import Path

from altpay.infrastructure.database import OLTPDatabase
from src.copilot.store.database import CopilotDatabase
from common.sqlite_wal import WalDatabase, archive_sqlite_file, connect_wal

ROOT = Path(__file__).resolve().parent.parent.parent


def test_both_stores_share_the_plumbing_and_keep_their_own_schema() -> None:
    assert issubclass(OLTPDatabase, WalDatabase) and issubclass(CopilotDatabase, WalDatabase)
    for cls in (OLTPDatabase, CopilotDatabase):  # the transaction discipline is not re-implemented
        assert "immediate_transaction" not in cls.__dict__ and "read_connection" not in cls.__dict__
    altpay_db = (ROOT / "altpay/infrastructure/database.py").read_text(encoding="utf-8")
    copilot_db = (ROOT / "src/copilot/store/database.py").read_text(encoding="utf-8")
    for source in (altpay_db, copilot_db):
        assert "PRAGMA journal_mode" not in source and "def immediate_transaction" not in source
    assert "budget_ledger" in altpay_db and "approval_events" not in altpay_db.split("LEGACY_CHAT_TABLES", 1)[0]
    assert "approval_attempts" in copilot_db and "budget_ledger" not in copilot_db
    assert OLTPDatabase.foreign_keys is True and CopilotDatabase.foreign_keys is False


def test_connect_wal_and_archive_keep_the_wal_companions(tmp_path: Path) -> None:
    path = tmp_path / "x" / "state.db"
    conn = connect_wal(path, foreign_keys=True)
    try:
        assert conn.execute("PRAGMA journal_mode").fetchone()[0] == "wal"
        assert conn.execute("PRAGMA foreign_keys").fetchone()[0] == 1
        conn.execute("CREATE TABLE t (v INTEGER)")
        conn.execute("INSERT INTO t VALUES (7)")
    finally:
        conn.close()
    archived = archive_sqlite_file(path)
    assert not path.exists() and archived.name.startswith("state.archived-")
    with sqlite3.connect(archived) as kept:
        assert kept.execute("SELECT v FROM t").fetchone() == (7,)
