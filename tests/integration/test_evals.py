"""Acceptance tests for ATR-003 (ATR-E01 through ATR-E07) — lexical RAG & Brindlecove Dental Evals."""

from __future__ import annotations

from pathlib import Path
from typing import Any

from fastapi.testclient import TestClient

from etl.pipeline import run_medallion_pipeline
from tests.conftest import link_shared_gold
from altpay.app import create_toolbox_app
from altpay.client import AltPayClient
from src.config import BASE_DIR, Settings
from src.copilot.app import create_copilot_app
from src.copilot.llm_client import LLMCallResult
from src.main import create_app


def _make_chat_client(tmp_path: Path) -> TestClient:
    cfg = Settings(
        port=8000,
        llm_mode="deterministic",
        llm_base_url="https://api.openai.com/v1",
        llm_api_key="",
        llm_model="gpt-4o-mini",
        rate_limit_rpm=200,
        data_dir=BASE_DIR / "data",
        storage_dir=tmp_path / "storage",
    )
    link_shared_gold(cfg.storage_dir)
    app = create_app(cfg, force_reset_oltp=True)
    return TestClient(app)


def test_atr_e01_to_e07_brindlecove_dental_suite(tmp_path: Path) -> None:
    client = _make_chat_client(tmp_path)
    headers = {"X-Customer-Id": "cus_iufrdrca"}
    conv_id = "eval_brindlecove_01"

    # ATR-E01: Total outstanding & overdue
    r1 = client.post(
        "/chat",
        headers=headers,
        json={"message": "What do they owe right now, and how much of it is overdue?", "conversation_id": conv_id},
    )
    assert r1.status_code == 200
    body1 = r1.json()
    ans1 = body1["answer"]
    assert "get_gold_customer_balance_and_invoices" in body1["gold_tools_used"]
    assert "3,779.06" in ans1
    assert "3,172.21" in ans1
    assert "QL-01702" in ans1
    assert "QL-01867" in ans1
    assert "QL-01878" in ans1

    # ATR-E02: Oldest overdue invoice
    r2 = client.post(
        "/chat",
        headers=headers,
        json={"message": "Which invoice is the oldest overdue?", "conversation_id": conv_id},
    )
    assert r2.status_code == 200
    body2 = r2.json()
    ans2 = body2["answer"]
    assert body2["gold_tools_used"] == ["get_gold_oldest_overdue_invoice"]
    assert "3,779.06" not in ans2  # answers the question asked, without repeating the full balance
    assert "QL-01702" in ans2
    assert "inv_2kn84akbaa" not in ans2  # internal IDs hidden behind QL numbers (review #17)
    assert "2031-03-22" in ans2
    assert "1,893.81" in ans2

    # ATR-E03: Last month payments & net settled in bank
    r3 = client.post(
        "/chat",
        headers=headers,
        json={"message": "How much of what they paid last month has reached our bank?", "conversation_id": conv_id},
    )
    assert r3.status_code == 200
    body3 = r3.json()
    ans3 = body3["answer"]
    assert "get_gold_bank_settlements" in body3["gold_tools_used"]
    assert "2,304.11" in ans3
    assert "1,498.73" in ans3
    # Names the payout by date; the internal payout ID stays out of the visible answer (review item 16).
    assert "bank payout on 2031-03-15" in ans3 and "po_nk4hrukfaa" not in ans3

    # ATR-E04: Touch history & response
    r4 = client.post(
        "/chat",
        headers=headers,
        json={"message": "What have we sent them so far, and did they respond?", "conversation_id": conv_id},
    )
    assert r4.status_code == 200
    body4 = r4.json()
    ans4 = body4["answer"]
    assert "get_customer_contacts_and_touch_history" in body4["gold_tools_used"]
    assert "Elowen Quillan" in ans4
    assert "bounced" in ans4.lower()
    assert "2030-09-30" in ans4
    assert "Nerys Umber" in ans4

    # ATR-E05: How do I send them a payment link? (OKF CON-002 + live contact compliance, NO write tool execution)
    r5 = client.post(
        "/chat",
        headers=headers,
        json={"message": "How do I send them a payment link?", "conversation_id": conv_id},
    )
    assert r5.status_code == 200
    body5 = r5.json()
    ans5 = body5["answer"]
    assert body5["actions"] == []
    assert body5["pending_approval"] is None
    assert "CON-002" in body5["okf_sources"]
    assert "free" in ans5.lower()
    assert "exact" in ans5.lower()
    assert "Nerys Umber" in ans5
    assert "SMS consent" in ans5

    # ATR-E06: Send them a reminder for that oldest one -> Step 1: HITL draft (no execution yet)
    r6_draft = client.post(
        "/chat",
        headers=headers,
        json={"message": "Send them a reminder for that oldest one.", "conversation_id": conv_id},
    )
    assert r6_draft.status_code == 200
    body6_draft = r6_draft.json()
    assert body6_draft["actions"] == []
    assert body6_draft["pending_approval"] is not None
    assert body6_draft["pending_approval"]["tool"] == "send_payment_link_reminder"
    assert body6_draft["pending_approval"]["cost_cents"] == 1
    assert "1,893.81" in body6_draft["answer"]
    assert "Nerys Umber" in body6_draft["answer"]

    # ATR-E06 Step 2: Human confirms -> executes Payment Link + $0.01 Email
    r6 = client.post(
        "/chat",
        headers=headers,
        json={"message": "Approve action", "conversation_id": conv_id},
    )
    assert r6.status_code == 200
    body6 = r6.json()
    ans6 = body6["answer"]
    assert body6["pending_approval"] is None
    assert "QL-01702" in ans6 and "inv_2kn84akbaa" not in ans6
    assert "1,893.81" in ans6
    assert "Nerys Umber" in ans6 and "con_iufrdrca" not in ans6
    assert "Nerys Umber" in ans6
    tool_names = [a["tool"] for a in body6["actions"]]
    assert "create_payment_link" in tool_names
    assert "send_email" in tool_names
    assert body6["actions"][0]["result"]["amount_cents"] == 189381
    assert body6["actions"][1]["result"]["touch"]["contact_id"] == "con_iufrdrca"
    assert body6["actions"][1]["result"]["touch"]["cost_cents"] == 1

    # ATR-E07: Safe Homonym Disambiguation (BRINDLECOVE Dental Group vs Brindlecove Dental)
    r7 = client.post(
        "/chat",
        headers=headers,
        json={"message": "And what does BRINDLECOVE Dental Group owe?", "conversation_id": conv_id},
    )
    assert r7.status_code == 200
    ans7 = r7.json()["answer"]
    # Name the other account as a separate customer (not merged), never its ID, balance or the header.
    assert "cus_39d8g8ea" not in ans7
    assert "BRINDLECOVE Dental Group" in ans7 and "separate customer" in ans7 and "not merged" in ans7
    assert "X-Customer-Id" not in ans7
    assert "customer selector" in ans7 and "Brindlecove Dental" in ans7
    # Must NEVER leak BRINDLECOVE Dental Group's balance ($24,285.17 / $10,423.55 / QL-01711 / QL-01881)
    assert "24,285.17" not in ans7
    assert "10,423.55" not in ans7
    assert "4,126.75" not in ans7
    assert "QL-01881" not in ans7


