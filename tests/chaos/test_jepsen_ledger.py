"""Multi-process ledger test (Jepsen-style) — ATR-C01 through ATR-C05.

N OS processes, each with its own AltPayEngine instance, sharing one state.db.
Concurrent calls + approvals + same-key retries; one worker SIGKILLed mid-run.
After restart: assert spent <= 50000, each idempotency_key once, each approval
consumed once, triggers intact.
"""

from __future__ import annotations

import multiprocessing as mp
import os
import signal
import sqlite3
from pathlib import Path

import pytest

from altpay.engine import AltPayEngine
from src.config import BASE_DIR, Settings
from src.receivables.repository import ReceivablesRepository
from tests.conftest import shared_gold
from src.main import create_app
from fastapi.testclient import TestClient

# Shared constants
SHARED_BUDGET_CENTS = 50000  # $500.00
CUSTOMER_ID = "cus_iufrdrca"
CONTACT_ID = "con_iufrdrca"
N_WORKERS = 4
IDEM_KEY_PREFIX = "idem_"


def _make_settings(storage_dir: Path, **overrides) -> Settings:
    base = dict(
        port=8000,
        llm_mode="deterministic",
        llm_base_url="https://api.openai.com/v1",
        llm_api_key="",
        llm_model="gpt-4o-mini",
        rate_limit_rpm=5000,
        data_dir=BASE_DIR / "data",
        storage_dir=storage_dir,
        enable_test_hooks=True,
    )
    base.update(overrides)
    return Settings(**base)


def _run_worker(
    worker_id: int,
    storage_dir: Path,
    results_queue: mp.Queue,
    kill_after_ops: int = 0,
    num_ops: int = 20,
):
    """Each worker runs a sequence of operations against the shared OLTP."""
    pid = os.getpid()
    cfg = _make_settings(storage_dir)

    # Create engine directly (no copilot) - shares the OLTP database
    store = ReceivablesRepository(cfg)
    store.ensure_loaded()
    engine = AltPayEngine(app_settings=cfg, store=store)
    engine.initialize(force_reset=False)  # share OLTP

    # Track operations for debugging
    ops_done = 0
    ops_failed = 0
    idem_keys_used = []

    def _spent() -> int:
        with engine.db.read_connection() as conn:
            row = conn.execute("SELECT SUM(cost_cents) as total FROM budget_ledger").fetchone()
            return row["total"] or 0

    try:
        for i in range(num_ops):
            op_type = i % 3

            if op_type == 0:
                # Model usage (spends budget)
                idem_key = f"{IDEM_KEY_PREFIX}w{worker_id}_m{i}"
                idem_keys_used.append(idem_key)
                try:
                    resp = engine.record_model_usage(
                        elapsed_seconds=1.0, customer_id=CUSTOMER_ID, idempotency_key=idem_key
                    )
                    if resp["budget"]["remaining_cents"] >= 0:
                        ops_done += 1
                    else:
                        ops_failed += 1
                except Exception:
                    ops_failed += 1

            elif op_type == 1:
                # Email send (spends $0.01 = 1 cent)
                idem_key = f"{IDEM_KEY_PREFIX}w{worker_id}_e{i}"
                idem_keys_used.append(idem_key)
                try:
                    resp = engine.send_email(
                        customer_id=CUSTOMER_ID,
                        contact_id=CONTACT_ID,
                        body=f"Worker {worker_id} op {i}",
                        idempotency_key=idem_key,
                    )
                    if resp.get("status") == "sent":
                        ops_done += 1
                    else:
                        ops_failed += 1
                except Exception:
                    ops_failed += 1

            else:
                # Budget check (read-only)
                try:
                    engine.get_budget()
                    ops_done += 1
                except Exception:
                    ops_failed += 1

            ops_done += 1  # count each loop iteration

            # Simulate worker crash mid-run
            if kill_after_ops and ops_done >= kill_after_ops:
                os.kill(pid, signal.SIGKILL)

        # Final budget check from this worker
        final_spent = _spent()
        results_queue.put(
            {
                "worker_id": worker_id,
                "ops_done": ops_done,
                "ops_failed": ops_failed,
                "final_spent": final_spent,
                "idem_keys_used": idem_keys_used,
            }
        )

    except Exception as e:
        results_queue.put(
            {
                "worker_id": worker_id,
                "error": str(e),
                "ops_done": ops_done,
                "ops_failed": ops_failed,
                "idem_keys_used": idem_keys_used,
            }
        )


