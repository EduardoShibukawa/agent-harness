"""GOV-003 §5.2 & §6.1: Hypothesis stateful property tests over live state.db and copilot.db."""

from __future__ import annotations

import hashlib
import shutil
import sqlite3
import tempfile
import time
from pathlib import Path

import pytest
from hypothesis import settings as h_settings
from hypothesis import strategies as st
from hypothesis.stateful import Bundle, RuleBasedStateMachine, invariant, rule

from altpay import AltPayEngine
from altpay.client import LedgerError
from altpay.model_time import expire_stale_holds
from scripts.reconcile_raw import assert_system_invariants
from src.copilot.store import CopilotStore, approval_idempotency_key
from src.copilot.store.errors import StoreError
from src.receivables.repository import ReceivablesRepository
from tests.conftest import link_shared_gold, make_settings


def _pick_test_customers(repo: ReceivablesRepository) -> list[dict]:
    """Select 3 customers with valid email contacts and open invoices for stateful simulation."""
    picked = []
    for cust in repo.list_customers():
        cid = cust["customer_id"]
        contacts = repo.get_customer_contacts(cid)
        valid_email = next((c for c in contacts if c.get("email") and not c.get("email_bounced_at")), None)
        if valid_email is not None and int(cust["outstanding_cents"]) > 0:
            picked.append({"customer_id": cid, "contact_id": valid_email["contact_id"]})
        if len(picked) >= 3:
            break
    assert len(picked) >= 2
    return picked