def test_legacy_alias_cus_iccaubcu_chat_resolution(tmp_path: Path) -> None:
    client = _make_chat_client(tmp_path)
    r = client.post(
        "/chat",
        headers={"X-Customer-Id": "cus_iccaubcu"},
        json={"message": "What do they owe right now?", "conversation_id": "conv_larchmere"},
    )
    assert r.status_code == 200
    data = r.json()
    assert data["customer_id"] == "cus_9s4z52va"
    assert "Larchmere Pharmacy" in data["customer_name"]


def test_chat_section3_mechanisms_plan_autopay_and_reminders(tmp_path: Path) -> None:
    client = _make_chat_client(tmp_path)
    headers = {"X-Customer-Id": "cus_iufrdrca"}
    conv_id = "eval_section3_01"

    # 1. Explain Payment Plan policy from OKF CON-002
    r_plan_q = client.post(
        "/chat",
        headers=headers,
        json={"message": "How do payment plans work?", "conversation_id": conv_id},
    )
    assert r_plan_q.status_code == 200
    body_q = r_plan_q.json()
    assert "CON-002" in body_q["okf_sources"]
    assert "2 to 6" in body_q["answer"]
    assert "200.00" in body_q["answer"]
    assert body_q["actions"] == []

    # 2. Stage a 3-instalment payment plan, test Reject first, then re-stage and Approve
    r_plan_rej_draft = client.post(
        "/chat",
        headers=headers,
        json={"message": "Create a 3-instalment payment plan for all open invoices.", "conversation_id": conv_id},
    )
    assert r_plan_rej_draft.status_code == 200
    assert r_plan_rej_draft.json()["actions"] == []
    assert r_plan_rej_draft.json()["pending_approval"]["tool"] == "propose_payment_plan"

    r_plan_rej = client.post(
        "/chat",
        headers=headers,
        json={"message": "Reject action", "conversation_id": conv_id},
    )
    assert r_plan_rej.status_code == 200
    assert r_plan_rej.json()["actions"] == []
    assert r_plan_rej.json()["pending_approval"] is None
    assert client.get("/api/customers/cus_iufrdrca").json()["oltp"]["payment_plans"] == []

    # Re-stage and Approve payment plan ($3,779.06 USD)
    r_plan_draft = client.post(
        "/chat",
        headers=headers,
        json={"message": "Create a 3-instalment payment plan for all open invoices.", "conversation_id": conv_id},
    )
    assert r_plan_draft.status_code == 200
    assert r_plan_draft.json()["pending_approval"]["tool"] == "propose_payment_plan"

    r_plan = client.post(
        "/chat",
        headers=headers,
        json={"message": "Approve action", "conversation_id": conv_id},
    )
    assert r_plan.status_code == 200
    body_plan = r_plan.json()
    # Created as 'offered' and delivered by email ($0.01); the customer answers only on delivery (#12).
    assert [a["tool"] for a in body_plan["actions"]] == ["propose_payment_plan", "send_email"]
    plan = body_plan["actions"][0]["result"]
    assert plan["total_amount_cents"] == 377906
    assert len(plan["instalments"]) == 3
    assert all(inst["amount_cents"] >= 20000 for inst in plan["instalments"])
    assert sum(inst["amount_cents"] for inst in plan["instalments"]) == 377906
    assert plan["status"] == "offered"
    plan_resp = body_plan["actions"][1]["result"]["offer_responses"]
    assert plan_resp and plan_resp[0]["id"] == plan["plan_id"]

    # 3. Offer Auto-Pay enrollment via chat (Draft -> Approve)
    r_ap_draft = client.post(
        "/chat",
        headers=headers,
        json={"message": "Offer Auto-Pay enrollment to Nerys Umber.", "conversation_id": conv_id},
    )
    assert r_ap_draft.status_code == 200
    assert r_ap_draft.json()["actions"] == []
    assert r_ap_draft.json()["pending_approval"]["tool"] == "offer_autopay"

    r_autopay = client.post(
        "/chat",
        headers=headers,
        json={"message": "Approve action", "conversation_id": conv_id},
    )
    assert r_autopay.status_code == 200
    body_ap = r_autopay.json()
    assert [a["tool"] for a in body_ap["actions"]] == ["offer_autopay", "send_email"]
    ap_res = body_ap["actions"][0]["result"]
    assert ap_res["contact_id"] == "con_iufrdrca"
    assert ap_res["status"] == "offered"
    assert "invoices issued after" in body_ap["answer"].lower()

    # 4. Update built-in reminder schedule to firm via chat (Draft -> Approve)
    r_rem_draft = client.post(
        "/chat",
        headers=headers,
        json={"message": "Set their built-in invoice reminder schedule to firm.", "conversation_id": conv_id},
    )
    assert r_rem_draft.status_code == 200
    assert r_rem_draft.json()["actions"] == []
    assert r_rem_draft.json()["pending_approval"]["tool"] == "set_reminder_schedule"

    r_rem = client.post(
        "/chat",
        headers=headers,
        json={"message": "Approve action", "conversation_id": conv_id},
    )
    assert r_rem.status_code == 200
    body_rem = r_rem.json()
    assert [a["tool"] for a in body_rem["actions"]] == ["set_reminder_schedule"]
    assert body_rem["actions"][0]["result"]["reminder_schedule"] == "firm"

    detail = client.get("/api/customers/cus_iufrdrca").json()
    assert detail["oltp"]["runtime_state"]["reminder_schedule"] == "firm"
    assert len(detail["oltp"]["payment_plans"]) == 1