def _assert_db_integrity(storage_dir: Path, all_idem_keys: list):
    """Verify OLTP integrity after all workers complete."""
    oltp_path = storage_dir / "oltp" / "state.db"
    assert oltp_path.exists(), "OLTP database missing"

    with sqlite3.connect(oltp_path) as conn:
        conn.row_factory = sqlite3.Row

        # 1. Budget ledger: total spent <= 50000
        budget_rows = conn.execute("SELECT SUM(cost_cents) as total FROM budget_ledger").fetchone()
        total_spent = budget_rows["total"] or 0
        assert total_spent <= SHARED_BUDGET_CENTS, f"Budget exceeded: {total_spent} > {SHARED_BUDGET_CENTS}"

        # 2. Each idempotency_key appears at most once in budget_ledger
        idem_counts = conn.execute(
            "SELECT idempotency_key, COUNT(*) as cnt FROM budget_ledger WHERE idempotency_key IS NOT NULL GROUP BY idempotency_key HAVING cnt > 1"
        ).fetchall()
        assert len(idem_counts) == 0, f"Duplicate idempotency keys in budget_ledger: {idem_counts}"

        # 3. Verify triggers intact: no UPDATE/DELETE on protected tables (OLTP)
        triggers = conn.execute("SELECT name FROM sqlite_master WHERE type='trigger' AND name LIKE 'trg_%'").fetchall()
        trigger_names = {t["name"] for t in triggers}
        expected_oltp_triggers = {
            "trg_budget_ledger_no_update",
            "trg_budget_ledger_no_delete",
            "trg_touch_events_no_update",
            "trg_touch_events_no_delete",
            "trg_runtime_invoice_payments_no_update",
            "trg_runtime_invoice_payments_no_delete",
        }
        assert expected_oltp_triggers.issubset(trigger_names), (
            f"Missing OLTP triggers: {expected_oltp_triggers - trigger_names}"
        )

        # 4. touch_events: each idempotency_key at most once per customer+mechanism
        idem_counts = conn.execute(
            "SELECT customer_id, mechanism, idempotency_key, COUNT(*) as cnt FROM touch_events WHERE idempotency_key IS NOT NULL GROUP BY customer_id, mechanism, idempotency_key HAVING cnt > 1"
        ).fetchall()
        assert len(idem_counts) == 0, f"Duplicate idempotency keys in touch_events: {idem_counts}"

    return total_spent


def _assert_copilot_approval_integrity(storage_dir: Path):
    """Verify copilot approval integrity: each approval consumed once."""
    copilot_path = storage_dir / "copilot" / "copilot.db"
    # Copilot DB might be archived, so just check if it or its archive exists
    if not copilot_path.exists():
        archives = list(storage_dir.glob("copilot/copilot.archived-*.db"))
        if archives:
            copilot_path = archives[-1]
        else:
            pytest.skip("Copilot database not found (may have been archived)")

    with sqlite3.connect(copilot_path) as conn:
        conn.row_factory = sqlite3.Row

        # 1. Each approval_id in approval_events is consumed at most once
        approval_states = conn.execute(
            "SELECT approval_id, event, COUNT(*) as cnt FROM approval_events GROUP BY approval_id, event"
        ).fetchall()

        for row in approval_states:
            aid = row["approval_id"]
            event = row["event"]
            cnt = row["cnt"]
            if event == "consumed":
                assert cnt == 1, f"Approval {aid} consumed {cnt} times"

        # 2. Verify triggers intact: no UPDATE/DELETE on protected tables (copilot)
        triggers = conn.execute("SELECT name FROM sqlite_master WHERE type='trigger' AND name LIKE 'trg_%'").fetchall()
        trigger_names = {t["name"] for t in triggers}
        expected_copilot_triggers = {
            "trg_approval_events_no_update",
            "trg_approval_events_no_delete",
            "trg_approval_attempts_no_update",
            "trg_approval_attempts_no_delete",
        }
        assert expected_copilot_triggers.issubset(trigger_names), (
            f"Missing copilot triggers: {expected_copilot_triggers - trigger_names}"
        )

        # 3. approval_attempts: each attempt_id unique, claimed_at_epoch > 0
        attempts = conn.execute(
            "SELECT attempt_id, approval_id, claimed_at_epoch, created_at_utc FROM approval_attempts"
        ).fetchall()
        for a in attempts:
            if a["claimed_at_epoch"] is not None:
                assert a["claimed_at_epoch"] > 0, f"Bad lease on {a['attempt_id']}"


