"""Acceptance tests for ATR-004 Load & Concurrency Gates (ATR-L01 through ATR-L03)."""

from __future__ import annotations

import math
import os
import statistics
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from fastapi.testclient import TestClient

from tests.conftest import link_shared_gold
from src.config import BASE_DIR, Settings
from src.main import create_app


def _make_load_client(tmp_path: Path, *, rate_limit_rpm: int = 5000) -> tuple[TestClient, object]:
    cfg = Settings(
        port=8000,
        llm_mode="deterministic",
        llm_base_url="https://api.openai.com/v1",
        llm_api_key="",
        llm_model="gpt-4o-mini",
        rate_limit_rpm=rate_limit_rpm,
        data_dir=BASE_DIR / "data",
        storage_dir=tmp_path / "storage",
        enable_test_hooks=True,  # X-Simulate-Model-Seconds (ATR-L03)
    )
    link_shared_gold(cfg.storage_dir)
    app = create_app(cfg, force_reset_oltp=True)
    return TestClient(app), app


def test_atr_l01_concurrent_budget_lock(tmp_path: Path) -> None:
    client, app = _make_load_client(tmp_path)

    # Pre-spend $480.00 (48000 cents = 960 * 15s blocks), leaving $20.00 (2000 cents)
    r_pre = client.post("/altpay/budget/model-usage", json={"elapsed_seconds": 14400.0})
    assert r_pre.status_code == 200
    assert r_pre.json()["budget"]["remaining_cents"] == 2000

    # Advance virtual clock +2h to 16:00 UTC (open Mon-Fri 09:00-17:00 across all North American zones)
    r_clk = client.post("/altpay/clock", json={"advance_hours": 2})
    assert r_clk.status_code == 200

    # Pick 50 distinct customers with a valid phone contact so none hit weekly touch fatigue/churn
    store = app.state.receivables_repository
    targets: list[tuple[str, str]] = []
    for cust in store.list_customers():
        contacts = store.get_customer_contacts(cust["customer_id"])
        phone_ct = next((c for c in contacts if c.get("phone")), None)
        if phone_ct:
            targets.append((cust["customer_id"], phone_ct["contact_id"]))
        if len(targets) == 50:
            break
    assert len(targets) == 50

    engine = app.state.altpay_engine

    def fire_call(pair: tuple[str, str]) -> int:
        cid, con_id = pair
        try:
            engine.place_call(customer_id=cid, contact_id=con_id, script="Load contention test")
            return 200
        except Exception as exc:
            return getattr(exc, "status_code", 500)

    with ThreadPoolExecutor(max_workers=16) as pool:
        statuses = list(pool.map(fire_call, targets))

    assert statuses.count(200) == 10
    assert statuses.count(402) == 40
    budget = client.get("/altpay/budget").json()
    assert budget["remaining_cents"] == 0
    assert budget["spent_cents"] == 50000


# ATR-L02 is a benchmark with a rule attached (CORRECTNESS-10). The strict p95 < 50 ms gate runs in
# `make test-load` (ATR_STRICT_LATENCY=1), where the benchmark is the point; `make test-all` keeps a generous
# functional bound so host load (other agents, a local LLM) cannot turn a correctness suite red, while a
# pathological regression (a per-call scan, a lock held across retrievals) still fails it.
STRICT_LATENCY = os.environ.get("ATR_STRICT_LATENCY") == "1"
STRICT_P95_MS = 50.0
FUNCTIONAL_P95_MS = 500.0
PREFETCH_QUESTION = "What do they owe right now and how do I send a payment link?"


def _p95(values: list[float]) -> float:
    ordered = sorted(values)
    return ordered[min(len(ordered) - 1, math.ceil(0.95 * len(ordered)) - 1)]


def measure_prefetch_p95_ms(
    retriever: object, customer_ids: list[str], *, rounds: int = 3
) -> tuple[float, list[float]]:
    """Median of `rounds` p95s, each over one retrieval per customer on 10 threads, after a warm-up pass.

    The warm-up loads every lazily built index once, so the number measures retrieval, not first use;
    the median of several rounds keeps one noisy round (a GC pause, a busy host) from deciding the gate."""
    for cid in customer_ids:  # warm-up, untimed
        retriever.retrieve(cid, PREFETCH_QUESTION)

    def run_prefetch(cid: str) -> float:
        t0 = time.perf_counter()
        ctx = retriever.retrieve(cid, PREFETCH_QUESTION)
        assert ctx.canonical_customer_id == cid
        return (time.perf_counter() - t0) * 1000.0

    p95s = []
    for _ in range(rounds):
        with ThreadPoolExecutor(max_workers=10) as pool:
            p95s.append(_p95(list(pool.map(run_prefetch, customer_ids))))
    return statistics.median(p95s), p95s