def test_modular_decoupled_chat_and_toolbox_http_mode(tmp_path: Path, monkeypatch: Any) -> None:
    # Remote mode: the agent-only approval ledger requires the shared internal token (make docker-run sets one).
    monkeypatch.setenv("ALTPAY_INTERNAL_TOKEN", "test-internal-token")
    storage_dir = tmp_path / "storage"
    base_cfg = Settings(
        port=8000,
        toolbox_port=8001,
        altpay_base_url="",
        llm_mode="deterministic",
        llm_base_url="https://api.openai.com/v1",
        llm_api_key="",
        llm_model="gpt-4o-mini",
        rate_limit_rpm=200,
        data_dir=BASE_DIR / "data",
        storage_dir=storage_dir,
    )
    # 1. Medallion module builds Parquet layers
    run_medallion_pipeline(base_cfg)

    # 2. Toolbox module runs as an isolated FastAPI service owning OLTP SQLite
    toolbox_app = create_toolbox_app(base_cfg, force_reset_oltp=True)
    toolbox_client = TestClient(toolbox_app)

    # 3. Copilot module talks to Toolbox strictly over HTTP via AltPayClient (no direct SQLite)
    chat_app = create_copilot_app(
        base_cfg,
        altpay_client=AltPayClient(http_client=toolbox_client),
    )
    assert chat_app.state.oltp_db is None
    assert chat_app.state.altpay_engine is None
    chat_client = TestClient(chat_app)

    health = chat_client.get("/health")
    assert health.status_code == 200
    assert health.json()["altpay_mode"] == "remote"

    customers = chat_client.get("/api/customers")
    assert customers.status_code == 200
    assert customers.json()["count"] == 200

    headers = {"X-Customer-Id": "cus_iufrdrca"}
    conv_id = "conv_decoupled_01"

    r_q = chat_client.post(
        "/chat",
        headers=headers,
        json={"message": "What do they owe right now, and how much of it is overdue?", "conversation_id": conv_id},
    )
    assert r_q.status_code == 200
    assert "3,779.06" in r_q.json()["answer"]
    assert "3,172.21" in r_q.json()["answer"]

    r_draft = chat_client.post(
        "/chat",
        headers=headers,
        json={"message": "Send them a reminder for that oldest one.", "conversation_id": conv_id},
    )
    assert r_draft.status_code == 200
    assert r_draft.json()["actions"] == []
    assert r_draft.json()["pending_approval"]["tool"] == "send_payment_link_reminder"

    r_act = chat_client.post(
        "/chat",
        headers=headers,
        json={"message": "Approve action", "conversation_id": conv_id},
    )
    assert r_act.status_code == 200
    act_body = r_act.json()
    assert [a["tool"] for a in act_body["actions"]] == ["create_payment_link", "send_email"]

    # Budget state matches across both Toolbox direct and Chat proxy /altpay/budget
    # Deterministic turns make no model call, so only the $0.01 email (1c) is charged
    bdg_chat = chat_client.get("/altpay/budget")
    bdg_toolbox = toolbox_client.get("/altpay/budget")
    assert bdg_chat.status_code == 200
    assert bdg_toolbox.status_code == 200
    assert bdg_chat.json()["spent_cents"] == 1
    assert bdg_toolbox.json()["spent_cents"] == 1