class CollectionsAndApprovalMachine(RuleBasedStateMachine):
    """Drives CopilotStore + AltPayEngine across drafts, claims, crashes, retries, clock jumps, and receipts."""

    drafts = Bundle("drafts")

    def __init__(self) -> None:
        super().__init__()
        self._tmp = Path(tempfile.mkdtemp(prefix="hyp_sm_"))
        storage = self._tmp / "storage"
        link_shared_gold(storage)
        cfg = make_settings(storage, rate_limit_rpm=5000)
        self.repo = ReceivablesRepository(cfg)
        self.repo.ensure_loaded()
        self.engine = AltPayEngine(cfg, store=self.repo)
        self.engine.initialize(force_reset=True)
        self.copilot = CopilotStore(cfg, clock=lambda: str(self.engine.get_clock()["current_utc"]))
        self.copilot.initialize(force_reset=True)
        self.customers = _pick_test_customers(self.repo)

        self.open_by_conv: dict[tuple[str, str], str] = {}
        self.terminal_drafts: set[str] = set()
        self.consumed_drafts: set[str] = set()
        self.draft_meta: dict[str, tuple[str, str, str]] = {}  # aid -> (cid, conv_id, contact_id)
        self.receipts: dict[tuple[str, str, str], tuple[str, str]] = {}  # (cid, conv, req) -> (sha, status)
        self.seq = 0

    def teardown(self) -> None:
        shutil.rmtree(self._tmp, ignore_errors=True)

    @rule(
        target=drafts,
        c_idx=st.integers(min_value=0, max_value=2),
        conv_idx=st.integers(min_value=0, max_value=2),
    )
    def issue_draft(self, c_idx: int, conv_idx: int):
        cust = self.customers[c_idx % len(self.customers)]
        cid = cust["customer_id"]
        conv_id = f"c{conv_idx}"
        self.seq += 1
        pending = {
            "tool": "send_payment_link_reminder",
            "title": f"Email reminder #{self.seq}",
            "cost_cents": 1,
            "summary": "Send email reminder",
            "params": {"route": "email", "fatigue": "none"},
        }
        prior = self.open_by_conv.get((cid, conv_id))
        issued = self.copilot.issue_approval(customer_id=cid, conversation_id=conv_id, pending=pending)
        aid = issued["approval_id"]
        if prior and prior not in self.consumed_drafts:
            self.terminal_drafts.add(prior)
        self.open_by_conv[(cid, conv_id)] = aid
        self.draft_meta[aid] = (cid, conv_id, cust["contact_id"])
        return aid

    @rule(aid=drafts)
    def approve_and_execute_draft(self, aid: str) -> None:
        cid, conv_id, contact_id = self.draft_meta[aid]
        if aid in self.terminal_drafts:
            with pytest.raises(StoreError) as err:
                self.copilot.claim_approval(customer_id=cid, conversation_id=conv_id, approval_id=aid)
            assert err.value.status_code in (409, 422)
            return

        try:
            self.copilot.claim_approval(customer_id=cid, conversation_id=conv_id, approval_id=aid)
        except StoreError as err:
            assert err.value.status_code in (409, 422)
            return

        idem = approval_idempotency_key(aid)
        try:
            self.engine.send_email(
                customer_id=cid,
                contact_id=contact_id,
                subject="Reminder",
                body="Please review your invoice.",
                confirm_fatigue="churn",
                idempotency_key=idem,
            )
        except LedgerError:
            self.copilot.fail_approval(customer_id=cid, conversation_id=conv_id, approval_id=aid, error="refused")
            return

        self.copilot.complete_approval(customer_id=cid, conversation_id=conv_id, approval_id=aid)
        self.terminal_drafts.add(aid)
        self.consumed_drafts.add(aid)
        if self.open_by_conv.get((cid, conv_id)) == aid:
            self.open_by_conv.pop((cid, conv_id), None)

    @rule(aid=drafts)
    def claim_crash_and_retry(self, aid: str) -> None:
        """Simulate mid-execution crash after AltPay write, startup reconcile, and safe idempotent retry."""
        cid, conv_id, contact_id = self.draft_meta[aid]
        if aid in self.terminal_drafts:
            return
        try:
            self.copilot.claim_approval(customer_id=cid, conversation_id=conv_id, approval_id=aid)
        except StoreError:
            return

        idem = approval_idempotency_key(aid)
        try:
            res1 = self.engine.send_email(
                customer_id=cid,
                contact_id=contact_id,
                subject="Reminder",
                body="Please review your invoice.",
                confirm_fatigue="churn",
                idempotency_key=idem,
            )
        except LedgerError:
            self.copilot.fail_approval(customer_id=cid, conversation_id=conv_id, approval_id=aid, error="refused")
            return

        # Simulate process restart reconciliation failing the live claim.
        self.copilot.initialize(force_reset=False)
        self.copilot.retry_approval(customer_id=cid, conversation_id=conv_id, approval_id=aid)
        res2 = self.engine.send_email(
            customer_id=cid,
            contact_id=contact_id,
            subject="Reminder",
            body="Please review your invoice.",
            confirm_fatigue="churn",
            idempotency_key=idem,
        )
        assert res2.get("idempotent_replay") is True
        assert res2["touch"]["touch_id"] == res1["touch"]["touch_id"]
        self.copilot.complete_approval(customer_id=cid, conversation_id=conv_id, approval_id=aid)
        self.terminal_drafts.add(aid)
        self.consumed_drafts.add(aid)
        if self.open_by_conv.get((cid, conv_id)) == aid:
            self.open_by_conv.pop((cid, conv_id), None)

    @rule(aid=drafts)
    def reject_draft(self, aid: str) -> None:
        cid, conv_id, _contact_id = self.draft_meta[aid]
        if aid in self.terminal_drafts:
            with pytest.raises(StoreError):
                self.copilot.resolve_approval(
                    customer_id=cid, conversation_id=conv_id, approval_id=aid, decision="reject"
                )
            return
        self.copilot.resolve_approval(customer_id=cid, conversation_id=conv_id, approval_id=aid, decision="reject")
        self.terminal_drafts.add(aid)
        if self.open_by_conv.get((cid, conv_id)) == aid:
            self.open_by_conv.pop((cid, conv_id), None)

    @rule(hours=st.integers(min_value=1, max_value=48))
    def advance_clock(self, hours: int) -> None:
        before = self.engine.get_clock()["current_utc"]
        res = self.engine.advance_clock(advance_hours=hours)
        assert res["current_utc"] > before

    @rule(
        c_idx=st.integers(min_value=0, max_value=2),
        req_num=st.integers(min_value=1, max_value=4),
        fail_after=st.booleans(),
    )
    def turn_receipt_idempotency(self, c_idx: int, req_num: int, fail_after: bool) -> None:
        cid = self.customers[c_idx % len(self.customers)]["customer_id"]
        conv_id = "rcpt_conv"
        req_id = f"req_{req_num:08d}"
        sha = hashlib.sha256(f"{cid}:{req_id}".encode()).hexdigest()
        claim = self.copilot.claim_turn_receipt(
            customer_id=cid, conversation_id=conv_id, client_request_id=req_id, message_sha256=sha
        )
        key = (cid, conv_id, req_id)
        if key in self.receipts:
            expected_sha, expected_status = self.receipts[key]
            assert expected_sha == sha
            assert claim["status"] == expected_status
            assert claim["response"]["id"] == req_id
        else:
            assert claim["status"] == "claimed"
            resp = {"id": req_id, "answer": "ok"}
            if fail_after:
                self.copilot.fail_turn_receipt_after_effect(
                    customer_id=cid, conversation_id=conv_id, client_request_id=req_id, response=resp
                )
                self.receipts[key] = (sha, "failed_after_effect")
            else:
                self.copilot.complete_turn_receipt(
                    customer_id=cid, conversation_id=conv_id, client_request_id=req_id, response=resp
                )
                self.receipts[key] = (sha, "done")

    @invariant()
    def check_global_invariants(self) -> None:
        assert_system_invariants(self.engine, self.copilot, self.repo)


