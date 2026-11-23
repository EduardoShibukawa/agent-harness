"""Contract tests for the versioned assistant-turn blocks (blocks/1).

Merges the original ``test_blocks`` suite with the ``test_blocks_degrade`` degradation/
sanitisation checks (same blocks/1 contract surface).
"""

from __future__ import annotations

import copy
import json
from pathlib import Path

import duckdb
import pytest
from fastapi.testclient import TestClient

from src.blocks import (
    BLOCK_SCHEMA,
    MAX_PAYLOAD_CHARS,
    MAX_TEXT_CHARS,
    BlockValidationError,
    build_turn_blocks,
    chart_payload,
    project_turn_blocks,
    sanitize_prose,
    validate_blocks,
    with_blocks,
)
from tests.conftest import copy_shared_gold


def aging_spec():
    return {
        "id": "aging_breakdown",
        "type": "horizontal_bars",
        "title": "Balance & Aging Breakdown",
        "currency": "USD",
        "total_cents": 150000,
        "items": [
            {"label": "Current (not due)", "value_cents": 100000, "pct": 66.7, "tone": "emerald"},
            {"label": "90+ days overdue", "value_cents": 50000, "pct": 33.3, "tone": "rose"},
        ],
        "footer_label": "Max Days Past Due",
        "footer_value": "120d",
    }


def settlement_spec():
    return {
        "id": "paid_vs_settled",
        "type": "settlement_split",
        "title": "Paid vs. Net Settled (30d)",
        "currency": "USD",
        "total_cents": 230411,
        "gross_cents": 230411,
        "net_cents": 149873,
        "pending_cents": 77480,
        "deductions_cents": 3058,
        "refunds_cents": 0,
        "chargebacks_cents": 0,
        "efficiency_pct": 98.0,
        "footer_label": "Net / settled gross",
        "footer_value": "98.0%",
    }


def valid_chart_doc(spec=None):
    spec = spec or aging_spec()
    return build_turn_blocks(answer="**Answer.**", charts=[spec], model_cost_cents=0, elapsed_ms=12)


def test_builder_produces_versioned_chart_text_and_receipt_blocks():
    doc = valid_chart_doc()
    assert doc["schema"] == BLOCK_SCHEMA
    assert [(b["type"], b["version"]) for b in doc["blocks"]] == [("text", 1), ("chart", 1), ("receipt", 1)]
    chart = doc["blocks"][1]
    assert chart["id"] == "aging_breakdown"
    payload = chart["payload"]
    assert payload["kind"] == "horizontal_bars"
    assert payload["summary"] and "$1,000.00 USD" in payload["summary"]
    assert payload["items"][0]["value_label"] == "$1,000.00 USD"
    receipt = doc["blocks"][2]["payload"]
    assert receipt == {"cost_cents": 0, "elapsed_ms": 12, "tools": []}
    assert validate_blocks(copy.deepcopy(doc)) == doc


def test_settlement_chart_block_reconciles_and_has_a_server_formatted_summary():
    doc = valid_chart_doc(settlement_spec())
    payload = doc["blocks"][1]["payload"]
    assert payload["summary"].startswith("Paid vs. Net Settled (30d).")
    assert "$2,304.11 USD" in payload["summary"] and "$1,498.73 USD" in payload["summary"]
    assert sum(item["value_cents"] for item in payload["items"]) == payload["gross_cents"]
    assert validate_blocks(copy.deepcopy(doc)) == doc


def test_validator_rejects_unknown_type_html_duplicate_ids_and_oversized_payload():
    doc = valid_chart_doc()
    bad_type = copy.deepcopy(doc)
    bad_type["blocks"][0]["type"] = "widget"
    with pytest.raises(BlockValidationError, match="Unknown block type"):
        validate_blocks(bad_type)

    html = copy.deepcopy(doc)
    html["blocks"][0]["payload"]["text"] = "hello <script>alert(1)</script>"
    with pytest.raises(BlockValidationError, match="text"):
        validate_blocks(html)

    duplicate = copy.deepcopy(doc)
    duplicate["blocks"][1]["id"] = "text-1"
    with pytest.raises(BlockValidationError, match="Duplicate block id"):
        validate_blocks(duplicate)

    oversized = copy.deepcopy(doc)
    oversized["blocks"][1]["payload"]["blob"] = "x" * (MAX_PAYLOAD_CHARS + 1)
    with pytest.raises(BlockValidationError, match="oversized"):
        validate_blocks(oversized)