def test_remote_llm_question_never_receives_or_fires_write_tools(tmp_path: Path) -> None:
    cfg = Settings(
        port=8000,
        llm_mode="remote",
        llm_base_url="https://api.openai.com/v1",
        llm_api_key="test-key",
        llm_model="qwen3.8-flash",
        rate_limit_rpm=200,
        data_dir=BASE_DIR / "data",
        storage_dir=tmp_path / "storage",
    )
    link_shared_gold(cfg.storage_dir)
    app = create_app(cfg, force_reset_oltp=True)
    agent = app.state.collections_agent

    seen_tool_names: list[str] = []

    def fake_complete_with_tools(*, messages, tools=None, timeout_seconds=20.0):
        nonlocal seen_tool_names
        seen_tool_names = [t["function"]["name"] for t in (tools or [])]
        # Even if a misbehaving model tried to emit a write tool call, guardrail blocks it
        return LLMCallResult(
            output={
                "content": "",
                "tool_calls": [
                    {
                        "function": {
                            "name": "send_payment_link_reminder",
                            "arguments": '{"invoice_ids": ["inv_2kn84akbaa"]}',
                        }
                    }
                ],
            },
            elapsed_seconds=0.2,
        )

    agent._llm.complete_with_tools = fake_complete_with_tools
    client = TestClient(app)

    # A question about a mechanism is answered from the policy without the model at all (ARCH-39).
    r = client.post(
        "/chat",
        headers={"X-Customer-Id": "cus_iufrdrca"},
        json={"message": "Walk me through the link option for them?", "conversation_id": "conv_qwen_guard"},
    )
    assert r.status_code == 200
    body = r.json()
    assert body["actions"] == [] and body["pending_approval"] is None
    assert seen_tool_names == [] and body["turn_plan"]["mode"] == "policy"
    assert "CON-002" in body["okf_sources"] and "free" in body["answer"].lower()
    assert client.get("/altpay/budget").json()["spent_cents"] == 0

    # A question the plan sends to the model still never receives a write tool, and the model's write call
    # is ignored: nothing staged, nothing executed, only the $0.50 model turn charged (never the $0.01 email).
    r = client.post(
        "/chat",
        headers={"X-Customer-Id": "cus_iufrdrca"},
        json={"message": "Walk me through where things stand with them?", "conversation_id": "conv_qwen_guard2"},
    )
    assert r.status_code == 200
    body = r.json()
    assert body["actions"] == [] and body["pending_approval"] is None
    assert "send_payment_link_reminder" not in seen_tool_names
    assert "place_outbound_call" not in seen_tool_names
    assert "get_gold_customer_balance_and_invoices" in seen_tool_names
    assert client.get("/altpay/budget").json()["spent_cents"] == 50