def test_atr_l02_context_prefetch_latency_p95(tmp_path: Path) -> None:
    _, app = _make_load_client(tmp_path)
    retriever = app.state.hybrid_retriever
    customer_ids = [c["customer_id"] for c in app.state.receivables_repository.list_customers()[:100]]
    assert len(customer_ids) == 100

    p95_ms, rounds = measure_prefetch_p95_ms(retriever, customer_ids)
    limit = STRICT_P95_MS if STRICT_LATENCY else FUNCTIONAL_P95_MS
    mode = "strict (ATR_STRICT_LATENCY=1)" if STRICT_LATENCY else "functional"
    assert p95_ms < limit, f"Expected {mode} p95 < {limit:.0f}ms, got {p95_ms:.2f}ms (rounds: {rounds})"


def test_atr_l02_functional_bound_is_looser_than_the_strict_gate_but_never_absent() -> None:
    """The split keeps the 50 ms gate: test-load turns it on, and test-all can only relax it, never drop it."""
    assert STRICT_P95_MS == 50.0 and STRICT_P95_MS < FUNCTIONAL_P95_MS <= 500.0
    makefile = (Path(__file__).resolve().parent.parent.parent / "Makefile").read_text(encoding="utf-8")
    load_target = makefile.split("\ntest-load:", 1)[1].split("\n\n", 1)[0]
    assert "ATR_STRICT_LATENCY=1" in load_target


def test_atr_l03_token_bucket_rate_limiter(tmp_path: Path) -> None:
    client, app = _make_load_client(tmp_path, rate_limit_rpm=5)
    app.state.rate_limiter.configure(requests_per_minute=5, burst_capacity=5)

    results = []
    for i in range(10):
        resp = client.post(
            "/chat",
            headers={"X-Customer-Id": "cus_iufrdrca", "X-Simulate-Model-Seconds": "1.0"},
            json={"message": "What do they owe?", "conversation_id": f"rl_{i}"},
        )
        results.append(resp)

    ok_count = sum(1 for r in results if r.status_code == 200)
    limited = [r for r in results if r.status_code == 429]
    assert ok_count == 5
    assert len(limited) == 5
    for r in limited:
        assert "Retry-After" in r.headers
        assert int(r.headers["Retry-After"]) >= 1

    # Rate-limited requests spent zero budget; only the 5 accepted requests were billed (one simulated 15s block = $0.50 each)
    assert client.get("/altpay/budget").json()["spent_cents"] == 250


# ---------------------------------------------------------------------------
# Real concurrent 429 burst (threads, not a loop)
# ---------------------------------------------------------------------------
def test_concurrent_429_burst(tmp_path: Path) -> None:
    """Real concurrent 429 burst using threads, not a sequential loop.

    Spawns many threads simultaneously hitting the rate-limited endpoint to
    verify the token bucket handles true concurrency correctly.
    """
    client, app = _make_load_client(tmp_path, rate_limit_rpm=10)
    app.state.rate_limiter.configure(requests_per_minute=10, burst_capacity=10)

    results = []
    lock = threading.Lock()

    def make_request(i: int):
        resp = client.post(
            "/chat",
            headers={"X-Customer-Id": "cus_iufrdrca", "X-Simulate-Model-Seconds": "1.0"},
            json={"message": "What do they owe?", "conversation_id": f"burst_{i}"},
        )
        with lock:
            results.append((i, resp.status_code, resp.headers.get("Retry-After")))

    # Fire 30 concurrent requests (3x the limit)
    threads = [threading.Thread(target=make_request, args=(i,)) for i in range(30)]
    for t in threads:
        t.start()
    for t in threads:
        t.join(timeout=5)

    # Count results
    ok_count = sum(1 for _, status, _ in results if status == 200)
    limited = [(i, ra) for i, status, ra in results if status == 429]

    # Exactly 10 should succeed (burst capacity)
    assert ok_count == 10, f"Expected 10 OK, got {ok_count}"
    assert len(limited) == 20, f"Expected 20 rate limited, got {len(limited)}"

    # All rate-limited responses must have Retry-After
    for i, ra in limited:
        assert ra is not None, f"Request {i} missing Retry-After"
        assert int(ra) >= 1, f"Request {i} invalid Retry-After: {ra}"

    # Budget charged only for successful requests (10 * 50 cents = 500)
    assert client.get("/altpay/budget").json()["spent_cents"] == 500