def test_validator_rejects_money_mismatch_against_tool_result():
    doc = valid_chart_doc()
    # The chart payload was altered after grounding: refuse the turn rather than show a wrong number.
    doc["blocks"][1]["payload"]["items"][0]["value_cents"] += 1
    with pytest.raises(BlockValidationError, match="do not reconcile"):
        validate_blocks(doc, expected={"aging_breakdown": {"total_cents": aging_spec()["total_cents"]}})

    doc = valid_chart_doc(settlement_spec())
    payload = doc["blocks"][1]["payload"]
    # Keep the internal split consistent, but disagree with the bank tool's net figure.
    payload["net_cents"] -= 100
    payload["deductions_cents"] += 100
    with pytest.raises(BlockValidationError, match="does not reconcile with the tool result"):
        validate_blocks(doc, expected={"paid_vs_settled": {"net_cents": settlement_spec()["net_cents"]}})


def test_unknown_version_is_stored_flagged_and_left_for_the_client_fallback():
    doc = valid_chart_doc()
    doc["blocks"][1]["version"] = 99
    validated = validate_blocks(copy.deepcopy(doc))
    assert validated["blocks"][1]["version"] == 99
    assert validated["blocks"][1]["flags"] == ["unknown_version"]
    assert validated["blocks"][1]["payload"] == doc["blocks"][1]["payload"]


def test_approval_block_cannot_carry_execution_authority():
    draft = {"approval_id": "apr_1", "title": "Reminder", "summary": "Send one email", "cost_cents": 1}
    doc = build_turn_blocks(
        answer="Draft ready.",
        draft=draft,
        model_cost_cents=50,
        elapsed_ms=30,
        actions=[{"tool": "create_payment_link"}],
    )
    assert [b["type"] for b in doc["blocks"]] == ["text", "approval", "receipt"]
    assert doc["blocks"][1]["payload"]["state"] == "open"
    assert doc["blocks"][2]["payload"]["tools"] == ["create_payment_link"]
    bad = copy.deepcopy(doc)
    bad["blocks"][1]["payload"]["params"] = {"customer_id": "cus_other"}
    with pytest.raises(BlockValidationError, match="authority fields"):
        validate_blocks(bad)


def test_legacy_turn_projects_to_the_same_document_as_a_new_turn():
    spec = aging_spec()
    new = build_turn_blocks(answer="**Answer.**", charts=[spec], model_cost_cents=7, elapsed_ms=42)
    legacy_row = {
        "content": "**Answer.**",
        "actions_json": json.dumps([{"tool": "chart_snapshot", "charts": [spec]}]),
        "model_cost_cents": 7,
        "elapsed_ms": 42,
        "blocks_json": None,
    }
    projected = project_turn_blocks(legacy_row)
    assert projected == new
    assert with_blocks(legacy_row)["blocks"] == new["blocks"]
    assert json.loads(legacy_row["actions_json"]) == [{"tool": "chart_snapshot", "charts": [spec]}]


def test_stored_v1_blocks_are_returned_verbatim_even_if_inputs_change():
    doc = valid_chart_doc()
    row = {"content": "changed", "actions_json": "[]", "blocks_json": json.dumps(doc, ensure_ascii=False)}
    assert with_blocks(row)["blocks"] == doc["blocks"]
    assert json.dumps(with_blocks(row)["blocks"], ensure_ascii=False, sort_keys=True) == json.dumps(
        doc["blocks"], ensure_ascii=False, sort_keys=True
    )


def test_stored_turn_reopens_byte_identically_after_reload_and_server_restart(chat_app_factory, fresh_storage):
    from fastapi.testclient import TestClient
    from src.main import create_app
    from tests.conftest import make_settings

    with chat_app_factory() as client:
        res = client.post(
            "/chat",
            headers={"X-Customer-Id": "cus_iufrdrca"},
            json={
                "message": "Show the aging breakdown",
                "conversation_id": "snapshot",
                "client_request_id": "snap_req_0001",
            },
        )
        assert res.status_code == 200
        first = client.get("/api/customers/cus_iufrdrca/conversations/snapshot").json()["messages"][-1]
        raw = json.dumps(first["blocks"], ensure_ascii=False, sort_keys=True)
        assert first["schema"] == BLOCK_SCHEMA

    cfg = make_settings(fresh_storage)
    for _ in range(2):  # a second and third process over the same SQLite file
        with TestClient(create_app(cfg)) as restarted:
            again = restarted.get("/api/customers/cus_iufrdrca/conversations/snapshot").json()["messages"][-1]
            assert json.dumps(again["blocks"], ensure_ascii=False, sort_keys=True) == raw
            assert again["actions_json"] == first["actions_json"]
    replay = restarted.post(
        "/chat",
        headers={"X-Customer-Id": "cus_iufrdrca"},
        json={
            "message": "Show the aging breakdown",
            "conversation_id": "snapshot",
            "client_request_id": "snap_req_0001",
        },
    ).json()
    assert replay["replayed"] is True and replay["blocks"] == first["blocks"]


