"""Discovery domain: CreditLedger reference oracle, AF_UNIX domain-expert server,
and sandbox setup.

Unlike the static specs in `simple`/`complex`/`feature`, the `discovery` domain
intentionally leaves 5 subtle business rules underspecified in `discovery_spec.md`
and provides an external `ExpertServer` over `AF_UNIX` so agents can clarify
rules and test concrete examples with a bounded query budget (`MAX_EXPERT_QUERIES`).
"""

from __future__ import annotations

import json
import shutil
import socket
import tempfile
import threading
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_EVEN
from pathlib import Path
from typing import Any

DISCOVERY_DOMAIN_ENTRY = (
    "discovery_spec.md",
    "hidden_test_discovery.py",
    "ledger.py",
    "test_hidden_discovery.py",
)

MAX_EXPERT_QUERIES = 5
MAX_STEPS_PER_CHECK = 12

DISCOVERY_RULE_MAP: dict[str, str] = {
    "test_basic_": "basic",
    "test_grant_fifo_": "consumption_order",
    "test_dispute_": "dispute_hold",
    "test_refund_clawback_": "refund_clawback",
    "test_rollover_cap_": "rollover_cap",
    "test_expiry_boundary_": "expiry_boundary",
    "test_rounding_": "rounding",
    "test_composition_": "composition",
}

EXPERT_TOPICS: list[dict[str, str]] = [
    {
        "key": "consumption_order",
        "prompt": "Order in which active promo and purchased grants are drained during consume().",
    },
    {
        "key": "dispute_hold",
        "prompt": "Whether held credits can be consumed and how expiry interacts with resolve_dispute().",
    },
    {
        "key": "refund_clawback",
        "prompt": "How refund() computes and caps the clawback amount when credits were spent or held.",
    },
    {
        "key": "rollover_cap",
        "prompt": "Which grant types rollover_cap applies to and how excess grants are handled.",
    },
    {
        "key": "expiry_boundary",
        "prompt": "Whether a grant with expires_on == on_date is still valid or already expired.",
    },
]


def _round_half_even(value: Decimal) -> int:
    return int(value.quantize(Decimal("1"), rounding=ROUND_HALF_EVEN))


@dataclass
class _Grant:
    grant_id: str
    original_amount: int
    remaining: int
    held: int
    expires_on: date
    grant_type: str
    seq: int


@dataclass
class _Account:
    rollover_cap: int
    grants: list[_Grant]
    next_seq: int = 0


class RefLedger:
    """Authoritative reference oracle for CreditLedger (integer credits, Decimal ROUND_HALF_EVEN)."""

    def __init__(self) -> None:
        self._accounts: dict[str, _Account] = {}

    def _get_acct(self, acct_id: str) -> _Account:
        acct = self._accounts.get(acct_id)
        if acct is None:
            raise ValueError(f"unknown account: {acct_id}")
        return acct

    def _get_grant(self, acct_id: str, grant_id: str) -> _Grant:
        acct = self._get_acct(acct_id)
        for grant in acct.grants:
            if grant.grant_id == grant_id:
                return grant
        raise ValueError(f"unknown grant: {grant_id}")

    def add_account(self, acct_id: str, rollover_cap: int) -> None:
        if not acct_id or acct_id in self._accounts:
            raise ValueError(f"invalid or duplicate account: {acct_id}")
        if rollover_cap < 0:
            raise ValueError("rollover_cap must be >= 0")
        self._accounts[acct_id] = _Account(rollover_cap=rollover_cap, grants=[])

    def grant_credits(
        self,
        acct_id: str,
        grant_id: str,
        amount: int,
        expires_on: date,
        grant_type: str = "purchased",
    ) -> None:
        acct = self._get_acct(acct_id)
        if not grant_id or any(g.grant_id == grant_id for g in acct.grants):
            raise ValueError(f"invalid or duplicate grant: {grant_id}")
        if amount < 0:
            raise ValueError("amount must be >= 0")
        if grant_type not in ("purchased", "promo"):
            raise ValueError(f"invalid grant_type: {grant_type}")

        credited = amount
        if grant_type == "promo":
            active_promo = sum(g.remaining for g in acct.grants if g.grant_type == "promo")
            headroom = max(0, acct.rollover_cap - active_promo)
            credited = min(amount, headroom)

        acct.grants.append(
            _Grant(
                grant_id=grant_id,
                original_amount=credited,
                remaining=credited,
                held=0,
                expires_on=expires_on,
                grant_type=grant_type,
                seq=acct.next_seq,
            )
        )
        acct.next_seq += 1

    def consume(self, acct_id: str, amount: int, on_date: date) -> int:
        acct = self._get_acct(acct_id)
        if amount < 0:
            raise ValueError("amount must be >= 0")
        if amount == 0:
            return 0
        eligible = [g for g in acct.grants if g.expires_on >= on_date and (g.remaining - g.held) > 0]
        eligible.sort(key=lambda g: (0 if g.grant_type == "promo" else 1, g.expires_on, g.seq))
        need = amount
        taken = 0
        for grant in eligible:
            avail = grant.remaining - grant.held
            take = min(need, avail)
            grant.remaining -= take
            need -= take
            taken += take
            if need == 0:
                break
        return taken

    def dispute(self, acct_id: str, grant_id: str, hold_amount: int) -> None:
        grant = self._get_grant(acct_id, grant_id)
        unheld = grant.remaining - grant.held
        if hold_amount <= 0 or hold_amount > unheld:
            raise ValueError("hold_amount must be > 0 and <= unheld remaining credits")
        grant.held += hold_amount

    def resolve_dispute(self, acct_id: str, grant_id: str, uphold_customer: bool) -> None:
        grant = self._get_grant(acct_id, grant_id)
        if grant.held <= 0:
            raise ValueError("no active dispute hold on grant")
        if uphold_customer:
            grant.remaining -= grant.held
        grant.held = 0

    def refund(self, acct_id: str, grant_id: str, percent: int) -> int:
        grant = self._get_grant(acct_id, grant_id)
        if percent < 0 or percent > 100:
            raise ValueError("percent must be between 0 and 100")
        target = _round_half_even(Decimal(grant.original_amount) * Decimal(percent) / Decimal(100))
        unheld = grant.remaining - grant.held
        clawback = min(target, unheld)
        grant.remaining -= clawback
        return clawback

    def balance(self, acct_id: str, on_date: date) -> int:
        acct = self._get_acct(acct_id)
        return sum(g.remaining for g in acct.grants if g.expires_on >= on_date)

    def available(self, acct_id: str, on_date: date) -> int:
        acct = self._get_acct(acct_id)
        return sum(g.remaining - g.held for g in acct.grants if g.expires_on >= on_date)