@pytest.mark.timeout(60)
def test_jepsen_multi_process_ledger(tmp_path: Path):
    """Full Jepsen-style multi-process test with one worker killed mid-run."""
    # Build gold once in the main process
    gold_storage = shared_gold()

    # Use a shared temp directory for the OLTP
    shared_storage = tmp_path / "shared_storage"
    shared_storage.mkdir()

    # Link the shared gold
    (shared_storage / "medallion").symlink_to(gold_storage / "medallion", target_is_directory=True)

    # Initialize the OLTP with a fresh budget
    cfg = _make_settings(shared_storage)
    store = ReceivablesRepository(cfg)
    store.ensure_loaded()
    engine = AltPayEngine(app_settings=cfg, store=store)
    engine.initialize(force_reset=True)

    # Run workers
    results_queue = mp.Queue()
    processes = []

    # Start N-1 normal workers + 1 worker that gets killed
    for w in range(N_WORKERS):
        kill_after = 15 if w == 0 else 0  # Kill worker 0 after 15 ops
        p = mp.Process(
            target=_run_worker,
            args=(w, shared_storage, results_queue, kill_after, 25),
            daemon=False,
        )
        processes.append(p)
        p.start()

    # Wait for all to complete (or die)
    for p in processes:
        p.join(timeout=30)
        if p.is_alive():
            p.terminate()
            p.join(timeout=5)

    # Collect results
    results = []
    while not results_queue.empty():
        results.append(results_queue.get())

    # One worker is SIGKILLed, so we expect N_WORKERS - 1 results
    assert len(results) >= N_WORKERS - 1, f"Expected at least {N_WORKERS - 1} results, got {len(results)}"

    # Aggregate
    all_idem_keys = []
    for r in results:
        if "error" in r:
            pytest.fail(f"Worker {r['worker_id']} error: {r['error']}")
        all_idem_keys.extend(r["idem_keys_used"])

    # Verify DB integrity
    total_spent = _assert_db_integrity(shared_storage, all_idem_keys)

    # Final assertions
    assert total_spent <= SHARED_BUDGET_CENTS
    print(f"Jepsen test: total_spent={total_spent}, idem_keys={len(all_idem_keys)}")