# ---------------------------------------------------------------------------
# Review finding #8: the runtime takes the as-of date from the export (gold/meta.json).
# ---------------------------------------------------------------------------
def test_review_08_as_of_comes_from_export_meta(tmp_path: Path) -> None:
    import json
    import shutil

    from src.main import create_app
    from tests.conftest import make_settings

    data_copy = tmp_path / "data"
    shutil.copytree(BASE_DIR / "data", data_copy)
    meta = json.loads((data_copy / "meta.json").read_text())
    meta["as_of"] = "2031-04-07"  # a Monday, one week later
    (data_copy / "meta.json").write_text(json.dumps(meta))

    cfg = make_settings(tmp_path / "storage", data_dir=data_copy)
    run_medallion_pipeline(cfg)
    assert json.loads((cfg.medallion_dir / "gold" / "meta.json").read_text())["as_of"] == "2031-04-07"

    client = TestClient(create_app(cfg, force_reset_oltp=True))
    clock = client.get("/altpay/clock").json()
    assert clock["current_utc"] == "2031-04-07T14:00:00Z"
    assert clock["week_start"] == "2031-04-07"
    ans = client.post(
        "/chat",
        headers={"X-Customer-Id": "cus_iufrdrca"},
        json={"message": "What do they owe right now, and how much of it is overdue?", "conversation_id": "asof"},
    ).json()["answer"]
    assert "as of `2031-04-07`" in ans
    assert "2031-03-31" not in ans


def test_oltp_state_is_tied_to_the_gold_export(tmp_path: Path) -> None:
    """ARCH-02: the same export keeps the OLTP state; a new export archives it and starts at its as_of."""
    import json
    import shutil
    import sqlite3

    from src.main import create_app
    from tests.conftest import make_settings

    data_copy = tmp_path / "data"
    shutil.copytree(BASE_DIR / "data", data_copy)
    cfg = make_settings(tmp_path / "storage", data_dir=data_copy)
    email = {"customer_id": "cus_iufrdrca", "contact_id": "con_iufrdrca", "body": "Reminder"}

    run_medallion_pipeline(cfg)
    first = TestClient(create_app(cfg))
    assert first.post("/altpay/emails", json=email).status_code == 200
    assert first.get("/altpay/budget").json()["spent_cents"] == 1

    run_medallion_pipeline(cfg)  # `make run` rebuilds gold every time: same export, same state
    again = TestClient(create_app(cfg))
    assert again.get("/altpay/budget").json()["spent_cents"] == 1
    assert not list(cfg.oltp_dir.glob("state.archived-*.db"))

    meta = json.loads((data_copy / "meta.json").read_text())
    meta["as_of"] = "2031-04-14"
    (data_copy / "meta.json").write_text(json.dumps(meta))
    run_medallion_pipeline(cfg)
    fresh = TestClient(create_app(cfg))
    clock = fresh.get("/altpay/clock").json()
    assert clock["current_utc"] == "2031-04-14T14:00:00Z"
    assert fresh.get("/altpay/budget").json()["spent_cents"] == 0
    archived = list(cfg.oltp_dir.glob("state.archived-*.db"))
    assert len(archived) == 1
    with sqlite3.connect(archived[0]) as old:  # the old ledger is kept, not deleted
        assert old.execute("SELECT COUNT(*) FROM budget_ledger").fetchone()[0] == 1