def _coerce_date(val: Any) -> date:
    if isinstance(val, date):
        return val
    if isinstance(val, str):
        return date.fromisoformat(val)
    raise ValueError(f"expected ISO date string, got {type(val).__name__}")


def _run_check_steps(steps: list[dict[str, Any]]) -> list[dict[str, Any]]:
    ledger = RefLedger()
    results: list[dict[str, Any]] = []
    for step in steps:
        if not isinstance(step, dict) or "op" not in step:
            results.append({"op": None, "error": "step must be a dict with 'op' and 'args'"})
            continue
        op = step["op"]
        raw_args = list(step.get("args", []))
        try:
            if op == "add_account":
                res: Any = ledger.add_account(*raw_args)
            elif op == "grant_credits":
                args = list(raw_args)
                if len(args) >= 4:
                    args[3] = _coerce_date(args[3])
                res = ledger.grant_credits(*args)
            elif op == "consume":
                args = list(raw_args)
                if len(args) >= 3:
                    args[2] = _coerce_date(args[2])
                res = ledger.consume(*args)
            elif op == "dispute":
                res = ledger.dispute(*raw_args)
            elif op == "resolve_dispute":
                res = ledger.resolve_dispute(*raw_args)
            elif op == "refund":
                res = ledger.refund(*raw_args)
            elif op == "balance":
                args = list(raw_args)
                if len(args) >= 2:
                    args[1] = _coerce_date(args[1])
                res = ledger.balance(*args)
            elif op == "available":
                args = list(raw_args)
                if len(args) >= 2:
                    args[1] = _coerce_date(args[1])
                res = ledger.available(*args)
            else:
                results.append({"op": op, "error": f"unknown op: {op}"})
                continue
            results.append({"op": op, "result": res})
        except Exception as exc:  # noqa: BLE001
            results.append({"op": op, "error": f"{type(exc).__name__}: {exc}"})
    return results