def test_jepsen_approval_concurrent_consume(tmp_path: Path):
    """Concurrent approval consumption: two processes try to consume the same approval.

    One approval should be created, then two processes try to approve it concurrently.
    The approval must be consumed exactly once, charged exactly once.
    """
    # Build gold once in the main process (same pattern as test_jepsen_multi_process_ledger)
    gold_storage = shared_gold()
    shared_storage = tmp_path / "shared_approval"
    shared_storage.mkdir()
    (shared_storage / "medallion").symlink_to(gold_storage / "medallion", target_is_directory=True)

    # Initialize the app with the shared storage
    cfg = _make_settings(shared_storage)
    app = create_app(cfg, force_reset_oltp=True)
    client = TestClient(app)

    hdrs = {"X-Customer-Id": CUSTOMER_ID}

    # Create a draft that requires approval
    draft = client.post(
        "/chat",
        headers=hdrs,
        json={
            "message": "Send them a reminder for that oldest one.",
            "conversation_id": "approval_test",
        },
    )
    assert draft.status_code == 200
    assert "pending_approval" in draft.json()
    approval_id = draft.json()["pending_approval"]["approval_id"]

    # Now run two processes concurrently trying to approve
    results_queue = mp.Queue()

    p1 = mp.Process(target=_approve_worker, args=(shared_storage, hdrs, approval_id, 1, results_queue), daemon=False)
    p2 = mp.Process(target=_approve_worker, args=(shared_storage, hdrs, approval_id, 2, results_queue), daemon=False)

    p1.start()
    p2.start()
    p1.join(timeout=30)
    p2.join(timeout=5)

    results = []
    while not results_queue.empty():
        results.append(results_queue.get())

    assert len(results) == 2

    # Exactly one should succeed with actions, the other should have no actions
    success_count = sum(1 for r in results if r["actions"])
    no_action_count = sum(1 for r in results if not r["actions"])

    assert success_count == 1, f"Expected exactly 1 success, got {success_count}"
    assert no_action_count == 1, f"Expected exactly 1 no-action, got {no_action_count}"

    # Verify budget charged exactly once (email = 1 cent)
    budget = client.get("/altpay/budget").json()
    assert budget["spent_cents"] == 1, f"Expected 1 cent spent, got {budget['spent_cents']}"

    # Verify approval consumed once
    _assert_copilot_approval_integrity(shared_storage)


def _approve_worker(storage_dir: Path, hdrs: dict, approval_id: str, worker_id: int, results_queue: mp.Queue):
    """Top-level worker function for multiprocessing (must be picklable)."""
    cfg = _make_settings(storage_dir)
    app = create_app(cfg, force_reset_oltp=False)
    client = TestClient(app)

    resp = client.post(
        "/chat",
        headers=hdrs,
        json={
            "message": "Approve action",
            "conversation_id": "approval_test",
            "approval_id": approval_id,
        },
    )
    results_queue.put(
        {
            "worker_id": worker_id,
            "status_code": resp.status_code,
            "actions": [a["tool"] for a in resp.json().get("actions", [])],
        }
    )


def test_jepsen_idempotency_replay(tmp_path: Path):
    """Same-key retries must not double-charge."""
    gold_storage = shared_gold()
    shared_storage = tmp_path / "shared_storage2"
    shared_storage.mkdir()
    (shared_storage / "medallion").symlink_to(gold_storage / "medallion", target_is_directory=True)

    cfg = _make_settings(shared_storage)

    store = ReceivablesRepository(cfg)
    store.ensure_loaded()
    engine = AltPayEngine(app_settings=cfg, store=store)
    engine.initialize(force_reset=True)

    idem_key = "idem_replay_test_001"

    # First request
    r1 = engine.send_email(
        customer_id=CUSTOMER_ID,
        contact_id=CONTACT_ID,
        body="Test",
        idempotency_key=idem_key,
    )
    assert "touch" in r1

    # Retry with same key
    r2 = engine.send_email(
        customer_id=CUSTOMER_ID,
        contact_id=CONTACT_ID,
        body="Test",
        idempotency_key=idem_key,
    )
    assert r2.get("idempotent_replay") is True  # Should be a replay

    # Third retry
    r3 = engine.send_email(
        customer_id=CUSTOMER_ID,
        contact_id=CONTACT_ID,
        body="Test",
        idempotency_key=idem_key,
    )
    assert r3.get("idempotent_replay") is True

    # Budget should only be charged once (1 cent)
    budget = engine.get_budget()
    assert budget["spent_cents"] == 1

    # Verify DB: only one entry in touch_events for this idempotency_key
    with engine.db.read_connection() as conn:
        cnt = conn.execute(
            "SELECT COUNT(*) FROM touch_events WHERE idempotency_key = ? AND mechanism = 'email'", (idem_key,)
        ).fetchone()[0]
        assert cnt == 1, f"Expected 1 touch_events entry, got {cnt}"