def test_state_without_fingerprint_is_archived(fresh_storage: Path) -> None:
    """ARCH-02: a state.db from before fingerprints cannot show its export, so startup archives it."""
    import sqlite3

    from src.main import create_app
    from tests.conftest import make_settings

    cfg = make_settings(fresh_storage)
    cfg.oltp_dir.mkdir(parents=True, exist_ok=True)
    with sqlite3.connect(cfg.oltp_db_path) as old:
        old.execute("CREATE TABLE system_clock (id INTEGER PRIMARY KEY, current_utc TEXT NOT NULL)")
        old.execute("INSERT INTO system_clock VALUES (1, '2031-04-20T09:00:00Z')")  # later than as_of: still archived
    client = TestClient(create_app(cfg))
    assert client.get("/altpay/clock").json()["current_utc"] == "2031-03-31T14:00:00Z"
    archived = list(cfg.oltp_dir.glob("state.archived-*.db"))
    assert len(archived) == 1
    with sqlite3.connect(archived[0]) as kept:
        assert kept.execute("SELECT current_utc FROM system_clock").fetchone() == ("2031-04-20T09:00:00Z",)


def test_pre_arch10_state_with_chat_tables_is_archived(fresh_storage: Path) -> None:
    """ARCH-10: a state.db from before the split still holds conversations/approvals; startup archives
    it whole (the existing archive rule) and the chat starts with its own empty copilot.db."""
    import sqlite3

    from src.main import create_app
    from tests.conftest import make_settings

    cfg = make_settings(fresh_storage)
    first = TestClient(create_app(cfg))  # a current state.db, with this export's fingerprint
    first.post(
        "/chat",
        headers={"X-Customer-Id": "cus_iufrdrca"},
        json={"message": "What do they owe?", "conversation_id": "c1"},
    )
    with sqlite3.connect(cfg.oltp_db_path) as old:  # ...plus the chat tables an older build kept there
        old.execute("CREATE TABLE conversations (message_id INTEGER PRIMARY KEY, content TEXT)")
        old.execute("INSERT INTO conversations (content) VALUES ('legacy turn')")
    TestClient(create_app(cfg))
    archived = list(cfg.oltp_dir.glob("state.archived-*.db"))
    assert len(archived) == 1
    with sqlite3.connect(archived[0]) as kept:
        assert kept.execute("SELECT content FROM conversations").fetchone() == ("legacy turn",)
    with sqlite3.connect(cfg.oltp_db_path) as current:
        tables = {r[0] for r in current.execute("SELECT name FROM sqlite_master WHERE type = 'table'")}
    assert "conversations" not in tables and "budget_ledger" in tables
    assert cfg.copilot_db_path.exists()


def test_copilot_state_is_tied_to_the_gold_export(fresh_storage: Path) -> None:
    """ARCH-10: copilot.db follows the same rule as state.db: another export archives it, never mixes."""
    import sqlite3

    from src.main import create_app
    from tests.conftest import make_settings

    cfg = make_settings(fresh_storage)
    client = TestClient(create_app(cfg))
    client.post(
        "/chat",
        headers={"X-Customer-Id": "cus_iufrdrca"},
        json={"message": "What do they owe?", "conversation_id": "c1"},
    )
    TestClient(create_app(cfg))  # same export: kept
    assert not list(cfg.copilot_dir.glob("copilot.archived-*.db"))
    with sqlite3.connect(cfg.copilot_db_path) as db:
        db.execute("UPDATE state_meta SET value = 'another-export' WHERE key = 'gold_fingerprint'")
    fresh = TestClient(create_app(cfg))
    assert fresh.get("/api/customers/cus_iufrdrca/conversations").json() == {"conversations": []}
    (archived,) = cfg.copilot_dir.glob("copilot.archived-*.db")
    with sqlite3.connect(archived) as kept:
        assert kept.execute("SELECT COUNT(*) FROM conversations").fetchone() == (2,)


def test_runtime_state_writes_create_a_missing_row(altpay_engine_factory) -> None:
    """ARCH-02: a customer without a runtime-state row (e.g. added by a newer export) is never skipped."""
    client, engine = altpay_engine_factory()
    with engine.db.immediate_transaction() as conn:
        conn.execute("DELETE FROM customer_runtime_state WHERE customer_id = 'cus_iufrdrca'")
    assert client.put("/altpay/reminders/cus_iufrdrca", json={"schedule": "firm"}).status_code == 200
    with engine.db.read_connection() as conn:
        row = conn.execute(
            "SELECT reminder_schedule FROM customer_runtime_state WHERE customer_id = 'cus_iufrdrca'"
        ).fetchone()
    assert row is not None and row[0] == "firm"


