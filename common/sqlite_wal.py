"""SQLite WAL plumbing shared by AltPay's `state.db` and the copilot's `copilot.db` (ARCH-30).

Only the mechanics live here: the connection pragmas, `BEGIN IMMEDIATE` write serialization, the gold
export fingerprint and the archive-aside of a file built for another export. Each context keeps its own
schema, triggers, migrations and archive rule (`altpay/infrastructure/database.py`,
`src/copilot/store/database.py`)."""

from __future__ import annotations

import json
import sqlite3
import threading
import uuid
from contextlib import contextmanager
from datetime import datetime, timezone
from pathlib import Path
from typing import Iterator


def connect_wal(path: Path, *, foreign_keys: bool = False) -> sqlite3.Connection:
    """One autocommit connection with the shared pragmas (WAL, NORMAL sync, 5 s busy timeout)."""
    path.parent.mkdir(parents=True, exist_ok=True)
    conn = sqlite3.connect(str(path), timeout=30.0, isolation_level=None, check_same_thread=False)
    conn.row_factory = sqlite3.Row
    conn.execute("PRAGMA journal_mode = WAL;")
    conn.execute("PRAGMA synchronous = NORMAL;")
    conn.execute("PRAGMA busy_timeout = 5000;")
    if foreign_keys:
        conn.execute("PRAGMA foreign_keys = ON;")
    return conn


def gold_fingerprint(medallion_dir: Path) -> str:
    """as_of + the export's content hash, both written by the pipeline to gold/meta.json."""
    meta = json.loads((medallion_dir / "gold" / "meta.json").read_text(encoding="utf-8"))
    return f"{str(meta['as_of'])[:10]}|{meta.get('source_fingerprint') or ''}"


def free_archive_path(path: Path) -> Path:
    """A unique archive name (UTC to the microsecond + a random suffix); never an existing file."""
    while True:
        stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
        archived = path.with_name(f"{path.stem}.archived-{stamp}-{uuid.uuid4().hex[:6]}{path.suffix}")
        if not any(Path(f"{archived}{suffix}").exists() for suffix in ("", "-wal", "-shm")):
            return archived


def archive_sqlite_file(path: Path) -> Path:
    """Rename a SQLite file and its WAL companions aside (after a checkpoint); returns the new path."""
    conn = sqlite3.connect(str(path))
    try:
        conn.execute("PRAGMA wal_checkpoint(TRUNCATE);")
    finally:
        conn.close()
    archived = free_archive_path(path)
    for suffix in ("", "-wal", "-shm"):
        src = Path(f"{path}{suffix}")
        if src.exists():
            src.rename(Path(f"{archived}{suffix}"))
    return archived


class WalDatabase:
    """Thread-safe connection manager: reads on fresh connections, writes in one BEGIN IMMEDIATE each.

    A subclass provides `path` and `ensure_initialized` (its schema); every connection goes through
    `ensure_initialized` first."""

    foreign_keys = False

    def __init__(self) -> None:
        self._write_lock = threading.RLock()
        self._initialized = False
        self.archived_path: Path | None = None

    @property
    def path(self) -> Path:
        raise NotImplementedError

    def ensure_initialized(self, force_reset: bool = False) -> None:
        raise NotImplementedError

    def _connect(self) -> sqlite3.Connection:
        return connect_wal(self.path, foreign_keys=self.foreign_keys)

    @contextmanager
    def read_connection(self) -> Iterator[sqlite3.Connection]:
        self.ensure_initialized()
        conn = self._connect()
        try:
            yield conn
        finally:
            conn.close()

    @contextmanager
    def immediate_transaction(self) -> Iterator[sqlite3.Connection]:
        """Execute inside a serialized BEGIN IMMEDIATE transaction (DDIA Ch. 7)."""
        self.ensure_initialized()
        with self._write_lock:
            conn = self._connect()
            try:
                conn.execute("BEGIN IMMEDIATE;")
                yield conn
                conn.execute("COMMIT;")
            except Exception:
                try:
                    conn.execute("ROLLBACK;")
                except sqlite3.Error:
                    pass
                raise
            finally:
                conn.close()