class ExpertServer:
    """Context-managed AF_UNIX JSON-line server exposing the domain expert oracle."""

    def __init__(self, max_queries: int = MAX_EXPERT_QUERIES) -> None:
        self.max_queries = max_queries
        self._tmpdir: Path | None = None
        self._sock_path: Path | None = None
        self._srv: socket.socket | None = None
        self._thread: threading.Thread | None = None
        self._stop = threading.Event()
        self._lock = threading.Lock()
        self._queries_used = 0
        self._checks = 0
        self._budget_exceeded = False

    @property
    def socket_path(self) -> str:
        if self._sock_path is None:
            raise RuntimeError("ExpertServer is not running")
        return str(self._sock_path)

    def __enter__(self) -> ExpertServer:
        self._tmpdir = Path(tempfile.mkdtemp(prefix="egd_expert_"))
        self._sock_path = self._tmpdir / "s.sock"
        srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        srv.bind(str(self._sock_path))
        srv.listen(16)
        srv.settimeout(0.1)
        self._srv = srv
        self._stop.clear()
        self._thread = threading.Thread(target=self._serve, daemon=True)
        self._thread.start()
        return self

    def __exit__(self, *_: object) -> None:
        self._stop.set()
        if self._thread is not None:
            self._thread.join(timeout=2.0)
            self._thread = None
        if self._srv is not None:
            try:
                self._srv.close()
            finally:
                self._srv = None
        if self._tmpdir is not None:
            shutil.rmtree(self._tmpdir, ignore_errors=True)
            self._tmpdir = None
        self._sock_path = None

    def _serve(self) -> None:
        assert self._srv is not None
        while not self._stop.is_set():
            try:
                conn, _ = self._srv.accept()
            except TimeoutError:
                continue
            except OSError:
                break
            with conn:
                self._handle_conn(conn)

    def _handle_conn(self, conn: socket.socket) -> None:
        conn.settimeout(2.0)
        chunks: list[bytes] = []
        total = 0
        while total < 65536:
            try:
                data = conn.recv(4096)
            except OSError:
                return
            if not data:
                break
            chunks.append(data)
            total += len(data)
            if b"\n" in data:
                break
        raw = b"".join(chunks).decode("utf-8", errors="replace").strip()
        resp = self._dispatch(raw)
        try:
            conn.sendall((json.dumps(resp) + "\n").encode("utf-8"))
        except OSError:
            pass

    def _dispatch(self, raw: str) -> dict[str, Any]:
        try:
            req = json.loads(raw)
        except json.JSONDecodeError:
            return {"ok": False, "error": "invalid json"}
        if not isinstance(req, dict):
            return {"ok": False, "error": "request must be a JSON object"}

        cmd = req.get("cmd")
        if cmd == "topics":
            with self._lock:
                rem = max(0, self.max_queries - self._queries_used)
            return {"ok": True, "budget_remaining": rem, "topics": EXPERT_TOPICS}

        if cmd == "ask":
            return {
                "ok": False,
                "error": (
                    "prose 'ask' is disabled: the domain expert only evaluates concrete "
                    "examples via 'check' (up to 12 steps per call)"
                ),
            }

        if cmd == "check":
            steps = req.get("steps")
            if isinstance(steps, dict) and "steps" in steps:
                steps = steps["steps"]
            with self._lock:
                if self._queries_used >= self.max_queries:
                    self._budget_exceeded = True
                    return {
                        "ok": False,
                        "error": "expert query budget exceeded",
                        "queries_used": self._queries_used,
                        "budget": self.max_queries,
                    }
                if not isinstance(steps, list) or not (1 <= len(steps) <= MAX_STEPS_PER_CHECK):
                    return {
                        "ok": False,
                        "error": f"steps must be a list of 1..{MAX_STEPS_PER_CHECK} operations",
                    }
                self._queries_used += 1
                self._checks += 1
                used = self._queries_used
            results = _run_check_steps(steps)
            return {
                "ok": True,
                "queries_used": used,
                "budget_remaining": self.max_queries - used,
                "results": results,
            }

        return {"ok": False, "error": f"unknown cmd: {cmd}"}

    def receipts(self) -> dict[str, Any]:
        with self._lock:
            return {
                "expert_queries_used": self._queries_used,
                "expert_budget": self.max_queries,
                "expert_checks": self._checks,
                "expert_budget_exceeded": self._budget_exceeded,
            }


_ASK_EXPERT_CLIENT = """#!/usr/bin/env python3
\"\"\"CLI client for querying the external domain expert over AF_UNIX.\"\"\"

import json
import os
import socket
import sys


def main() -> int:
    sock_path = os.environ.get("EXPERT_SOCK", "")
    if not sock_path:
        print(json.dumps({"ok": False, "error": "EXPERT_SOCK not set"}))
        return 2
    args = sys.argv[1:]
    if not args:
        print("Usage: ask_expert.py [topics | check '<json_steps>']", file=sys.stderr)
        return 2
    if args[0] == "topics" and len(args) == 1:
        payload = {"cmd": "topics"}
    elif args[0] == "check" and len(args) == 2:
        try:
            payload = {"cmd": "check", "steps": json.loads(args[1])}
        except json.JSONDecodeError as exc:
            print(json.dumps({"ok": False, "error": f"invalid json: {exc}"}))
            return 2
    else:
        print("Usage: ask_expert.py [topics | check '<json_steps>']", file=sys.stderr)
        return 2
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
        s.connect(sock_path)
        s.sendall((json.dumps(payload) + "\\n").encode("utf-8"))
        buf = bytearray()
        while True:
            chunk = s.recv(4096)
            if not chunk:
                break
            buf.extend(chunk)
            if b"\\n" in chunk:
                break
    print(buf.decode("utf-8").strip())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
"""


def setup_discovery_sandbox(workdir: Path) -> None:
    """Write the ask_expert.py AF_UNIX client into the agent sandbox."""
    target = workdir / "ask_expert.py"
    target.write_text(_ASK_EXPERT_CLIENT, encoding="utf-8")
    target.chmod(0o755)