def test_legacy_chart_snapshot_turn_is_projected_on_read_without_rewriting_storage(chat_app_factory):
    spec = aging_spec()
    with chat_app_factory() as client:
        new = client.post(
            "/chat",
            headers={"X-Customer-Id": "cus_iufrdrca"},
            json={"message": "Show the aging breakdown", "conversation_id": "new_turn"},
        ).json()

        # Insert a pre-Phase-3 row directly: this is the on-disk format we must keep readable.
        with client.app.state.copilot_store.db.immediate_transaction() as conn:
            conn.execute(
                "INSERT INTO conversations (conversation_id, customer_id, role, content, actions_json, "
                "blocks_json, model_cost_cents, elapsed_ms, created_at_utc) VALUES (?, ?, ?, ?, ?, NULL, 0, 8, ?)",
                (
                    "legacy_turn",
                    "cus_iufrdrca",
                    "assistant",
                    "**Answer.**",
                    json.dumps([{"tool": "chart_snapshot", "charts": [spec]}]),
                    "2031-03-31T14:00:00Z",
                ),
            )
        legacy = client.get("/api/customers/cus_iufrdrca/conversations/legacy_turn").json()["messages"][0]
        assert legacy["schema"] == BLOCK_SCHEMA
        assert [b["type"] for b in legacy["blocks"]] == ["text", "chart", "receipt"]
        assert (
            legacy["blocks"]
            == build_turn_blocks(
                answer="**Answer.**",
                charts=[spec],
                model_cost_cents=0,
                elapsed_ms=8,
            )["blocks"]
        )
        # A new turn renders the same chart kind through the same v1 block shape.
        assert [b["type"] for b in new["blocks"] if b["type"] == "chart"] == ["chart", "chart"]
        new_kinds = {b["payload"]["kind"] for b in new["blocks"] if b["type"] == "chart"}
        assert {b["payload"]["kind"] for b in legacy["blocks"] if b["type"] == "chart"} <= new_kinds
        assert all(b["payload"].get("summary") for b in new["blocks"] if b["type"] == "chart")
        with client.app.state.copilot_store.db.read_connection() as conn:
            row = conn.execute("SELECT blocks_json FROM conversations WHERE conversation_id = 'legacy_turn'").fetchone()
            assert row["blocks_json"] is None


def test_chart_payload_requires_a_summary_and_known_kind():
    spec = aging_spec()
    del spec["title"]
    with pytest.raises(BlockValidationError):
        chart_payload(spec)
    spec = aging_spec()
    spec["type"] = "pie"
    with pytest.raises(BlockValidationError, match="Unknown chart kind"):
        chart_payload(spec)


CUSTOMER = "cus_iufrdrca"


HDRS = {"X-Customer-Id": CUSTOMER}


@pytest.fixture()
def big_account_storage(tmp_path: Path, shared_gold_storage: Path) -> Path:
    """A tmp copy of the gold export where Brindlecove has 200 more open invoices (never `data/`)."""
    storage = tmp_path / "storage"
    copy_shared_gold(storage / "medallion")
    gold = storage / "medallion" / "gold" / "invoice_balances.parquet"
    con = duckdb.connect()
    con.execute(f"CREATE TABLE inv AS SELECT * FROM read_parquet('{gold}')")
    con.execute(
        """
        INSERT INTO inv SELECT inv.* REPLACE (
            'inv_bulk' || lpad(CAST(n AS VARCHAR), 4, '0') AS invoice_id,
            'QL-9' || lpad(CAST(n AS VARCHAR), 4, '0') AS number,
            due_date - CAST(n AS INTEGER) AS due_date,
            days_past_due + CAST(n AS INTEGER) AS days_past_due,
            true AS is_overdue
        ) FROM inv, range(1, 201) AS t(n)
        WHERE invoice_id = 'inv_j2kp8rnbaa'
        """
    )
    con.execute(f"COPY inv TO '{gold}' (FORMAT PARQUET)")
    con.close()
    return storage