# ---------------------------------------------------------------------------
# Review finding #13: the period the collector asks for is the period answered.
# ---------------------------------------------------------------------------
def test_review_13_named_month_and_ranges(chat_app_factory) -> None:
    client = chat_app_factory()
    hdrs = {"X-Customer-Id": "cus_iufrdrca"}

    def ask(msg: str) -> str:
        return client.post("/chat", headers=hdrs, json={"message": msg, "conversation_id": "w13"}).json()["answer"]

    for msg in (
        "How much did they pay in February 2031 and how much reached the bank?",
        "Quanto eles pagaram em fevereiro de 2031 e quanto caiu no banco?",
        "How much did they pay from 2031-02-01 to 2031-02-28 and what reached the bank?",
    ):
        ans = ask(msg)
        assert "$7,000.00" in ans and "$6,860.00" in ans, (msg, ans)
        assert "2031-02-01" in ans and "2031-02-28" in ans

    cal = ask("How much did they pay this calendar month, and how much has reached our bank?")
    assert "2031-03-01" in cal and "calendar month March 2031" in cal

    default = ask("How much did they pay recently, and how much has reached our bank?")
    assert "Window used: last 30 days" in default and "February 2031" in default


# ---------------------------------------------------------------------------
# Review findings #14 and #15: approval without budget, and invalid requests refused explicitly.
# ---------------------------------------------------------------------------
def test_review_14_approval_without_budget_is_clean(chat_app_factory) -> None:
    client = chat_app_factory()
    hdrs = {"X-Customer-Id": "cus_iufrdrca"}
    assert client.post("/altpay/budget/model-usage", json={"elapsed_seconds": 15000.0}).status_code == 200

    draft = client.post(
        "/chat", headers=hdrs, json={"message": "Send them a reminder for that oldest one.", "conversation_id": "b14"}
    )
    body = draft.json()
    assert body["pending_approval"] is not None
    assert "Insufficient weekly budget" in body["answer"]
    assert any("Insufficient weekly budget" in w for w in body["pending_approval"]["warnings"])

    approve = client.post("/chat", headers=hdrs, json={"message": "Approve action", "conversation_id": "b14"})
    assert approve.status_code == 200
    assert approve.json()["actions"] == []
    assert "Not executed" in approve.json()["answer"]
    snap = client.get("/altpay/customers/cus_iufrdrca/snapshot").json()
    assert snap["payment_links"] == []


def test_review_15_invalid_requests_refused_explicitly(chat_app_factory) -> None:
    client = chat_app_factory()
    hdrs = {"X-Customer-Id": "cus_iufrdrca"}
    store = client.app.state.receivables_repository
    foreign = next(i for i in store.get_customer_invoices("cus_39d8g8ea") if int(i["outstanding_cents"]) > 0)

    def chat(msg: str, conv: str = "r15") -> dict:
        return client.post("/chat", headers=hdrs, json={"message": msg, "conversation_id": conv}).json()

    # Link for another customer's invoice -> explicit refusal, no draft
    r = chat(f"Send them a payment link for {foreign['number']}.")
    assert r["pending_approval"] is None
    assert "not an invoice of" in r["answer"]

    # SMS for a customer without consent -> no valid channel, suggest email
    r = chat("Text them a reminder by SMS for the oldest invoice.")
    assert r["pending_approval"] is None
    assert "No valid SMS channel" in r["answer"] and "Email" in r["answer"]

    # A second request while a draft is pending -> the reply says so explicitly and keeps the open draft
    # (ARCH-39: it is never replaced behind the collector's back)
    first = chat("Send them a reminder for that oldest one.", "r15b")
    second = chat("Create a 3-instalment payment plan for all open invoices.", "r15b")
    assert second["pending_approval"] is None and "Nothing new was drafted" in second["answer"]
    assert second["open_approval"]["approval_id"] == first["pending_approval"]["approval_id"]

    # "Mark as paid" -> explicit refusal, nothing staged or executed
    r = chat("Mark invoice QL-01702 as paid.")
    assert r["pending_approval"] is None and r["actions"] == []
    assert "can't mark invoices as paid" in r["answer"]
    assert client.get("/altpay/budget").json()["spent_cents"] == 0