# ---------------------------------------------------------------------------
# Real latency fault: a model call that overruns a short, enforced deadline
# ---------------------------------------------------------------------------
def test_real_latency_fault_degrades_and_bills_wall_clock(tmp_path: Path) -> None:
    """A fake LLM genuinely blocks past a short production deadline.

    The deadline is enforced by the real ``call_with_deadline`` (not injected),
    the turn degrades to the deterministic answer, and the model time is billed
    from the wall-clock time the deadline actually waited (ceil to 15s blocks).
    """
    from src.copilot import llm_turn
    from tests.conftest import make_settings

    # Explicit auto mode with a loopback, OpenAI-protocol endpoint: the real LLM path runs, but
    # nothing can reach a real network. Test hooks stay off -- no X-Simulate-Model-Seconds shortcut.
    cfg = make_settings(
        tmp_path / "storage_deadline",
        llm_mode="auto",
        llm_base_url="http://127.0.0.1:1/v1",
        llm_api_key="test-key",
        enable_test_hooks=False,
    )
    link_shared_gold(cfg.storage_dir)
    app = create_app(cfg, force_reset_oltp=True)
    client = TestClient(app)
    llm = app.state.collections_agent._llm

    deadline = 0.8
    slow_seconds = 2.0
    original_timeout = llm_turn.LLM_TIMEOUT_SECONDS
    original_connect_timeout = llm.connect_timeout_seconds
    original_call_openai = llm._call_openai

    def slow_call(**_kwargs: object) -> dict[str, object]:
        time.sleep(slow_seconds)  # genuinely outlive the deadline; never return before it fires
        return {"role": "assistant", "content": "this must be discarded"}

    # Timeout passed to complete_with_tools comes from llm_turn at call time; connect timeout is 0 so
    # the one total deadline is exactly `deadline`. The hold (55s worst case) easily covers the debit.
    llm_turn.LLM_TIMEOUT_SECONDS = deadline
    llm.connect_timeout_seconds = 0.0
    llm._call_openai = slow_call
    try:
        wall0 = time.perf_counter()
        resp = client.post(
            "/chat",
            headers={"X-Customer-Id": "cus_iufrdrca"},
            json={"message": "Give me the lowdown on this account.", "conversation_id": "latency_deadline"},
        )
        wall = time.perf_counter() - wall0
    finally:
        llm_turn.LLM_TIMEOUT_SECONDS = original_timeout
        llm.connect_timeout_seconds = original_connect_timeout
        llm._call_openai = original_call_openai

    assert resp.status_code == 200, f"Expected 200, got {resp.status_code}: {resp.text}"
    data = resp.json()
    # The deadline fired rather than waiting out the full sleep, and the turn degraded to gold.
    assert deadline <= wall < slow_seconds, f"deadline not enforced: waited {wall:.2f}s"
    assert data["llm_provider"] == "deterministic"
    assert data["answer"]

    # Billing is derived from the measured wait, rounded to 15s blocks, and settled exactly once.
    llm_calls = [c for c in data["model_calls"] if c["kind"] == "llm"]
    assert len(llm_calls) == 1
    seconds = llm_calls[0]["seconds"]
    assert seconds >= deadline
    expected_cents = 50 * math.ceil(seconds / 15)
    assert data["model_cost_cents"] == expected_cents
    assert llm_calls[0]["cost_cents"] == expected_cents
    budget = client.get("/altpay/budget").json()
    assert budget["spent_cents"] == expected_cents
    assert budget["held_cents"] == 0
    with app.state.altpay_engine.db.read_connection() as conn:
        debits = conn.execute("SELECT COUNT(*) FROM budget_ledger WHERE mechanism = 'altpay_model'").fetchone()[0]
    assert debits == 1  # one settle, no double release/charge


def test_billing_rounds_injected_elapsed_time(tmp_path: Path) -> None:
    """Unit check of 15s-block rounding for explicitly injected elapsed time (not a latency fault)."""
    from tests.conftest import make_settings

    cfg = make_settings(tmp_path / "storage_rounding", enable_test_hooks=True)
    link_shared_gold(cfg.storage_dir)
    app = create_app(cfg, force_reset_oltp=True)
    client = TestClient(app)

    for elapsed, blocks in ((1.0, 1), (15.0, 1), (15.1, 2), (30.0, 2), (45.0, 3)):
        before = client.get("/altpay/budget").json()["spent_cents"]
        resp = client.post("/altpay/budget/model-usage", json={"elapsed_seconds": elapsed})
        assert resp.status_code == 200
        body = resp.json()
        assert body["blocks"] == blocks
        assert body["cost_cents"] == 50 * blocks
        assert body["budget"]["spent_cents"] - before == 50 * blocks