def test_a_customer_with_200_open_invoices_gets_a_bounded_answer_and_a_table(big_account_storage: Path) -> None:
    from src.main import create_app
    from tests.conftest import make_settings

    with TestClient(create_app(make_settings(big_account_storage), force_reset_oltp=True)) as client:
        for message in (
            "What do they owe right now, and how much of it is overdue?",
            "Quanto eles devem agora e quanto disso está vencido?",
        ):
            r = client.post("/chat", headers=HDRS, json={"message": message, "conversation_id": "big"})
            assert r.status_code == 200, r.text
            body = r.json()
            assert len(body["answer"]) <= MAX_TEXT_CHARS
            assert "203" in body["answer"]  # every open invoice is counted in the prose…
            assert "178 more" in body["answer"] or "mais **178**" in body["answer"]  # …25 named, the rest pointed at
            (table,) = [b for b in body["blocks"] if b["type"] == "table"]
            assert len(table["payload"]["rows"]) == 100 and "100 most overdue of 203" in table["payload"]["title"]
            assert table["payload"]["rows"][0]["number"] == "QL-90200"  # most overdue first
        stored = client.get(f"/api/customers/{CUSTOMER}/conversations/big").json()["messages"]
        assert [m["role"] for m in stored] == ["user", "assistant"] * 2


def test_html_in_model_prose_is_neutralised_not_refused(chat_app_factory) -> None:
    from src.copilot.llm_client import LLMCallResult

    client = chat_app_factory(llm_mode="remote", llm_api_key="test-key")
    client.app.state.collections_agent._llm.complete_with_tools = lambda **_: LLMCallResult(
        output={"content": "Line one<br>line two <script>alert(1)</script> and <b>bold</b>."}, elapsed_seconds=0.2
    )
    r = client.post(
        "/chat", headers=HDRS, json={"message": "Give me the lowdown on this account.", "conversation_id": "html"}
    )
    assert r.status_code == 200, r.text
    answer = r.json()["answer"]
    assert "<" not in answer and "Line one\nline two" in answer and "‹script›" in answer
    validate_blocks({"schema": r.json()["schema"], "blocks": r.json()["blocks"]})


def test_an_invalid_block_after_an_approval_still_stores_the_turn(chat_app_factory, monkeypatch) -> None:
    import src.copilot.turn_document as document_module

    client = chat_app_factory()
    draft = client.post(
        "/chat",
        headers=HDRS,
        json={
            "message": "Send them a reminder for that oldest one.",
            "conversation_id": "late-invalid",
        },
    ).json()["pending_approval"]

    def refuses(**_kwargs):
        raise BlockValidationError("Block chart-1 payload is oversized (99999 chars).")

    monkeypatch.setattr(document_module, "build_turn_blocks", refuses)
    r = client.post(
        "/chat",
        headers=HDRS,
        json={
            "message": "Approve",
            "conversation_id": "late-invalid",
            "approval_id": draft["approval_id"],
        },
    )
    assert r.status_code == 200, r.text  # never a 4xx after the email went out
    assert [a["tool"] for a in r.json()["actions"]] == ["create_payment_link", "send_email"]
    assert [b["type"] for b in r.json()["blocks"]] == ["text", "receipt"]
    messages = client.get(f"/api/customers/{CUSTOMER}/conversations/late-invalid").json()["messages"]
    assert len(messages) == 4 and "emailed it" in messages[-1]["content"]
    assert client.get("/altpay/budget").json()["spent_cents"] == 1


def test_sanitize_prose_keeps_text_bounded_and_markup_free() -> None:
    long = "\n".join(f"- line {i} " + "x" * 80 for i in range(400))
    out = sanitize_prose(long)
    assert len(out) <= MAX_TEXT_CHARS and out.endswith("account tabs._")
    assert sanitize_prose("a<br/>b <i>c</i>") == "a\nb ‹i›c‹/i›"
    doc = build_turn_blocks(answer="<script>x</script>" + "y" * (MAX_TEXT_CHARS + 50))
    assert doc["blocks"][0]["payload"]["text"].startswith("‹script›")


def test_only_real_tags_are_neutralised_angle_brackets_in_prose_stay(chat_app_factory) -> None:
    """ARCH-36: an email in angle brackets or "< USD 500 >" is prose, not markup; real tags and comments
    are still neutralised, and the strict validator agrees on what a tag is."""
    assert sanitize_prose("Write to <nerys@brindlecove.example> about < USD 500 > today") == (
        "Write to <nerys@brindlecove.example> about < USD 500 > today"
    )
    assert sanitize_prose('a <a href="x">link</a> <!-- hidden --> b <img src=x onerror=alert(1)>') == (
        'a ‹a href="x"›link‹/a›  b ‹img src=x onerror=alert(1)›'
    )
    validate_blocks(build_turn_blocks(answer="Totals are < USD 500 > for <ap@x.example>"))
    with pytest.raises(BlockValidationError, match="HTML"):
        validate_blocks(
            {
                "schema": "blocks/1",
                "blocks": [
                    {"id": "t", "type": "text", "version": 1, "payload": {"text": "x <script>alert(1)</script>"}}
                ],
            }
        )