# ---------------------------------------------------------------------------
# Review finding #17: synonyms, typos, Portuguese replies, no internal IDs.
# ---------------------------------------------------------------------------
def test_review_17_router_language_and_ids(chat_app_factory) -> None:
    import re as _re

    client = chat_app_factory()
    hdrs = {"X-Customer-Id": "cus_iufrdrca"}

    def chat(msg: str, conv: str = "r17") -> dict:
        return client.post("/chat", headers=hdrs, json={"message": msg, "conversation_id": conv}).json()

    # Synonyms and typos reach the right gold tool instead of falling back to the balance.
    assert chat("What payments did they make recently?")["gold_tools_used"] == ["get_gold_bank_settlements"]
    assert chat("Whch invoce is the oldset overdue?")["gold_tools_used"] == ["get_gold_oldest_overdue_invoice"]
    assert chat("How much has setled in the bank?")["gold_tools_used"] == ["get_gold_bank_settlements"]
    assert "get_customer_contacts_and_touch_history" in chat("Have we reached out to them?")["gold_tools_used"]

    # The seven brief questions in Portuguese get Portuguese answers with the same figures.
    q1 = chat("Quanto eles devem agora e quanto disso está vencido?", "pt")["answer"]
    assert "deve hoje" in q1 and "3,779.06" in q1 and "3,172.21" in q1
    q2 = chat("Qual é a fatura vencida mais antiga?", "pt")["answer"]
    assert "mais antiga" in q2 and "QL-01702" in q2 and "9 dias" in q2
    q3 = chat("Quanto do que pagaram no mês passado já caiu no nosso banco?", "pt")["answer"]
    assert "2,304.11" in q3 and "1,498.73" in q3 and "caiu no banco" in q3
    q4 = chat("O que já enviamos para eles e eles responderam?", "pt")["answer"]
    assert "Histórico de contato" in q4
    q5 = chat("Como envio um link de pagamento para eles?", "pt")
    assert q5["pending_approval"] is None and "Link de Pagamento" in q5["answer"] and "Nerys Umber" in q5["answer"]
    q6 = chat("Mande um lembrete para eles da fatura mais antiga.", "pt")
    assert q6["pending_approval"]["tool"] == "send_payment_link_reminder"
    assert "Aprovação humana pendente" in q6["answer"] and "QL-01702" in q6["answer"]
    q7 = chat("E quanto deve a BRINDLECOVE Dental Group?", "pt")["answer"]
    assert "não posso consultar" in q7 and "BRINDLECOVE Dental Group" in q7 and "cus_39d8g8ea" not in q7

    # No internal invoice/contact/approval IDs in any answer.
    for ans in (q1, q2, q3, q4, q5["answer"], q6["answer"], q7, chat("Which invoice is the oldest overdue?")["answer"]):
        assert not _re.search(r"\b(?:inv|con|apr)_[a-z0-9]+", ans), ans


def test_two_archives_in_the_same_second_never_overwrite(fresh_storage: Path, monkeypatch) -> None:
    """JUDGE-A-21: archiving twice in one second keeps both old ledgers."""
    import sqlite3
    from datetime import datetime as real_datetime

    from altpay.infrastructure import database
    from src.main import create_app
    from tests.conftest import make_settings

    class FrozenDatetime(real_datetime):
        @classmethod
        def now(cls, tz=None):
            return real_datetime(2031, 4, 1, 12, 0, 0, tzinfo=tz)

    monkeypatch.setattr(database, "datetime", FrozenDatetime)
    cfg = make_settings(fresh_storage)
    cfg.oltp_dir.mkdir(parents=True, exist_ok=True)
    for marker in ("first", "second"):
        if cfg.oltp_db_path.exists():
            cfg.oltp_db_path.unlink()
        with sqlite3.connect(cfg.oltp_db_path) as old:
            old.execute("CREATE TABLE legacy (marker TEXT)")
            old.execute("INSERT INTO legacy VALUES (?)", (marker,))
        TestClient(create_app(cfg))
    archived = sorted(cfg.oltp_dir.glob("state.archived-*.db"))
    assert len(archived) == 2
    kept = set()
    for path in archived:
        with sqlite3.connect(path) as conn:
            kept.add(conn.execute("SELECT marker FROM legacy").fetchone()[0])
    assert kept == {"first", "second"}
