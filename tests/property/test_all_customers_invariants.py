"""GOV-003 §6.2 & §7.1: Property and tenant-isolation sweep across all 200 customers in gold/customer_360.parquet."""

from __future__ import annotations

import pytest
from fastapi.testclient import TestClient

from scripts.reconcile_raw import assert_system_invariants
from src.copilot.tools.base import fmt_money
from src.main import create_app
from tests.conftest import link_shared_gold, make_settings
from tests.unit.test_no_raw_tokens import raw_tokens


@pytest.fixture(scope="module")
def all_customers_env(tmp_path_factory):
    storage = tmp_path_factory.mktemp("all_customers") / "storage"
    link_shared_gold(storage)
    app = create_app(make_settings(storage, rate_limit_rpm=10_000), force_reset_oltp=True)
    with TestClient(app) as client:
        repo = app.state.receivables_repository
        engine = app.state.altpay_engine
        copilot = app.state.copilot_store
        customers = repo.list_customers()
        yield client, repo, engine, copilot, customers


def test_gold_has_200_active_customers_and_stratified_archetypes(all_customers_env) -> None:
    _client, repo, _engine, _copilot, customers = all_customers_env
    assert len(customers) == 200
    assert {c["currency"] for c in customers} == {"USD", "CAD"}
    assert any(int(c["overdue_cents"]) > 0 for c in customers)
    assert any(int(c["overdue_cents"]) == 0 for c in customers)
    assert any(int(c.get("max_days_past_due") or 0) > 90 for c in customers)
    # Alias resolution: legacy duplicate resolves to canonical Larchmere Pharmacy.
    assert repo.resolve_customer_id("cus_iccaubcu") == "cus_9s4z52va"


def test_all_200_customers_balance_policy_judgment_and_no_raw_tokens(all_customers_env) -> None:
    client, repo, engine, copilot, customers = all_customers_env
    all_cids = {c["customer_id"] for c in customers}

    for idx, cust in enumerate(customers):
        cid = cust["customer_id"]
        hdrs = {"X-Customer-Id": cid}
        currency = cust["currency"]
        expected_out = fmt_money(int(cust["outstanding_cents"]), currency)
        expected_ov = fmt_money(int(cust["overdue_cents"]), currency)

        # 1. Balance read: exact cents, right currency, zero cost, zero raw tokens, no other tenant ID.
        r_bal = client.post(
            "/chat",
            headers=hdrs,
            json={
                "message": "What do they owe right now, and how much of it is overdue?",
                "conversation_id": f"bal_{idx}",
            },
        )
        assert r_bal.status_code == 200, (cid, r_bal.text)
        b_bal = r_bal.json()
        assert b_bal["turn_plan"]["mode"] == "read"
        assert b_bal["model_cost_cents"] == 0
        assert b_bal["pending_approval"] is None and b_bal["actions"] == []
        assert expected_out in b_bal["answer"], (cid, expected_out, b_bal["answer"])
        assert expected_ov in b_bal["answer"], (cid, expected_ov, b_bal["answer"])
        wrong_cur = "CAD" if currency == "USD" else "USD"
        assert wrong_cur not in b_bal["answer"], (cid, currency, b_bal["answer"])
        assert raw_tokens(b_bal["answer"]) == [], (cid, b_bal["answer"])
        for other in all_cids - {cid}:
            assert other not in b_bal["answer"], (cid, other)

        # 2. Policy question: never drafts, zero raw tokens.
        r_pol = client.post(
            "/chat",
            headers=hdrs,
            json={"message": "How do I send them a payment link?", "conversation_id": f"pol_{idx}"},
        )
        assert r_pol.status_code == 200, (cid, r_pol.text)
        b_pol = r_pol.json()
        assert b_pol["turn_plan"]["mode"] == "policy"
        assert b_pol["pending_approval"] is None and b_pol["actions"] == []
        assert raw_tokens(b_pol["answer"]) == [], (cid, b_pol["answer"])

        # 3. Judgment question: never drafts, zero raw tokens.
        r_jud = client.post(
            "/chat",
            headers=hdrs,
            json={"message": "What should I do next?", "conversation_id": f"jud_{idx}"},
        )
        assert r_jud.status_code == 200, (cid, r_jud.text)
        b_jud = r_jud.json()
        assert b_jud["turn_plan"]["mode"] == "judgment"
        assert b_jud["pending_approval"] is None and b_jud["actions"] == []
        assert raw_tokens(b_jud["answer"]) == [], (cid, b_jud["answer"])

        # 4. Draft attempt: stages behind HITL (or explains $0 balance) — never executes without approval.
        r_dr = client.post(
            "/chat",
            headers=hdrs,
            json={"message": "Send them a reminder for that oldest one.", "conversation_id": f"dr_{idx}"},
        )
        assert r_dr.status_code == 200, (cid, r_dr.text)
        b_dr = r_dr.json()
        assert b_dr["turn_plan"]["mode"] == "draft"
        assert b_dr["actions"] == []
        assert raw_tokens(b_dr["answer"]) == [], (cid, b_dr["answer"])
        if b_dr["pending_approval"] is not None:
            assert b_dr["pending_approval"]["customer_id"] == cid

    assert_system_invariants(engine, copilot, repo)
    assert engine.get_budget()["spent_cents"] == 0


def test_cross_tenant_isolation_and_alias_parity_across_archetypes(all_customers_env) -> None:
    client, _repo, _engine, _copilot, customers = all_customers_env
    # Pick representative non-Brindlecove customers (USD overdue, CAD overdue, paid-up, >90d overdue)
    non_brindlecove = [c for c in customers if "brindlecove" not in c["name"].lower()]
    samples = [
        next(c for c in non_brindlecove if c["currency"] == "USD" and int(c["overdue_cents"]) > 0),
        next(c for c in non_brindlecove if c["currency"] == "CAD" and int(c["overdue_cents"]) > 0),
        next(c for c in non_brindlecove if int(c["outstanding_cents"]) == 0),
        next(c for c in non_brindlecove if int(c.get("max_days_past_due") or 0) > 90),
    ]
    for cust in samples:
        r = client.post(
            "/chat",
            headers={"X-Customer-Id": cust["customer_id"]},
            json={"message": "And what does BRINDLECOVE Dental Group owe?", "conversation_id": "cross"},
        )
        assert r.status_code == 200
        body = r.json()
        assert body["turn_plan"]["mode"] == "guardrail"
        assert body["turn_plan"]["reason"] == "cross_customer"
        assert "3,779.06" not in body["answer"] and "3,172.21" not in body["answer"]

    # Alias cus_iccaubcu sees the exact same balance as canonical cus_9s4z52va.
    a = client.post("/chat", headers={"X-Customer-Id": "cus_iccaubcu"}, json={"message": "What do they owe?"}).json()
    b = client.post("/chat", headers={"X-Customer-Id": "cus_9s4z52va"}, json={"message": "What do they owe?"}).json()
    assert a["answer"] == b["answer"]