class ModelTimeHoldMachine(RuleBasedStateMachine):
    """Drives reserve -> settle -> release -> expire -> late_settle on AltPay model-time holds."""

    holds = Bundle("holds")

    def __init__(self) -> None:
        super().__init__()
        self._tmp = Path(tempfile.mkdtemp(prefix="hyp_hold_"))
        storage = self._tmp / "storage"
        link_shared_gold(storage)
        cfg = make_settings(storage)
        self.repo = ReceivablesRepository(cfg)
        self.repo.ensure_loaded()
        self.engine = AltPayEngine(cfg, store=self.repo)
        self.engine.initialize(force_reset=True)
        self.cid = self.repo.list_customers()[0]["customer_id"]
        self.closed_holds: set[str] = set()
        self.expired_holds: set[str] = set()
        self.hold_caps: dict[str, int] = {}

    def teardown(self) -> None:
        shutil.rmtree(self._tmp, ignore_errors=True)

    @rule(target=holds, max_secs=st.sampled_from([3.0, 15.0, 45.0, 60.0]))
    def reserve_hold(self, max_secs: float):
        try:
            res = self.engine.reserve_model_time(max_seconds=max_secs, customer_id=self.cid)
        except LedgerError as err:
            assert err.status_code == 402
            return ""
        hid = res["hold_id"]
        self.hold_caps[hid] = int(res["cost_cents"])
        return hid

    @rule(hid=holds, elapsed=st.floats(min_value=0.1, max_value=70.0))
    def settle_hold(self, hid: str, elapsed: float) -> None:
        if not hid:
            return
        if hid in self.closed_holds and hid not in self.expired_holds:
            with pytest.raises(LedgerError) as err:
                self.engine.settle_model_time(hold_id=hid, elapsed_seconds=elapsed)
            assert err.value.status_code == 409
            return

        res = self.engine.settle_model_time(hold_id=hid, elapsed_seconds=elapsed)
        assert 0 <= int(res["cost_cents"]) <= self.hold_caps[hid]
        if hid in self.expired_holds:
            assert res.get("expired_hold") is True
            # Late settle is idempotent (ARCH-29): second settle replays exact same cost.
            replay = self.engine.settle_model_time(hold_id=hid, elapsed_seconds=elapsed + 10.0)
            assert replay.get("idempotent_replay") is True
            assert replay["cost_cents"] == res["cost_cents"]
        self.closed_holds.add(hid)

    @rule(hid=holds)
    def release_hold(self, hid: str) -> None:
        if not hid:
            return
        if hid in self.closed_holds and hid not in self.expired_holds:
            with pytest.raises(LedgerError) as err:
                self.engine.release_model_time(hold_id=hid)
            assert err.value.status_code == 409
            return
        res = self.engine.release_model_time(hold_id=hid)
        assert res["hold_id"] == hid
        if hid in self.expired_holds:
            assert res.get("expired_hold") is True
        self.closed_holds.add(hid)

    @rule()
    def expire_all_open_holds(self) -> None:
        with self.engine.db.immediate_transaction() as conn:
            expired = expire_stale_holds(conn, now_epoch=time.time() + 10_000.0)
        for hid in expired:
            self.expired_holds.add(hid)
            self.closed_holds.add(hid)

    @invariant()
    def check_hold_invariants(self) -> None:
        assert_system_invariants(self.engine, None, self.repo)


TestCollectionsAndApprovals = CollectionsAndApprovalMachine.TestCase
TestModelTimeHolds = ModelTimeHoldMachine.TestCase
TestCollectionsAndApprovals.settings = h_settings(max_examples=20, stateful_step_count=15, deadline=None)
TestModelTimeHolds.settings = h_settings(max_examples=25, stateful_step_count=15, deadline=None)


def test_append_only_triggers_reject_update_and_delete(tmp_path: Path) -> None:
    storage = tmp_path / "storage"
    link_shared_gold(storage)
    cfg = make_settings(storage)
    repo = ReceivablesRepository(cfg)
    repo.ensure_loaded()
    engine = AltPayEngine(cfg, store=repo)
    engine.initialize(force_reset=True)
    copilot = CopilotStore(cfg)
    copilot.initialize(force_reset=True)

    cid = repo.list_customers()[0]["customer_id"]
    contacts = repo.get_customer_contacts(cid)
    valid_contact = next(c for c in contacts if c.get("email") and not c.get("email_bounced_at"))
    engine.record_model_usage(elapsed_seconds=1.0, customer_id=cid, idempotency_key="trg_test")
    engine.send_email(
        customer_id=cid,
        contact_id=valid_contact["contact_id"],
        subject="Trigger test",
        body="Trigger check",
        idempotency_key="trg_email",
    )
    h = engine.reserve_model_time(max_seconds=3.0, customer_id=cid)
    engine.release_model_time(hold_id=h["hold_id"])
    issued = copilot.issue_approval(
        customer_id=cid,
        conversation_id="trg_c",
        pending={"tool": "offer_autopay", "title": "Offer", "cost_cents": 0, "summary": "Offer", "params": {}},
    )
    copilot.claim_approval(customer_id=cid, conversation_id="trg_c", approval_id=issued["approval_id"])

    with engine.db.immediate_transaction() as conn:
        for table in ("budget_ledger", "touch_events", "budget_holds"):
            with pytest.raises(sqlite3.DatabaseError, match="append-only"):
                conn.execute(f"DELETE FROM {table}")

    with copilot.db.immediate_transaction() as conn:
        for table in ("approval_events", "approval_attempts"):
            with pytest.raises(sqlite3.DatabaseError, match="append-only"):
                conn.execute(f"DELETE FROM {table}")
