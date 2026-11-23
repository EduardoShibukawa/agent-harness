"""Phase 1 workspace contracts; browser interaction has a separate smoke checklist."""

import json
from pathlib import Path

import httpx
import pytest
from fastapi.testclient import TestClient
from src.copilot.jev import JevClient, JevRouter


CUSTOMER = "cus_iufrdrca"
OTHER = "cus_j6ah47im"
HISTORY = f"/api/customers/{CUSTOMER}/conversations"
REMINDER = "Send them a reminder for that oldest one."


def chat(client, message, conversation=None, *, customer=CUSTOMER, **extra):
    return client.post(
        "/chat",
        headers={"X-Customer-Id": customer},
        json={
            "message": message,
            "conversation_id": conversation,
            **extra,
        },
    )


def test_static_shell_keeps_api_routes(chat_app_factory):
    # The static-shell contract is about the legacy shell: pin it, now that the default serves web/dist.
    client = chat_app_factory(ui_impl="legacy")
    root = client.get("/")
    assert root.status_code == 200 and 'type="module" src="/ui/js/main.js"' in root.text
    for path in (f"/c/{CUSTOMER}/overview", f"/c/{CUSTOMER}/chat/conv_example", "/conversations"):
        assert client.get(path).text == root.text
    for asset in ("/ui/js/main.js", "/ui/css/tokens.css"):
        assert client.get(asset).status_code == 200
    for path in ("/api/customers", "/health", "/metrics", "/altpay/budget"):
        assert "application/json" in client.get(path).headers["content-type"]
    assert client.get("/api/does-not-exist").status_code == 404


def test_history_list_detail_and_same_id_isolation(chat_app_factory):
    client = chat_app_factory()
    assert client.get(HISTORY).json() == {"conversations": []}
    first = chat(client, "**Show** the balance and aging breakdown.", "shared")
    assert first.status_code == 200 and first.json()["charts"]
    assert chat(client, "What is outstanding?", "shared", customer=OTHER).status_code == 200
    assert chat(client, REMINDER, "pending").json()["pending_approval"]

    rows = client.get(HISTORY).json()["conversations"]
    assert [r["conversation_id"] for r in rows] == ["pending", "shared"]
    assert rows[0] == {
        "conversation_id": "pending",
        "title": REMINDER,
        "pending_approval": True,
        "last_message_preview": rows[0]["last_message_preview"],
        "last_message_at_utc": rows[0]["last_message_at_utc"],
        "status": "active",
        "message_count": 2,
        "invoice_number": None,
        "origin_tab": None,
        "archived": False,
        "archived_at": None,
    }
    assert rows[0]["last_message_preview"] and rows[0]["last_message_at_utc"].endswith("Z")
    assert rows[1]["title"] == "Show the balance and aging breakdown."
    assert not rows[1]["pending_approval"]
    detail = client.get(f"{HISTORY}/shared").json()
    assert [r["role"] for r in detail["messages"]] == ["user", "assistant"]
    assert all(r["customer_id"] == CUSTOMER for r in detail["messages"])
    answer = detail["messages"][1]
    assert answer["elapsed_ms"] >= 1 and answer["model_cost_cents"] == 0
    # Internal actions are blocks now; actions_json holds only recorded tool results.
    assert json.loads(answer["actions_json"]) == []
    assert answer["schema"] == "blocks/1"
    types = [b["type"] for b in answer["blocks"]]
    assert types[0] == "text" and types[-1] == "receipt" and set(types) == {"text", "chart", "receipt"}
    charts = [b for b in answer["blocks"] if b["type"] == "chart"]
    assert all(b["version"] == 1 and b["payload"]["summary"] for b in charts)
    assert (
        next(b for b in charts if b["id"] == "aging_breakdown")["payload"]["total_cents"]
        == (next(c for c in first.json()["charts"] if c["id"] == "aging_breakdown")["total_cents"])
    )
    assert [c["id"] for c in first.json()["charts"]] == ["aging_breakdown", "paid_vs_settled"]
    other = f"/api/customers/{OTHER}/conversations"
    assert [r["conversation_id"] for r in client.get(other).json()["conversations"]] == ["shared"]
    assert client.get(f"{other}/shared").json()["messages"][0]["content"] == "What is outstanding?"
    assert client.get(f"{other}/pending").status_code == 404
    assert client.get(f"{HISTORY}/missing").status_code == 404
    assert client.get("/api/customers/cus_missing/conversations").status_code == 404


@pytest.mark.parametrize("decision, terminal", [("Approve", "consumed"), ("Reject", "rejected")])
def test_targeted_decision_is_bound_to_current_draft(chat_app_factory, decision, terminal):
    client = chat_app_factory()
    old = chat(client, REMINDER, "target").json()["pending_approval"]["approval_id"]
    # A second request never replaces the open draft (ARCH-39): it is decided first, then a new one is drafted.
    kept = chat(client, REMINDER, "target").json()
    assert kept["pending_approval"] is None and kept["open_approval"]["approval_id"] == old
    assert "Nothing new was drafted" in kept["answer"]
    assert chat(client, "Reject", "target", approval_id=old).status_code == 200
    new = chat(client, REMINDER, "target").json()["pending_approval"]["approval_id"]
    assert old != new
    assert chat(client, decision, "target", approval_id=old).status_code == 409
    assert chat(client, decision, "target", customer=OTHER, approval_id=new).status_code == 409
    assert chat(client, decision, "other-conversation", approval_id=new).status_code == 409
    assert chat(client, "yes, but send tomorrow", "target", approval_id=new).status_code == 422
    assert chat(client, decision, "target", require_approval_target=True).status_code == 409
    assert client.get("/altpay/budget").json()["spent_cents"] == 0
    assert client.get(f"{HISTORY}/target").json()["pending_approval"]["approval_id"] == new

    result = chat(client, decision, "target", approval_id=new)
    assert result.status_code == 200
    assert [a["tool"] for a in result.json()["actions"]] == (
        ["create_payment_link", "send_email"] if terminal == "consumed" else []
    )
    assert chat(client, decision, "target", approval_id=new).status_code == 409
    detail = client.get(f"{HISTORY}/target").json()
    assert detail["pending_approval"] is None
    assert [(a["approval_id"], a["status"]) for a in detail["approvals"]] == [(old, "rejected"), (new, terminal)]
    assert not client.get(HISTORY).json()["conversations"][0]["pending_approval"]


def test_target_is_revalidated_inside_atomic_claim(chat_app_factory, monkeypatch):
    import src.copilot.store.approvals as engine_mod

    client = chat_app_factory()
    approval_id = chat(client, REMINDER, "race").json()["pending_approval"]["approval_id"]
    engine = client.app.state.copilot_store
    real_get_proj = engine_mod.get_approval_projection
    pending = engine.get_open_approval(CUSTOMER, "race")
    replaced = False

    def read_then_race(conn, customer_id, conversation_id, aid, **kwargs):
        nonlocal replaced
        found = real_get_proj(conn, customer_id, conversation_id, aid, **kwargs)
        if not replaced and aid == approval_id:
            replaced = True
            engine.issue_approval(
                customer_id=CUSTOMER,
                conversation_id="race",
                pending={**pending, "approval_id": "apr_race_replacement"},
            )
        return found

    monkeypatch.setattr(engine_mod, "get_approval_projection", read_then_race)
    assert chat(client, "Approve", "race", approval_id=approval_id).status_code == 409
    assert engine.get_open_approval(CUSTOMER, "race")["approval_id"] == "apr_race_replacement"
    assert client.get("/altpay/budget").json()["spent_cents"] == 0


def test_legacy_decision_and_lazy_conversation(chat_app_factory):
    client = chat_app_factory()
    first = chat(client, REMINDER).json()
    conversation = first["conversation_id"]
    assert conversation.startswith("conv_")
    assert client.get(f"{HISTORY}/{conversation}").json()["pending_approval"] == first["pending_approval"]
    assert [a["tool"] for a in chat(client, "Approve action", conversation).json()["actions"]] == [
        "create_payment_link",
        "send_email",
    ]


@pytest.fixture()
def jev_workspace(chat_app_factory):
    client = chat_app_factory(
        jev_mode="auto", jev_api_key="local-stub", jev_base_url="https://stub.invalid", enable_test_hooks=True
    )
    calls = []

    def handler(request):
        body = json.loads(request.content)
        message = body["state"]["collector_message"]
        calls.append(message)
        answers = {
            "read_tool": {"type": "choice", "choice": "none", "confidence": 0.9},
            "read_only": {"type": "noul", "noul": 0.1},
            "prompt_injection": {"type": "noul", "noul": 0.01},
        }
        if "approval" in body["questions"]:
            answers["approval"] = {
                "type": "choice",
                "choice": "approve" if message == "go ahead with that" else "other",
                "confidence": 0.99,
            }
        return httpx.Response(200, json={"answers": answers})

    with httpx.Client(transport=httpx.MockTransport(handler)) as transport:
        client.app.state.collections_agent._jev = JevRouter(JevClient(client.app.state.settings, http_client=transport))
        yield client, calls


def test_jev_refused_decisions_bill_only_calls_made(jev_workspace):
    client, calls = jev_workspace
    draft = chat(client, REMINDER, "jev").json()
    target = draft["pending_approval"]["approval_id"]
    assert draft["model_cost_cents"] == 50  # stub is enabled and accepted turns are billed
    assert calls == [REMINDER]
    assert chat(client, "Approve", "jev", require_approval_target=True).status_code == 409
    assert chat(client, "Approve", "jev", approval_id="stale").status_code == 409
    assert chat(client, "yes, but send tomorrow", "jev", approval_id=target).status_code == 422
    assert calls == [REMINDER]
    assert chat(client, "go ahead with that", "jev", require_approval_target=True).status_code == 409
    assert calls == [REMINDER, "go ahead with that"]
    # Refused before any model call: free. Refused after the Jev call (CORRECTNESS-01): the call is billed.
    assert client.get("/altpay/budget").json()["spent_cents"] == 100
    assert len(client.get(f"{HISTORY}/jev").json()["messages"]) == 2

    approved = chat(client, "Approve", "jev", approval_id=target).json()
    assert approved["model_cost_cents"] == 0 and approved["jev_routing"] is None
    assert [item["tool"] for item in approved["actions"]] == ["create_payment_link", "send_email"]
    assert client.get("/altpay/budget").json()["spent_cents"] == 101
    assert calls == [REMINDER, "go ahead with that"]


@pytest.mark.parametrize("simulate", [False, True])
def test_jev_stale_race_never_bills(jev_workspace, monkeypatch, simulate):
    import src.copilot.store.approvals as engine_mod

    client, calls = jev_workspace
    target = chat(client, REMINDER, "race-jev").json()["pending_approval"]
    engine = client.app.state.copilot_store
    real_get_proj = engine_mod.get_approval_projection
    replaced = False

    def read_then_race(conn, customer_id, conversation_id, aid, **kwargs):
        nonlocal replaced
        found = real_get_proj(conn, customer_id, conversation_id, aid, **kwargs)
        if not replaced and aid == target["approval_id"]:
            replaced = True
            engine.issue_approval(
                customer_id=CUSTOMER,
                conversation_id="race-jev",
                pending={**target, "approval_id": "apr_jev_replacement"},
            )
        return found

    monkeypatch.setattr(engine_mod, "get_approval_projection", read_then_race)
    headers = {"X-Customer-Id": CUSTOMER}
    if simulate:
        headers["X-Simulate-Model-Seconds"] = "15"
    response = client.post(
        "/chat",
        headers=headers,
        json={
            "message": "Approve",
            "conversation_id": "race-jev",
            "approval_id": target["approval_id"],
        },
    )
    assert response.status_code == 409
    assert client.get("/altpay/budget").json()["spent_cents"] == 50
    assert calls == [REMINDER]
    assert client.get(f"{HISTORY}/race-jev").json()["pending_approval"]["approval_id"] == "apr_jev_replacement"


@pytest.mark.parametrize("bad_id", ["/", "%2F", "..", "", "x" * 129])
def test_invalid_chat_ids_do_not_create_conversations(chat_app_factory, bad_id):
    client = chat_app_factory()
    assert chat(client, REMINDER, bad_id).status_code == 400
    assert client.get(HISTORY).json()["conversations"] == []
    assert client.get("/altpay/budget").json()["spent_cents"] == 0


def test_chat_id_boundary_round_trip_and_legacy_slash(chat_app_factory):
    client = chat_app_factory()
    valid = "Conv_9-" + "A" * 121
    assert chat(client, "What do they owe?", valid).json()["conversation_id"] == valid
    assert client.get(f"{HISTORY}/{valid}").json()["conversation_id"] == valid
    assert client.get(f"/c/{CUSTOMER}/chat/{valid}").status_code == 200
    client.app.state.copilot_store.append_turn(
        customer_id=CUSTOMER,
        conversation_id="legacy/slash",
        role="user",
        content="Historical data",
    )
    assert [row["conversation_id"] for row in client.get(HISTORY).json()["conversations"]] == [valid]
    for prefix in (HISTORY, f"/c/{CUSTOMER}/chat"):
        for encoded in ("legacy/slash", "legacy%2Fslash", "legacy%252Fslash"):
            response = client.get(f"{prefix}/{encoded}")
            assert response.status_code == 404
            assert "not supported" in response.json()["detail"]


def test_invoice_context_is_scoped_and_immutable(chat_app_factory):
    client = chat_app_factory()
    invoice = client.get(f"/api/customers/{CUSTOMER}").json()["invoices"][0]["number"]
    assert (
        chat(
            client, "What do they owe?", "metadata", customer=OTHER, invoice_number=invoice, origin_tab="invoices"
        ).status_code
        == 400
    )
    assert (
        chat(client, "What do they owe?", "metadata", invoice_number=invoice, origin_tab="invoices").status_code == 200
    )
    assert chat(client, "What do they owe?", "metadata", origin_tab="payouts").status_code == 200
    assert chat(client, "What do they owe?", "metadata", customer=OTHER, origin_tab="contacts").status_code == 200
    for data in (client.get(HISTORY).json()["conversations"][0], client.get(f"{HISTORY}/metadata").json()):
        assert (data["invoice_number"], data["origin_tab"]) == (invoice, "invoices")
    other = client.get(f"/api/customers/{OTHER}/conversations/metadata").json()
    assert (other["invoice_number"], other["origin_tab"]) == (None, "contacts")


def test_toolbox_history_in_remote_mode(fresh_storage, monkeypatch):
    from altpay.app import create_toolbox_app
    from altpay.client import AltPayClient
    from src.main import create_app
    from tests.conftest import make_settings

    monkeypatch.setenv("ALTPAY_INTERNAL_TOKEN", "test-toolbox-token")
    cfg = make_settings(fresh_storage)
    with TestClient(create_toolbox_app(cfg, force_reset_oltp=True)) as toolbox:
        list_path = f"/altpay/conversation-history/{CUSTOMER}"
        path = f"{list_path}/remote"
        # The toolbox stores no chat data (ARCH-10): history routes do not exist there at all.
        assert toolbox.get(path).status_code == 404
        assert toolbox.get(list_path).status_code == 404
        assert toolbox.patch(path, json={"title": "New title"}).status_code == 404
        remote = AltPayClient(http_client=toolbox, internal_token_value="test-toolbox-token")
        with TestClient(create_app(cfg, altpay_client=remote)) as client:
            assert chat(client, REMINDER, "remote", invoice_number="QL-01702", origin_tab="invoices").json()[
                "pending_approval"
            ]
            assert client.get(HISTORY).json()["conversations"][0]["pending_approval"]
            assert (
                client.patch(f"{HISTORY}/remote", json={"title": "Remote title", "archived": True}).status_code == 200
            )
            assert client.get(HISTORY).json()["conversations"] == []
            (row,) = client.get(HISTORY, params={"q": "remote", "include_archived": True, "limit": 1}).json()[
                "conversations"
            ]
            assert row["title"] == "Remote title" and row["archived"] and row["pending_approval"]
            detail = client.get(f"{HISTORY}/remote", params={"limit": 1}).json()
            assert len(detail["messages"]) == 1 and detail["has_more_before"]
            older = client.get(f"{HISTORY}/remote", params={"before": detail["messages"][0]["message_id"]}).json()
            assert [m["role"] for m in older["messages"]] == ["user"] and not older["has_more_before"]
            assert older["pending_approval"] == detail["pending_approval"]
            assert (detail["invoice_number"], detail["origin_tab"]) == ("QL-01702", "invoices")
            assert client.get(path).status_code == 403
            assert client.get(list_path).status_code == 403
            assert client.patch(path, json={"archived": False}).status_code == 403
            # Turn receipts are the chat service's own state (ARCH-21, ARCH-10), never a toolbox route.
            first = chat(client, "What is their balance?", "remote", client_request_id="turn-remote-0001").json()
            again = chat(client, "What is their balance?", "remote", client_request_id="turn-remote-0001").json()
            assert again["replayed"] is True and again["answer"] == first["answer"]
            assert len(client.get(f"{HISTORY}/remote").json()["messages"]) == 4
            receipt = f"/altpay/turn-receipts/{CUSTOMER}/remote/turn-remote-0001"
            forged = {"X-AltPay-Internal-Token": "wrong"}
            assert toolbox.post(receipt, json={"message_sha256": "0" * 64}, headers=forged).status_code == 404
            assert toolbox.post(receipt, json={"message_sha256": "0" * 64}).status_code == 404


def test_history_rename_archive_search_and_continue(chat_app_factory):
    client = chat_app_factory()
    path = f"{HISTORY}/shared"
    other = f"/api/customers/{OTHER}/conversations"
    engine = client.app.state.copilot_store
    for customer, conversation, role, content in [
        (CUSTOMER, "shared", "user", "**First** question"),
        (CUSTOMER, "shared", "assistant", "A **BALANCE_100%** preview"),
        (CUSTOMER, "lookalike", "user", "A balanceX100X preview"),
        (OTHER, "shared", "user", "Other customer's question"),
        (OTHER, "only-other", "user", "Private conversation"),
    ]:
        engine.append_turn(
            customer_id=customer, conversation_id=conversation, role=role, content=content, origin_tab="invoices"
        )

    def find(q="", **params):
        return client.get(HISTORY, params={"q": q, **params}).json()["conversations"]

    assert client.get(path).json()["title"] == "First question"
    assert [row["conversation_id"] for row in find("FIRST QUESTION")] == ["shared"]
    assert [row["conversation_id"] for row in find("balance_100%")] == ["shared"]
    assert [row["conversation_id"] for row in find("%")] == ["shared"]
    assert [row["conversation_id"] for row in find("_")] == ["shared"]
    saved = client.patch(path, json={"title": "  Échéance à revoir  "})
    assert saved.status_code == 200 and saved.json()["title"] == "Échéance à revoir"
    assert client.get(path).json()["title"] == "Échéance à revoir"
    assert client.get(f"{other}/shared").json()["title"] == "Other customer's question"
    assert client.patch(f"{HISTORY}/only-other", json={"archived": True}).status_code == 404
    assert client.patch(f"{other}/lookalike", json={"title": "Wrong account"}).status_code == 404
    assert not find("Private conversation")
    assert [row["conversation_id"] for row in find("ÉCHÉANCE")] == ["shared"]
    assert not find("First question")
    archived = client.patch(path, json={"archived": True}).json()
    assert archived["archived"] and archived["archived_at"].endswith("Z")
    assert client.patch(path, json={"archived": True}).json() == archived
    assert not find("Échéance")
    (row,) = find("Échéance", include_archived=True)
    assert row["archived"] and row["origin_tab"] == "invoices"
    assert client.get(path).json()["archived"] and len(client.get(path).json()["messages"]) == 2
    assert not client.get(f"{other}/shared").json()["archived"]
    assert client.patch(path, json={"archived": False}).json()["archived_at"] is None
    assert len(find("Échéance")) == 1
    client.patch(path, json={"archived": True})
    assert chat(client, "What do they owe?", "shared").status_code == 200
    assert not client.get(path).json()["archived"] and len(find("Échéance")) == 1


@pytest.mark.parametrize(
    "body",
    [
        {},
        {"title": ""},
        {"title": "   "},
        {"title": "\tTitle"},
        {"title": "Title\u0085text"},
        {"title": "x" * 121},
        {"title": None},
        {"archived": None},
        {"archived": "false"},
        {"origin_tab": "activity"},
    ],
)
def test_history_patch_validation(chat_app_factory, body):
    assert chat_app_factory().patch(f"{HISTORY}/valid", json=body).status_code == 422


def test_history_pagination_boundaries_and_approvals(chat_app_factory):
    client = chat_app_factory()
    engine = client.app.state.copilot_store
    engine.append_turn(
        customer_id=CUSTOMER,
        conversation_id="furthest",
        role="user",
        content="Old id, newer timestamp",
        created_at_utc="2031-04-01T14:00:00Z",
    )
    for i in range(102):
        engine.append_turn(customer_id=CUSTOMER, conversation_id=f"c{i}", role="user", content=f"Question {i}")
    engine.append_turn(customer_id=CUSTOMER, conversation_id="legacy/slash", role="user", content="Hidden")

    def page(**params):
        response = client.get(HISTORY, params=params)
        assert response.status_code == 200
        return [row["conversation_id"] for row in response.json()["conversations"]]

    expected = ["furthest", *(f"c{i}" for i in reversed(range(102)))]
    assert page() == expected[:50]
    assert page(limit=100) + page(limit=100, offset=100) == expected
    assert page(offset=103) == []
    for params in ({"offset": -1}, {"offset": 2**63}, {"limit": 101}, {"limit": 0}):
        assert client.get(HISTORY, params=params).status_code == 422

    title = "Original longer conversation"
    for i in range(104):
        engine.append_turn(
            customer_id=CUSTOMER, conversation_id="long", role="user", content=title if i == 0 else str(i)
        )
    approval = chat(client, REMINDER, "long").json()["pending_approval"]
    path = f"{HISTORY}/long"
    detail = client.get(path).json()
    assert detail["title"] == title and len(detail["messages"]) == 50 and detail["has_more_before"]
    second = client.get(path, params={"before": detail["messages"][0]["message_id"], "limit": 55}).json()
    assert len(second["messages"]) == 55 and second["has_more_before"]
    third = client.get(path, params={"before": second["messages"][0]["message_id"]}).json()
    assert [m["content"] for m in third["messages"]] == [title] and not third["has_more_before"]
    ids = [m["message_id"] for part in (third, second, detail) for m in part["messages"]]
    assert ids == list(range(ids[0], ids[0] + 106))
    empty_page = client.get(path, params={"before": ids[0]}).json()
    assert empty_page["messages"] == [] and not empty_page["has_more_before"]
    for part in (detail, second, third, empty_page):
        assert part["pending_approval"] == approval and part["approvals"] == detail["approvals"]
    assert client.get(f"/api/customers/{OTHER}/conversations/long", params={"before": ids[0]}).status_code == 404
    for params in ({"before": 0}, {"before": 2**63}, {"limit": 101}):
        assert client.get(path, params=params).status_code == 422


def test_conversation_meta_migrates_in_place(fresh_storage):
    from src.main import create_app
    from tests.conftest import make_settings

    cfg = make_settings(fresh_storage)
    with TestClient(create_app(cfg)) as legacy:
        assert chat(legacy, REMINDER, "legacy-meta", origin_tab="invoices").json()["pending_approval"]
        before = legacy.get(f"{HISTORY}/legacy-meta").json()
        # Reconstruct the preceding schema while keeping its export fingerprint and user data.
        with legacy.app.state.copilot_store.db.immediate_transaction() as conn:
            conn.execute("ALTER TABLE conversation_meta DROP COLUMN title")
            conn.execute("ALTER TABLE conversation_meta DROP COLUMN archived_at")
    for attempt in range(2):
        with TestClient(create_app(cfg)) as upgraded:
            db = upgraded.app.state.copilot_store.db
            assert db.archived_path is None
            with db.read_connection() as conn:
                fields = [row["name"] for row in conn.execute("PRAGMA table_info(conversation_meta)")]
                assert fields[-2:] == ["title", "archived_at"]
            detail = upgraded.get(f"{HISTORY}/legacy-meta").json()
            assert detail["title"] == ("Migration title" if attempt else before["title"])
            assert detail["origin_tab"] == "invoices"
            assert detail["messages"] == before["messages"] and detail["pending_approval"] == before["pending_approval"]
            if not attempt:
                assert upgraded.patch(f"{HISTORY}/legacy-meta", json={"title": "Migration title"}).status_code == 200


# --- ARCH-01: approval runs exactly the frozen draft, or nothing ---------------------------------
def _pay_in_runtime(client, invoice_id):
    engine = client.app.state.altpay_engine
    with engine.db.immediate_transaction() as conn:
        engine._record_runtime_payments_in_tx(
            conn,
            canon_cid=CUSTOMER,
            invoice_ids=[invoice_id],
            paid_at_utc="2031-03-31T14:00:00Z",
            source_touch_id="test",
        )


def test_paid_invoice_makes_the_approved_draft_stale(chat_app_factory):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "stale").json()["pending_approval"]
    assert draft["params"]["invoice_numbers"] == ["QL-01702"]
    assert draft["params"]["amount_cents"] == 189381
    _pay_in_runtime(client, draft["params"]["invoice_ids"][0])
    spent_before = client.get("/altpay/budget").json()["spent_cents"]

    body = chat(client, "Approve", "stale").json()
    assert body["actions"] == []  # nothing created, nothing sent
    assert client.get("/altpay/budget").json()["spent_cents"] == spent_before
    assert client.get(f"/api/customers/{CUSTOMER}").json()["oltp"]["payment_links"] == []
    assert "out of date" in body["answer"] and "QL-01702 has been paid in full" in body["answer"]
    # A fresh draft for the current account is offered for a new approval, never executed silently.
    fresh = body["pending_approval"]
    assert fresh is not None and fresh["approval_id"] != draft["approval_id"]
    assert fresh["params"]["invoice_numbers"] == ["QL-01867"]
    approvals = client.get(f"{HISTORY}/stale").json()["approvals"]
    assert [(a["approval_id"], a["status"]) for a in approvals] == [
        (draft["approval_id"], "consumed"),
        (fresh["approval_id"], "issued"),
    ]


def test_changed_fatigue_outcome_makes_the_draft_stale(chat_app_factory):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "fatigue").json()["pending_approval"]
    assert draft["params"]["fatigue"] == "none" and not draft.get("requires_typed_confirmation")
    email = {"customer_id": CUSTOMER, "contact_id": "con_iufrdrca", "body": "Reminder"}
    for _ in range(2):  # two manual touches from the contacts tab after the card was shown
        assert client.post("/altpay/emails", json=email).status_code == 200
    spent_before = client.get("/altpay/budget").json()["spent_cents"]

    body = chat(client, "Approve", "fatigue").json()
    assert body["actions"] == []
    assert client.get("/altpay/budget").json()["spent_cents"] == spent_before
    assert "now it causes a complaint" in body["answer"]
    assert body["pending_approval"]["requires_typed_confirmation"] is True


def test_approval_executes_the_frozen_params(chat_app_factory):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "exact").json()["pending_approval"]
    body = chat(client, "Approve", "exact").json()
    link, email = (a["result"] for a in body["actions"])
    assert link["invoice_ids"] == draft["params"]["invoice_ids"]
    assert link["amount_cents"] == draft["params"]["amount_cents"]
    assert email["touch"]["contact_id"] == draft["params"]["contact_id"]
    assert body["pending_approval"] is None


# --- ARCH-06: only an exact phrase (or the card's approval_id) approves --------------------------
@pytest.mark.parametrize(
    "message", ["yes, but how much will it cost?", "approve it tomorrow", "yes please, after lunch"]
)
def test_hedged_or_partial_yes_never_approves(chat_app_factory, message):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "hedge").json()["pending_approval"]
    body = chat(client, message, "hedge").json()
    assert body["actions"] == []
    assert client.get("/altpay/budget").json()["spent_cents"] == 0
    assert client.get(f"{HISTORY}/hedge").json()["pending_approval"]["approval_id"] == draft["approval_id"]
    if "cost" in message:
        assert "$0.01" in body["answer"] and "still waiting" in body["answer"]


@pytest.mark.parametrize("message", ["Approve", "approve action!", "  YES  ", "Aprovar.", "pode mandar"])
def test_exact_phrases_still_approve(chat_app_factory, message):
    client = chat_app_factory()
    chat(client, REMINDER, "exact-phrase")
    body = chat(client, message, "exact-phrase").json()
    assert [a["tool"] for a in body["actions"]] == ["create_payment_link", "send_email"]


# --- ARCH-17 + JUDGE-A-17: one server-side approval gate -----------------------------------------
EMAIL = {"customer_id": CUSTOMER, "contact_id": "con_iufrdrca", "body": "Reminder"}


def _state(client):
    snap = client.get(f"/altpay/customers/{CUSTOMER}/snapshot").json()
    return snap["runtime_state"]["complaints_count"], client.get("/altpay/budget").json()["spent_cents"]


def _open_draft_id(client, conversation):
    return (client.get(f"{HISTORY}/{conversation}").json()["pending_approval"] or {}).get("approval_id")


@pytest.mark.parametrize(
    "message", ["Approve?", "send it?", "yes?", "Approve, but only if they have not paid", "SEND?"]
)
def test_question_or_condition_is_never_a_decision(chat_app_factory, message):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "hedged").json()["pending_approval"]
    body = chat(client, message, "hedged").json()
    assert body["actions"] == [] and body["pending_approval"] is None
    assert "still waiting" in body["answer"] and "Nothing was sent" in body["answer"]
    assert _state(client) == (0, 0)
    assert _open_draft_id(client, "hedged") == draft["approval_id"]  # same draft, still open, not superseded


def test_plain_approve_of_a_complaint_causing_draft_is_refused_until_send(chat_app_factory):
    client = chat_app_factory()
    for _ in range(2):  # two manual touches: a third one this week is a certain complaint
        assert client.post("/altpay/emails", json=EMAIL).status_code == 200
    drafted = chat(client, REMINDER, "churn-gate").json()
    draft = drafted["pending_approval"]
    assert draft["requires_typed_confirmation"] is True
    assert "type **SEND**" in drafted["answer"]
    before = _state(client)
    assert before == (0, 2)

    for message in ("Approve", "yes", "go ahead"):
        refused = chat(client, message, "churn-gate").json()
        assert refused["actions"] == [] and "Not sent" in refused["answer"] and "Type **SEND**" in refused["answer"]
        assert refused["open_approval"]["approval_id"] == draft["approval_id"]
        assert _state(client) == before  # no complaint, no charge
    assert chat(client, "send it?", "churn-gate").json()["actions"] == []
    assert _open_draft_id(client, "churn-gate") == draft["approval_id"]  # unclaimed

    sent = chat(client, "SEND", "churn-gate").json()
    assert [a["tool"] for a in sent["actions"]] == ["create_payment_link", "send_email"]
    assert sent["actions"][1]["result"]["touch"]["outcome"] == "complaint"
    assert _state(client) == (1, 3)
    assert _open_draft_id(client, "churn-gate") is None


def test_card_approval_of_a_complaint_causing_draft_needs_send_too(chat_app_factory):
    client = chat_app_factory()
    for _ in range(2):
        client.post("/altpay/emails", json=EMAIL)
    draft = chat(client, REMINDER, "card-gate").json()["pending_approval"]
    target = {"approval_id": draft["approval_id"], "require_approval_target": True}
    refused = chat(client, "Approve", "card-gate", **target)
    assert refused.status_code == 200 and refused.json()["actions"] == []
    assert _state(client) == (0, 2) and _open_draft_id(client, "card-gate") == draft["approval_id"]
    sent = chat(client, "SEND", "card-gate", **target).json()
    assert [a["tool"] for a in sent["actions"]] == ["create_payment_link", "send_email"]
    assert _state(client) == (1, 3)


def test_send_also_approves_an_ordinary_draft(chat_app_factory):
    client = chat_app_factory()
    chat(client, REMINDER, "send-ok")
    assert [a["tool"] for a in chat(client, "send", "send-ok").json()["actions"]] == [
        "create_payment_link",
        "send_email",
    ]


def test_jev_natural_language_approval_of_a_complaint_causing_draft_needs_send(jev_workspace):
    client, _ = jev_workspace
    for _ in range(2):
        client.post("/altpay/emails", json=EMAIL)
    draft = chat(client, REMINDER, "jev-send").json()["pending_approval"]
    refused = chat(client, "go ahead with that", "jev-send").json()  # Jev reads it as an approval
    assert refused["actions"] == [] and "Type **SEND**" in refused["answer"]
    assert _open_draft_id(client, "jev-send") == draft["approval_id"]
    complaints, _ = _state(client)
    assert complaints == 0


# --- ARCH-18: the draft-cost detour answers only questions about the draft ------------------------
@pytest.mark.parametrize(
    "question, expected",
    [
        ("How much does an outbound call cost?", "$2.00"),
        ("How much does an SMS cost?", "$0.05"),
    ],
)
def test_general_cost_question_with_a_draft_open_gets_the_policy_answer(chat_app_factory, question, expected):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "cost").json()["pending_approval"]
    body = chat(client, question, "cost").json()
    assert expected in body["answer"] and "The pending draft" not in body["answer"]
    assert "still pending" in body["answer"]
    assert body["actions"] == [] and _open_draft_id(client, "cost") == draft["approval_id"]


@pytest.mark.parametrize("question", ["How much will it cost?", "yes, but how much?", "What does this reminder cost?"])
def test_cost_question_about_the_draft_gets_the_draft_cost(chat_app_factory, question):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "draft-cost").json()["pending_approval"]
    body = chat(client, question, "draft-cost").json()
    assert "The pending draft" in body["answer"] and "$0.01" in body["answer"]
    assert _open_draft_id(client, "draft-cost") == draft["approval_id"]


# --- JUDGE-A-20: a message scheduled into next week is judged by next week's touches --------------
def test_message_scheduled_next_week_counts_next_weeks_touches(chat_app_factory):
    client = chat_app_factory()
    for _ in range(2):  # this week is full: a send now would complain
        client.post("/altpay/emails", json=EMAIL)
    agent = client.app.state.collections_agent
    from src.copilot.routing import understand
    from src.copilot.tools import ToolContext

    ctx = agent._retriever.retrieve(CUSTOMER, "schedule")
    tctx = ToolContext(ctx=ctx, altpay=agent._engine, frame=understand("schedule"), history=[])
    answer, draft = agent._tools.stage_write_tool(
        tctx, "schedule_message", prefer_channel="email", send_at_utc="2031-04-08T15:00:00Z"
    )
    assert draft["params"]["touch_week"] == {"week_start": "2031-04-07", "manual_touches": 0, "current": False}
    assert draft["params"]["fatigue"] == "none" and not draft["warnings"]
    _, now = agent._tools.stage_write_tool(
        tctx, "schedule_message", prefer_channel="email", send_at_utc="2031-04-01T15:00:00Z"
    )
    assert now["params"]["fatigue"] == "complaint" and now["params"]["touch_week"]["current"] is True


# --- JUDGE-A-retry: a retried turn returns the stored answer, never runs or charges twice ---------
def _spent(client):
    return client.get("/altpay/budget").json()["spent_cents"]


def test_retry_of_a_lost_turn_returns_the_stored_answer(chat_app_factory):
    client = chat_app_factory()
    first = chat(client, REMINDER, "conv_retry_1", client_request_id="turn-0001-abcd").json()
    draft = first["pending_approval"]
    again = chat(client, REMINDER, "conv_retry_1", client_request_id="turn-0001-abcd").json()
    assert again["replayed"] is True and again["answer"] == first["answer"]
    assert again["pending_approval"]["approval_id"] == draft["approval_id"]  # same draft, not superseded
    detail = client.get(f"{HISTORY}/conv_retry_1").json()
    assert len(detail["messages"]) == 2 and [a["status"] for a in detail["approvals"]] == ["issued"]

    approved = chat(client, "Approve", "conv_retry_1", client_request_id="turn-0002-abcd").json()
    assert [a["tool"] for a in approved["actions"]] == ["create_payment_link", "send_email"]
    spent = _spent(client)
    retried = chat(client, "Approve", "conv_retry_1", client_request_id="turn-0002-abcd")
    assert retried.status_code == 200 and retried.json()["replayed"] is True
    assert [a["tool"] for a in retried.json()["actions"]] == ["create_payment_link", "send_email"]
    assert _spent(client) == spent and len(client.get(f"{HISTORY}/conv_retry_1").json()["messages"]) == 4
    reused = chat(client, "What is their balance?", "conv_retry_1", client_request_id="turn-0002-abcd")
    assert reused.status_code == 409
    assert chat(client, "Hi", "conv_retry_1", client_request_id="bad id!").status_code == 422


def test_retry_never_bills_model_time_twice(jev_workspace):
    client, calls = jev_workspace
    first = chat(client, "What is their balance?", "conv_retry_jev", client_request_id="turn-jev-0001").json()
    assert first["model_cost_cents"] == 50 and _spent(client) == 50
    again = chat(client, "What is their balance?", "conv_retry_jev", client_request_id="turn-jev-0001").json()
    assert again["replayed"] is True and again["model_cost_cents"] == 0
    assert _spent(client) == 50 and calls == ["What is their balance?"]


def test_ui_retry_reuses_the_turn_ids():
    from pathlib import Path

    view = (Path(__file__).resolve().parent.parent.parent / "src/copilot/ui/js/views/conversation.js").read_text()
    assert "client_request_id: turn.clientRequestId" in view and "conversation_id: turn.conversationId" in view
    assert "send(retryTurn.text, retryTurn.approvalId, retryTurn)" in view  # the card retries too (JUDGE-A-25)
    assert "error.status === 409 && Boolean(error.retryAfter)" in view  # a turn still running can be retried


# --- Phase 2B: approval execution state machine, safe retry, concurrency, and inbox ---------------
APPROVALS = f"/api/customers/{CUSTOMER}/approvals"


def _manual_touches(client, customer=CUSTOMER):
    snap = client.get(f"/altpay/customers/{customer}/snapshot").json()
    return [t for t in snap["touch_events"] if not t["is_historical"]]


def test_injected_failure_after_side_effect_recorded_then_retry_never_doubles(chat_app_factory, monkeypatch):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "retry-after-touch").json()["pending_approval"]
    aid = draft["approval_id"]
    engine = client.app.state.altpay_engine
    real_deliver = engine.deliver_payment_link
    calls = 0

    def fail_after_commit(**kwargs):
        nonlocal calls
        calls += 1
        res = real_deliver(**kwargs)
        if calls == 1:
            raise RuntimeError("injected crash after AltPay recorded the email touch")
        return res

    monkeypatch.setattr(engine, "deliver_payment_link", fail_after_commit)

    # First attempt: send_email committed the touch & budget debit, then crashed before complete_approval.
    first = chat(client, "Approve", "retry-after-touch", approval_id=aid)
    assert first.status_code == 200
    assert first.json()["actions"] == []
    assert "injected crash after AltPay recorded the email touch" in first.json()["answer"]
    assert len(_manual_touches(client)) == 1
    assert _spent(client) == 1

    detail_failed = client.get(f"{HISTORY}/retry-after-touch").json()
    assert detail_failed["approval"]["approval_id"] == aid
    assert detail_failed["approval"]["state"] == "failed"
    assert "injected crash" in detail_failed["approval"]["last_error"]
    assert detail_failed["approval"]["attempt_count"] == 1

    # Retry: reuses frozen params and idempotency_key=f"apr_{aid}", replays touch without a second charge.
    retried = chat(client, "Approve", "retry-after-touch", approval_id=aid)
    assert retried.status_code == 200
    actions = retried.json()["actions"]
    assert [a["tool"] for a in actions] == ["create_payment_link", "send_email"]
    assert actions[0]["result"]["idempotent_replay"] is True
    assert actions[1]["result"]["idempotent_replay"] is True
    assert actions[1]["result"]["touch"]["idempotency_key"] == f"apr_{aid}"
    assert len(_manual_touches(client)) == 1
    assert _spent(client) == 1

    detail_done = client.get(f"{HISTORY}/retry-after-touch").json()
    assert detail_done["pending_approval"] is None
    assert detail_done["approval"]["state"] == "consumed"
    assert detail_done["approval"]["last_error"] is None
    assert detail_done["approval"]["attempt_count"] == 2


def test_failure_before_any_side_effect_then_retry_records_one_touch(chat_app_factory, monkeypatch):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "retry-before-touch").json()["pending_approval"]
    aid = draft["approval_id"]
    engine = client.app.state.altpay_engine
    real_deliver = engine.deliver_payment_link
    calls = 0

    def fail_before_commit(**kwargs):
        nonlocal calls
        calls += 1
        if calls == 1:
            raise RuntimeError("transient connection failure before send")
        return real_deliver(**kwargs)

    monkeypatch.setattr(engine, "deliver_payment_link", fail_before_commit)

    first = chat(client, "Approve", "retry-before-touch", approval_id=aid)
    assert first.status_code == 200 and first.json()["actions"] == []
    assert len(_manual_touches(client)) == 0 and _spent(client) == 0
    detail = client.get(f"{HISTORY}/retry-before-touch").json()
    assert detail["approval"]["state"] == "failed"
    assert detail["approval"]["last_error"] == "transient connection failure before send"
    assert detail["approval"]["attempt_count"] == 1

    retried = chat(client, "Approve", "retry-before-touch", approval_id=aid)
    assert retried.status_code == 200
    assert [a["tool"] for a in retried.json()["actions"]] == ["create_payment_link", "send_email"]
    touches = _manual_touches(client)
    assert len(touches) == 1 and touches[0]["idempotency_key"] == f"apr_{aid}"
    assert _spent(client) == 1
    after = client.get(f"{HISTORY}/retry-before-touch").json()
    assert after["approval"]["state"] == "consumed" and after["approval"]["attempt_count"] == 2


def test_multi_step_schedule_and_plan_thread_idempotency_key_on_retry(chat_app_factory, monkeypatch):
    client = chat_app_factory()
    engine = client.app.state.altpay_engine

    # 1. Multi-step schedule_message (create_payment_link + schedule_message)
    sched_draft = chat(client, "Schedule an email reminder for tomorrow.", "retry-sched").json()["pending_approval"]
    sched_aid = sched_draft["approval_id"]
    real_schedule = engine.deliver_payment_link  # link + scheduled message, one command (ARCH-20)
    sched_calls = 0

    def fail_after_schedule(**kwargs):
        nonlocal sched_calls
        sched_calls += 1
        res = real_schedule(**kwargs)
        if sched_calls == 1:
            raise RuntimeError("crash after schedule_message committed")
        return res

    monkeypatch.setattr(engine, "deliver_payment_link", fail_after_schedule)
    assert chat(client, "Approve", "retry-sched", approval_id=sched_aid).json()["actions"] == []
    snap1 = client.get(f"/altpay/customers/{CUSTOMER}/snapshot").json()
    assert len(snap1["scheduled_messages"]) == 1
    assert snap1["scheduled_messages"][0]["idempotency_key"] == f"apr_{sched_aid}"

    retry_sched = chat(client, "Approve", "retry-sched", approval_id=sched_aid).json()
    assert [a["tool"] for a in retry_sched["actions"]] == ["create_payment_link", "schedule_message"]
    assert retry_sched["actions"][1]["result"]["idempotent_replay"] is True
    snap2 = client.get(f"/altpay/customers/{CUSTOMER}/snapshot").json()
    assert len(snap2["scheduled_messages"]) == 1

    # 2. Multi-step propose_payment_plan (create_payment_plan + send_email)
    plan_draft = chat(client, "Propose a 2-instalment payment plan for all open invoices", "retry-plan").json()[
        "pending_approval"
    ]
    plan_aid = plan_draft["approval_id"]
    real_send_email = engine.send_email
    plan_email_calls = 0

    def fail_after_plan_email(**kwargs):
        nonlocal plan_email_calls
        plan_email_calls += 1
        res = real_send_email(**kwargs)
        if plan_email_calls == 1:
            raise RuntimeError("crash after plan delivery email")
        return res

    monkeypatch.setattr(engine, "send_email", fail_after_plan_email)
    assert chat(client, "Approve", "retry-plan", approval_id=plan_aid).json()["actions"] == []
    assert _spent(client) == 1
    retry_plan = chat(client, "Approve", "retry-plan", approval_id=plan_aid).json()
    assert [a["tool"] for a in retry_plan["actions"]] == ["propose_payment_plan", "send_email"]
    assert retry_plan["actions"][0]["result"]["idempotent_replay"] is True
    assert retry_plan["actions"][1]["result"]["idempotent_replay"] is True
    assert _spent(client) == 1
    assert len(client.get(f"/altpay/customers/{CUSTOMER}/snapshot").json()["payment_plans"]) == 1


def test_concurrent_double_approve_executes_once_and_loser_gets_409(chat_app_factory, monkeypatch):
    import threading

    client = chat_app_factory()
    draft = chat(client, REMINDER, "concurrent-approve").json()["pending_approval"]
    aid = draft["approval_id"]
    engine = client.app.state.altpay_engine
    real_deliver = engine.deliver_payment_link
    entered = threading.Event()
    proceed = threading.Event()

    def slow_deliver(**kwargs):
        entered.set()
        proceed.wait(timeout=5.0)
        return real_deliver(**kwargs)

    monkeypatch.setattr(engine, "deliver_payment_link", slow_deliver)

    results = []

    def worker():
        thread_client = TestClient(client.app)
        resp = chat(thread_client, "Approve", "concurrent-approve", approval_id=aid)
        results.append((resp.status_code, resp.json()))

    t1 = threading.Thread(target=worker)
    t2 = threading.Thread(target=worker)
    t1.start()
    assert entered.wait(timeout=5.0)
    t2.start()
    t2.join(timeout=5.0)
    proceed.set()
    t1.join(timeout=5.0)

    statuses = sorted(code for code, _ in results)
    assert statuses == [200, 409]
    winner = next(body for code, body in results if code == 200)
    assert [a["tool"] for a in winner["actions"]] == ["create_payment_link", "send_email"]
    assert len(_manual_touches(client)) == 1
    assert _spent(client) == 1


def test_crash_between_claimed_and_succeeded_recovers_after_lease_or_startup(fresh_storage):
    from src.main import create_app
    from tests.conftest import make_settings

    cfg = make_settings(fresh_storage)
    with TestClient(create_app(cfg, force_reset_oltp=True)) as client:
        draft = chat(client, REMINDER, "crashed-claim").json()["pending_approval"]
        aid = draft["approval_id"]
        store = client.app.state.copilot_store

        # Simulate a process that appended 'claimed' and died before running complete_approval or fail_approval.
        claimed = store.claim_approval(customer_id=CUSTOMER, conversation_id="crashed-claim", approval_id=aid)
        assert claimed["state"] == "executing" and claimed["attempt_count"] == 1
        # While the lease is live, a second claim or retry is refused with 409.
        assert chat(client, "Approve", "crashed-claim", approval_id=aid).status_code == 409
        with pytest.raises(Exception) as exc_info:
            store.retry_approval(customer_id=CUSTOMER, conversation_id="crashed-claim", approval_id=aid)
        assert getattr(exc_info.value, "status_code", None) == 409

        # Expire the bounded 30s lease by advancing the virtual clock >= 30s (or wall-clock lease).
        client.post("/altpay/clock", json={"advance_hours": 0.05})
        detail = client.get(f"{HISTORY}/crashed-claim").json()
        assert detail["approval"]["state"] == "failed"
        assert "lease expired" in detail["approval"]["last_error"]

        # Now the collector can retry and complete the approval cleanly.
        recovered = chat(client, "Approve", "crashed-claim", approval_id=aid)
        assert recovered.status_code == 200
        assert [a["tool"] for a in recovered.json()["actions"]] == ["create_payment_link", "send_email"]
        detail_after = client.get(f"{HISTORY}/crashed-claim").json()
        assert detail_after["approval"]["state"] == "consumed"
        assert detail_after["approval"]["attempt_count"] == 2
        assert _spent(client) == 1

        # Also prove startup reconciliation: a claim left open when the process restarts is reconciled to 'failed'.
        draft2 = chat(client, REMINDER, "crashed-startup").json()["pending_approval"]
        aid2 = draft2["approval_id"]
        store.claim_approval(customer_id=CUSTOMER, conversation_id="crashed-startup", approval_id=aid2)

    with TestClient(create_app(cfg, force_reset_oltp=False)) as restarted:
        detail2 = restarted.get(f"{HISTORY}/crashed-startup").json()
        assert detail2["approval"]["state"] == "failed"
        assert "interrupted before completion" in detail2["approval"]["last_error"]
        done2 = chat(restarted, "Approve", "crashed-startup", approval_id=aid2)
        assert done2.status_code == 200
        assert [a["tool"] for a in done2.json()["actions"]] == ["create_payment_link", "send_email"]
        assert restarted.get(f"{HISTORY}/crashed-startup").json()["approval"]["state"] == "consumed"


def test_reject_after_failure_is_terminal_and_refuses_retry(chat_app_factory, monkeypatch):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "reject-after-fail").json()["pending_approval"]
    aid = draft["approval_id"]
    engine = client.app.state.altpay_engine
    store = client.app.state.copilot_store
    real_deliver = engine.deliver_payment_link
    monkeypatch.setattr(engine, "deliver_payment_link", lambda **_kw: (_ for _ in ()).throw(RuntimeError("smtp down")))

    assert chat(client, "Approve", "reject-after-fail", approval_id=aid).json()["actions"] == []
    assert client.get(f"{HISTORY}/reject-after-fail").json()["approval"]["state"] == "failed"

    monkeypatch.setattr(engine, "deliver_payment_link", real_deliver)
    rejected = chat(client, "Reject", "reject-after-fail", approval_id=aid)
    assert rejected.status_code == 200 and "Cancelled" in rejected.json()["answer"]
    detail = client.get(f"{HISTORY}/reject-after-fail").json()
    assert detail["pending_approval"] is None
    assert detail["approval"]["state"] == "rejected"

    # Retrying after rejection is refused with 409 and sends nothing.
    assert chat(client, "Approve", "reject-after-fail", approval_id=aid).status_code == 409
    with pytest.raises(Exception) as exc_info:
        store.retry_approval(customer_id=CUSTOMER, conversation_id="reject-after-fail", approval_id=aid)
    assert getattr(exc_info.value, "status_code", None) == 409
    assert _spent(client) == 0


def test_a_failed_draft_is_kept_until_decided_never_superseded(chat_app_factory, monkeypatch):
    """ARCH-39 (was: a new request superseded the failed draft): a failed draft stays retryable until the
    collector decides it; a new request says so instead of replacing it. Once rejected, it can no longer be
    approved or retried, and the new request drafts."""
    client = chat_app_factory()
    first = chat(client, REMINDER, "supersede-failed").json()["pending_approval"]
    first_id = first["approval_id"]
    engine = client.app.state.altpay_engine
    store = client.app.state.copilot_store
    real_deliver = engine.deliver_payment_link
    monkeypatch.setattr(
        engine, "deliver_payment_link", lambda **_kw: (_ for _ in ()).throw(RuntimeError("first attempt failed"))
    )

    assert chat(client, "Approve", "supersede-failed", approval_id=first_id).json()["actions"] == []
    assert client.get(f"{HISTORY}/supersede-failed").json()["approval"]["state"] == "failed"

    monkeypatch.setattr(engine, "deliver_payment_link", real_deliver)
    plan_request = "Propose a 2-instalment payment plan for all open invoices"
    kept = chat(client, plan_request, "supersede-failed").json()
    assert kept["pending_approval"] is None and "Nothing new was drafted" in kept["answer"]
    assert "Try again" in kept["answer"] and kept["open_approval"]["approval_id"] == first_id
    assert client.get(f"{HISTORY}/supersede-failed").json()["approval"]["state"] == "failed"  # still retryable

    assert chat(client, "Reject", "supersede-failed", approval_id=first_id).status_code == 200
    second = chat(client, plan_request, "supersede-failed").json()["pending_approval"]
    assert second is not None and second["approval_id"] != first_id
    detail = client.get(f"{HISTORY}/supersede-failed").json()
    assert [(a["approval_id"], a["state"]) for a in detail["approvals"]] == [
        (first_id, "rejected"),
        (second["approval_id"], "open"),
    ]
    # The rejected failed draft can no longer be retried or approved.
    assert chat(client, "Approve", "supersede-failed", approval_id=first_id).status_code == 409
    with pytest.raises(Exception) as exc_info:
        store.retry_approval(customer_id=CUSTOMER, conversation_id="supersede-failed", approval_id=first_id)
    assert getattr(exc_info.value, "status_code", None) == 409


def test_approval_inbox_filters_pagination_tenant_isolation_and_foreign_claims(chat_app_factory, monkeypatch):
    client = chat_app_factory()
    engine = client.app.state.altpay_engine
    store = client.app.state.copilot_store

    # 1. Stage 3 drafts in different conversations for CUSTOMER: one consumed, one failed, one open.
    d_done = chat(client, REMINDER, "inbox-done").json()["pending_approval"]["approval_id"]
    assert chat(client, "Approve", "inbox-done", approval_id=d_done).status_code == 200

    d_fail = chat(client, REMINDER, "inbox-fail").json()["pending_approval"]["approval_id"]
    real_deliver = engine.deliver_payment_link
    monkeypatch.setattr(
        engine, "deliver_payment_link", lambda **_kw: (_ for _ in ()).throw(RuntimeError("gateway timeout"))
    )
    assert chat(client, "Approve", "inbox-fail", approval_id=d_fail).json()["actions"] == []
    monkeypatch.setattr(engine, "deliver_payment_link", real_deliver)

    d_open = chat(client, "Propose a 2-instalment payment plan for all open invoices", "inbox-open").json()[
        "pending_approval"
    ]["approval_id"]

    # Other customer's draft must never appear in CUSTOMER's inbox.
    other_draft = chat(client, REMINDER, "other-conv", customer=OTHER).json()["pending_approval"]["approval_id"]

    open_rows = client.get(APPROVALS, params={"state": "open"}).json()["approvals"]
    assert [r["approval_id"] for r in open_rows] == [d_open]
    assert open_rows[0]["state"] == "open" and open_rows[0]["conversation_id"] == "inbox-open"
    assert open_rows[0]["cost_label"] == "$0.01" and open_rows[0]["attempt_count"] == 0

    failed_rows = client.get(APPROVALS, params={"state": "failed"}).json()["approvals"]
    assert [r["approval_id"] for r in failed_rows] == [d_fail]
    assert failed_rows[0]["state"] == "failed" and failed_rows[0]["last_error"] == "gateway timeout"
    assert failed_rows[0]["attempt_count"] == 1

    recent_rows = client.get(APPROVALS, params={"state": "recent"}).json()["approvals"]
    assert [r["approval_id"] for r in recent_rows] == [d_open, d_fail, d_done]
    assert [r["state"] for r in recent_rows] == ["open", "failed", "consumed"]

    # Pagination
    page1 = client.get(APPROVALS, params={"state": "recent", "limit": 2, "offset": 0}).json()["approvals"]
    page2 = client.get(APPROVALS, params={"state": "recent", "limit": 2, "offset": 2}).json()["approvals"]
    assert [r["approval_id"] for r in page1] == [d_open, d_fail]
    assert [r["approval_id"] for r in page2] == [d_done]
    assert client.get(APPROVALS, params={"state": "recent", "limit": 2, "offset": 10}).json()["approvals"] == []

    for bad_params in ({"state": "unknown"}, {"limit": 0}, {"limit": 101}, {"offset": -1}):
        assert client.get(APPROVALS, params=bad_params).status_code == 422
    assert client.get("/api/customers/cus_nonexistent/approvals").status_code == 404

    # Tenant isolation on inbox and claims
    other_inbox = client.get(f"/api/customers/{OTHER}/approvals", params={"state": "open"}).json()["approvals"]
    assert [r["approval_id"] for r in other_inbox] == [other_draft]

    # Foreign / unknown approval_id claims return 404/409, never 500
    for fn in (
        lambda: store.claim_approval(customer_id=CUSTOMER, conversation_id="inbox-open", approval_id=other_draft),
        lambda: store.claim_approval(customer_id=OTHER, conversation_id="inbox-open", approval_id=d_open),
        lambda: store.claim_approval(customer_id=CUSTOMER, conversation_id="wrong-conv", approval_id=d_open),
        lambda: store.claim_approval(customer_id=CUSTOMER, conversation_id="inbox-open", approval_id="apr_unknown999"),
        lambda: store.claim_approval(customer_id=CUSTOMER, conversation_id="inbox-open", approval_id=""),
        lambda: store.retry_approval(customer_id=CUSTOMER, conversation_id="inbox-open", approval_id=d_open),
        lambda: store.complete_approval(customer_id=CUSTOMER, conversation_id="inbox-open", approval_id=d_open),
        lambda: store.fail_approval(
            customer_id=CUSTOMER, conversation_id="inbox-open", approval_id=d_open, error="err"
        ),
    ):
        with pytest.raises(Exception) as exc_info:
            fn()
        assert getattr(exc_info.value, "status_code", None) in {404, 409}


def test_toolbox_approvals_security_and_in_place_migration(fresh_storage, monkeypatch):
    from altpay.app import create_toolbox_app
    from altpay.client import AltPayClient
    from src.main import create_app
    from tests.conftest import make_settings

    monkeypatch.setenv("ALTPAY_INTERNAL_TOKEN", "test-approvals-token")
    cfg = make_settings(fresh_storage)
    with TestClient(create_toolbox_app(cfg, force_reset_oltp=True)) as toolbox:
        # The toolbox has no approval route at all (ARCH-10: the ledger is the copilot's): 404 with or
        # without the token, so no HTTP client can issue, claim or resolve a draft there.
        for method, path, body in (
            ("GET", f"/altpay/approvals/{CUSTOMER}", None),
            ("GET", f"/altpay/approvals/{CUSTOMER}/c1", None),
            ("POST", f"/altpay/approvals/{CUSTOMER}/c1", {"pending_approval": {}}),
            ("POST", f"/altpay/approvals/{CUSTOMER}/c1/apr_1/claim", None),
            ("POST", f"/altpay/approvals/{CUSTOMER}/c1/apr_1/complete", None),
            ("POST", f"/altpay/approvals/{CUSTOMER}/c1/apr_1/fail", {"error": "boom"}),
            ("POST", f"/altpay/approvals/{CUSTOMER}/c1/apr_1/retry", None),
            ("POST", f"/altpay/approvals/{CUSTOMER}/c1/apr_1/reject", None),
        ):
            assert toolbox.request(method, path, json=body).status_code == 404, (method, path)
            assert (
                toolbox.request(
                    method, path, json=body, headers={"X-AltPay-Internal-Token": "test-approvals-token"}
                ).status_code
                == 404
            )

        remote = AltPayClient(http_client=toolbox, internal_token_value="test-approvals-token")
        with TestClient(create_app(cfg, altpay_client=remote)) as client:
            draft = chat(client, REMINDER, "remote-apr").json()["pending_approval"]
            aid = draft["approval_id"]
            # Browser reaches inbox through /api/..., never through /altpay/approvals/* proxy (403)
            inbox = client.get(APPROVALS, params={"state": "open"})
            assert inbox.status_code == 200 and [a["approval_id"] for a in inbox.json()["approvals"]] == [aid]
            for method, path, body in (
                ("GET", f"/altpay/approvals/{CUSTOMER}", None),
                ("POST", f"/altpay/approvals/{CUSTOMER}/remote-apr/{aid}/claim", None),
                ("POST", f"/altpay/approvals/{CUSTOMER}/remote-apr/{aid}/complete", None),
                ("POST", f"/altpay/approvals/{CUSTOMER}/remote-apr/{aid}/fail", {"error": "boom"}),
                ("POST", f"/altpay/approvals/{CUSTOMER}/remote-apr/{aid}/retry", None),
            ):
                assert client.request(method, path, json=body).status_code == 403, (method, path)

            # Drop approval_attempts to simulate upgrading an older copilot.db in place without resetting data.
            store = client.app.state.copilot_store
            with store.db.immediate_transaction() as conn:
                conn.execute("DROP TABLE approval_attempts")
            store.db._initialized = False
            store.initialize(force_reset=False)
            assert store.db.archived_path is None
            assert [a["approval_id"] for a in client.get(APPROVALS, params={"state": "open"}).json()["approvals"]] == [
                aid
            ]
            assert chat(client, "Approve", "remote-apr", approval_id=aid).status_code == 200
            assert client.get(f"{HISTORY}/remote-apr").json()["approval"]["state"] == "consumed"


# --- ARCH-21 / JUDGE-A-24 / JUDGE-A-25: the turn is claimed atomically, before any effect ---------
def test_concurrent_duplicates_run_once_and_charge_once(chat_app_factory, monkeypatch):
    import threading

    client = chat_app_factory(enable_test_hooks=True)
    agent = client.app.state.collections_agent
    retrieve = agent._retriever.retrieve
    loser_answered = threading.Event()

    def held_retrieve(*args, **kwargs):
        # The copy that won the claim waits here until the other copy has been answered.
        assert loser_answered.wait(10)
        return retrieve(*args, **kwargs)

    monkeypatch.setattr(agent._retriever, "retrieve", held_retrieve)
    barrier = threading.Barrier(2)
    results = []

    def post():
        barrier.wait()
        res = client.post(
            "/chat",
            headers={"X-Customer-Id": CUSTOMER, "X-Simulate-Model-Seconds": "3"},
            json={
                "message": "What is their balance?",
                "conversation_id": "conv_race",
                "client_request_id": "turn-race-0001",
            },
        )
        results.append(res)
        if res.status_code == 409:
            loser_answered.set()

    threads = [threading.Thread(target=post) for _ in range(2)]
    for t in threads:
        t.start()
    for t in threads:
        t.join(15)
    statuses = sorted(r.status_code for r in results)
    assert statuses == [200, 409]
    busy = next(r for r in results if r.status_code == 409)
    assert "still being processed" in busy.json()["detail"] and busy.headers["Retry-After"] == "2"
    assert _spent(client) == 50  # one model debit, not two
    assert len(client.get(f"{HISTORY}/conv_race").json()["messages"]) == 2  # one history pair
    monkeypatch.setattr(agent._retriever, "retrieve", retrieve)
    again = client.post(
        "/chat",
        headers={"X-Customer-Id": CUSTOMER, "X-Simulate-Model-Seconds": "3"},
        json={
            "message": "What is their balance?",
            "conversation_id": "conv_race",
            "client_request_id": "turn-race-0001",
        },
    ).json()
    assert again["replayed"] is True and again["model_cost_cents"] == 0 and _spent(client) == 50


def test_retry_is_found_after_many_later_turns(chat_app_factory):
    client = chat_app_factory(enable_test_hooks=True)
    headers = {"X-Customer-Id": CUSTOMER, "X-Simulate-Model-Seconds": "3"}
    body = {"message": "What is their balance?", "conversation_id": "conv_long", "client_request_id": "turn-long-0001"}
    first = client.post("/chat", headers=headers, json=body).json()
    for i in range(12):
        assert chat(client, f"Which overdue invoice is oldest? ({i})", "conv_long").status_code == 200
    spent = _spent(client)
    again = client.post("/chat", headers=headers, json=body).json()
    assert again["replayed"] is True and again["answer"] == first["answer"]
    assert _spent(client) == spent and len(client.get(f"{HISTORY}/conv_long").json()["messages"]) == 26


def test_card_approval_retry_returns_the_stored_result(chat_app_factory):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "conv_card_retry").json()["pending_approval"]
    card = {"approval_id": draft["approval_id"], "require_approval_target": True, "client_request_id": "turn-card-0001"}
    first = chat(client, "Approve", "conv_card_retry", **card)
    assert [a["tool"] for a in first.json()["actions"]] == ["create_payment_link", "send_email"]
    spent = _spent(client)
    # The response was lost; the card retries the same request after its draft was consumed.
    again = chat(client, "Approve", "conv_card_retry", **card)
    assert again.status_code == 200 and again.json()["replayed"] is True
    assert again.json()["actions"] == first.json()["actions"] and again.json()["answer"] == first.json()["answer"]
    assert _spent(client) == spent and len(client.get(f"{HISTORY}/conv_card_retry").json()["messages"]) == 4
    # Another request id for the consumed draft is still refused.
    assert (
        chat(client, "Approve", "conv_card_retry", **{**card, "client_request_id": "turn-card-0002"}).status_code == 409
    )


def test_a_failed_turn_frees_its_request_id(chat_app_factory):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "conv_fail").json()["pending_approval"]
    stale = {"approval_id": "apr_not_open", "require_approval_target": True, "client_request_id": "turn-fail-0001"}
    assert chat(client, "Approve", "conv_fail", **stale).status_code == 409
    fixed = {**stale, "approval_id": draft["approval_id"]}
    # Same id, same message, now valid: it runs (the refused attempt stored nothing for that id).
    assert chat(client, "Approve", "conv_fail", **fixed).status_code == 200


# --- ARCH-22 / JUDGE-A-23: a cost or how-to question is answered, never drafted ------------------
COST_QUESTIONS = [
    ("What does it cost to set up a payment plan?", "Payment Plan"),
    ("How much does it cost to create a payment plan?", "Payment Plan"),
    ("What's the price of a payment plan?", "Payment Plan"),
    ("Is there a fee to offer Auto-Pay?", "Auto-Pay enrollment"),
    ("How much would a call cost?", "$2.00"),
    ("How much is an SMS?", "$0.05"),
    ("What does sending a payment link cost?", "Payment Link"),
    ("Quanto custa um plano de pagamento?", "Payment Plan"),
    ("Quanto custa uma ligação?", "$2.00"),
    ("Qual o custo de enviar um link de pagamento?", "Payment Link"),
]


def _approval_events(client, conversation):
    return [(a["approval_id"], a["status"]) for a in client.get(f"{HISTORY}/{conversation}").json()["approvals"]]


@pytest.mark.parametrize("question, expected", COST_QUESTIONS)
def test_cost_question_with_a_draft_open_leaves_the_draft_untouched(chat_app_factory, question, expected):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "conv_costq").json()["pending_approval"]
    body = chat(client, question, "conv_costq").json()
    assert expected in body["answer"] and "Draft for your approval" not in body["answer"]
    assert body["pending_approval"] is None and body["actions"] == []
    assert body["open_approval"]["approval_id"] == draft["approval_id"]
    assert _approval_events(client, "conv_costq") == [(draft["approval_id"], "issued")]  # not superseded
    assert "still pending" in body["answer"] and "reply **Approve**" in body["answer"]
    assert _spent(client) == 0


@pytest.mark.parametrize("question, expected", COST_QUESTIONS[:4] + COST_QUESTIONS[7:8])
def test_cost_question_without_a_draft_drafts_nothing(chat_app_factory, question, expected):
    client = chat_app_factory()
    body = chat(client, question, "conv_costq_none").json()
    assert expected in body["answer"] and body["pending_approval"] is None and body["open_approval"] is None


@pytest.mark.parametrize(
    "request_text, tool",
    [
        ("Set up a payment plan for them", "propose_payment_plan"),
        ("Can you set up a payment plan?", "propose_payment_plan"),
        ("Send them a reminder, how much will it cost?", "send_payment_link_reminder"),
    ],
)
def test_genuine_requests_still_draft(chat_app_factory, request_text, tool):
    client = chat_app_factory()
    assert chat(client, request_text, "conv_req").json()["pending_approval"]["tool"] == tool


# --- ARCH-23: "the call" while the draft is an email is a question about calls --------------------
@pytest.mark.parametrize(
    "question, price", [("How much will the call cost?", "$2.00"), ("And the SMS, how much?", "$0.05")]
)
def test_cost_of_another_mechanism_names_the_drafts_channel(chat_app_factory, question, price):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "conv_other_mech").json()["pending_approval"]
    assert draft["params"]["route"] == "email"
    body = chat(client, question, "conv_other_mech").json()
    assert price in body["answer"] and "The pending draft" not in body["answer"]
    assert "It is an email ($0.01), not what you asked about" in body["answer"]
    assert _approval_events(client, "conv_other_mech") == [(draft["approval_id"], "issued")]


# --- JUDGE-A-27: every answer about a SEND-only draft says to type SEND ----------------------------
@pytest.mark.parametrize("question", ["How much will it cost?", "Approve?", "How much does an outbound call cost?"])
def test_answers_about_a_send_only_draft_say_type_send(chat_app_factory, question):
    client = chat_app_factory()
    for _ in range(2):
        client.post("/altpay/emails", json=EMAIL)
    draft = chat(client, REMINDER, "conv_send_hint").json()["pending_approval"]
    assert draft["requires_typed_confirmation"] is True
    answer = chat(client, question, "conv_send_hint").json()["answer"]
    assert "type **SEND**" in answer and "reply **Approve**" not in answer


@pytest.mark.parametrize(
    "question",
    [
        "What does it cost to set up a payment plan?",
        "Is there a fee to offer Auto-Pay?",
        "Quanto custa criar um plano de pagamento?",
    ],
)
def test_cost_question_never_drafts_in_the_model_path(chat_app_factory, question):
    from src.copilot.llm_client import LLMCallResult

    client = chat_app_factory(llm_mode="remote", llm_api_key="test-key")
    agent = client.app.state.collections_agent
    seen: list[list[str]] = []

    def misbehaving_model(*, messages, tools=None, timeout_seconds=20.0):
        if messages[-1]["content"] == REMINDER:  # the first turn drafts the reminder through the fallback
            return LLMCallResult(output={"content": ""}, elapsed_seconds=0.2)
        seen.append([t["function"]["name"] for t in tools or []])
        call = {"function": {"name": "propose_payment_plan", "arguments": "{}"}}
        return LLMCallResult(output={"content": "", "tool_calls": [call]}, elapsed_seconds=0.2)

    agent._llm.complete_with_tools = misbehaving_model  # never the network
    draft = agent.handle_chat(customer_id=CUSTOMER, message=REMINDER, conversation_id="conv_llm_cost")
    body = chat(client, question, "conv_llm_cost").json()
    assert body["pending_approval"] is None and body["actions"] == []
    assert all("propose_payment_plan" not in names for names in seen)
    assert _approval_events(client, "conv_llm_cost") == [(draft["pending_approval"]["approval_id"], "issued")]


# --- JUDGE-A-18 / JUDGE-A-26 / ARCH-24: fatigue is decided inside the send ------------------------
def test_fatigue_that_changes_after_validation_is_refused_inside_the_send(chat_app_factory, monkeypatch):
    client = chat_app_factory()
    draft = chat(client, REMINDER, "conv_toctou").json()["pending_approval"]
    assert draft["params"]["fatigue"] == "none"
    tool = client.app.state.collections_agent._tools._write_tools["send_payment_link_reminder"]
    validate = tool.stale_reasons

    def validated_then_two_touches(tctx, pending):
        reasons = validate(tctx, pending)  # the card still matches the account here...
        for _ in range(2):  # ...then two manual touches land before the send's own transaction
            assert client.post("/altpay/emails", json=EMAIL).status_code == 200
        return reasons

    monkeypatch.setattr(tool, "stale_reasons", validated_then_two_touches)
    body = chat(client, "Approve", "conv_toctou").json()
    assert body["actions"] == [] and "out of date" in body["answer"] and "cause a complaint" in body["answer"]
    assert _state(client) == (0, 2)  # no complaint, only the two contacts-tab emails charged
    fresh = body["pending_approval"]
    assert fresh["params"]["fatigue"] == "complaint" and fresh["requires_typed_confirmation"] is True
    links = client.get(f"/altpay/customers/{CUSTOMER}/snapshot").json()["payment_links"]
    assert links == []  # nothing was created for the refused send either


def _schedule(client, send_at, confirm=None):
    body = {
        "customer_id": CUSTOMER,
        "contact_id": "con_iufrdrca",
        "channel": "email",
        "body": "Queued",
        "send_at_utc": send_at,
        **({"confirm_fatigue": confirm} if confirm else {}),
    }
    return client.post("/altpay/scheduled-messages", json=body)


def test_queued_messages_count_toward_the_send_week(chat_app_factory):
    client = chat_app_factory()
    for day in ("08", "09"):  # two emails already queued for next week
        assert _schedule(client, f"2031-04-{day}T15:00:00Z").status_code == 200
    agent = client.app.state.collections_agent
    from src.copilot.routing import understand
    from src.copilot.tools import ToolContext

    ctx = agent._retriever.retrieve(CUSTOMER, "schedule")
    tctx = ToolContext(ctx=ctx, altpay=agent._engine, frame=understand("schedule"), history=[])
    _, later = agent._tools.stage_write_tool(
        tctx, "schedule_message", prefer_channel="email", send_at_utc="2031-04-10T15:00:00Z"
    )
    assert later["params"]["touch_week"]["manual_touches"] == 2 and later["params"]["fatigue"] == "complaint"
    _, earlier = agent._tools.stage_write_tool(
        tctx, "schedule_message", prefer_channel="email", send_at_utc="2031-04-07T15:00:00Z"
    )
    assert earlier["params"]["fatigue"] == "none"  # it goes out before both queued ones
    # The API applies the same rule: a third queued email that week needs the confirmed complaint.
    refused = _schedule(client, "2031-04-10T15:00:00Z")
    assert refused.status_code == 409 and "cause a complaint" in refused.json()["detail"]
    assert _schedule(client, "2031-04-10T15:00:00Z", "complaint").status_code == 200


def test_dispatch_holds_a_scheduled_send_that_would_now_complain(chat_app_factory):
    client = chat_app_factory()
    queued = _schedule(client, "2031-04-09T15:00:00Z").json()["scheduled_message"]
    assert queued["approved_fatigue"] == "none"
    assert client.post("/altpay/clock", json={"current_utc": "2031-04-07T15:00:00Z"}).status_code == 200
    for _ in range(2):  # Monday: two manual touches, so Wednesday's send would be the third
        assert client.post("/altpay/emails", json=EMAIL).status_code == 200
    spent = _spent(client)
    clock = client.post("/altpay/clock", json={"current_utc": "2031-04-10T15:00:00Z"}).json()
    held = [d for d in clock["dispatched_scheduled_messages"] if d["schedule_id"] == queued["schedule_id"]]
    assert held and held[0]["status"] == "held_fatigue"
    snap = client.get(f"/altpay/customers/{CUSTOMER}/snapshot").json()
    assert snap["runtime_state"]["complaints_count"] == 0 and _spent(client) == spent
    row = next(m for m in snap["scheduled_messages"] if m["schedule_id"] == queued["schedule_id"])
    assert row["status"] == "held_fatigue" and "cause a complaint" in row["failure_reason"]


def test_contacts_tab_counts_the_send_week_and_queued_messages():
    from tests.ui.test_ui_js import NODE, run_js

    if NODE is None:
        pytest.skip("Node.js is not installed")
    oltp = {
        "current_utc": "2031-03-31T14:00:00Z",
        "week_start": "2031-03-31",
        "manual_touches_this_week": 2,
        "runtime_state": {"complaints_count": 0},
        "touch_events": [],
        "scheduled_messages": [
            {"status": "pending", "send_at_utc": "2031-04-08T15:00:00Z"},
            {"status": "pending", "send_at_utc": "2031-04-09T15:00:00Z"},
        ],
    }
    got = run_js(
        "const {touchFatigue} = await ui('components/actions.js');"
        "console.log(JSON.stringify([touchFatigue(input), touchFatigue(input, '2031-04-07T15:00:00Z'),"
        " touchFatigue(input, '2031-04-10T15:00:00Z')]));",
        oltp,
    )
    assert [g["level"] for g in got] == ["complaint", "none", "complaint"]
    assert got[1]["when"] == "the week of 2031-04-07" and got[2]["used"] == 2


# --- ARCH-20 / JUDGE-A-12: partial actions are never lost ------------------------------------------
def _refuse_next_email(monkeypatch, engine):
    from altpay.client import LedgerError

    def refuse(*args, **kwargs):
        raise LedgerError(422, "Simulated refusal of the email step.")

    monkeypatch.setattr(engine, "_send_email_in_tx", refuse, raising=False)
    monkeypatch.setattr(engine, "send_email", refuse)


def test_refused_reminder_creates_no_link_and_keeps_the_shared_one(chat_app_factory, monkeypatch):
    client = chat_app_factory()
    engine = client.app.state.altpay_engine

    def snap():
        return client.get(f"/altpay/customers/{CUSTOMER}/snapshot").json()

    draft = chat(client, REMINDER, "conv_atomic").json()["pending_approval"]
    open_ids = list(draft["params"]["invoice_ids"])
    # A link the customer already has, covering the draft's invoice and one more.
    others = [
        i["invoice_id"]
        for i in engine.store.get_customer_invoices(CUSTOMER)
        if i["invoice_id"] not in open_ids and i["outstanding_cents"] > 0
    ][:1]
    amount = sum(
        i["outstanding_cents"]
        for i in engine.store.get_customer_invoices(CUSTOMER)
        if i["invoice_id"] in open_ids + others
    )
    shared = client.post(
        "/altpay/payment-links",
        json={"customer_id": CUSTOMER, "invoice_ids": open_ids + others, "amount_cents": amount},
    ).json()
    assert client.post("/altpay/emails", json={**EMAIL, "payment_link_id": shared["link_id"]}).status_code == 200
    assert [(l["link_id"], l["status"]) for l in snap()["payment_links"]] == [(shared["link_id"], "sent")]
    _refuse_next_email(monkeypatch, engine)
    body = chat(client, "Approve", "conv_atomic").json()
    assert body["actions"] == [] and "Nothing was created or sent" in body["answer"]
    links = snap()["payment_links"]
    assert [(l["link_id"], l["status"]) for l in links] == [(shared["link_id"], "sent")]  # not superseded


def test_refused_plan_delivery_keeps_the_created_plan_in_the_actions(chat_app_factory, monkeypatch):
    client = chat_app_factory()
    draft = chat(client, "Set up a payment plan for them", "conv_partial").json()["pending_approval"]
    assert draft["tool"] == "propose_payment_plan" and draft["params"]["route"] == "email"
    _refuse_next_email(monkeypatch, client.app.state.altpay_engine)
    body = chat(client, "Approve", "conv_partial").json()
    assert [a["tool"] for a in body["actions"]] == ["propose_payment_plan"]
    assert "Already recorded before the refusal: a payment plan (offered)" in body["answer"]
    stored = json.loads(client.get(f"{HISTORY}/conv_partial").json()["messages"][-1]["actions_json"])
    assert [a["tool"] for a in stored] == ["propose_payment_plan"]


def test_contacts_tab_link_delivery_is_one_transaction(chat_app_factory):
    client = chat_app_factory()
    invoice = {
        "customer_id": CUSTOMER,
        "invoice_ids": ["inv_2kn84akbaa"],
        "amount_cents": 189381,
        "contact_id": "con_iufrdrca",
        "body": "Pay here: {payment_link_url}",
    }
    refused = client.post("/altpay/payment-link-deliveries", json={**invoice, "channel": "sms"})
    assert refused.status_code == 422  # no SMS consent: nothing created
    assert client.get(f"/altpay/customers/{CUSTOMER}/snapshot").json()["payment_links"] == []
    sent = client.post("/altpay/payment-link-deliveries", json={**invoice, "channel": "email"}).json()
    assert sent["delivery"]["touch"]["mechanism"] == "email" and sent["channel"] == "email"
    links = client.get(f"/altpay/customers/{CUSTOMER}/snapshot").json()["payment_links"]
    assert [l["link_id"] for l in links] == [sent["payment_link"]["link_id"]]
    view = (Path(__file__).resolve().parent.parent.parent / "src/copilot/ui/js/components/actions.js").read_text()
    assert '"/altpay/payment-link-deliveries"' in view


# --- CORRECTNESS-01: model time is reserved before the call and settled after ----------------------
def test_turns_racing_for_the_last_dollars_never_go_unbilled(chat_app_factory, caplog):
    import logging
    import threading

    client = chat_app_factory(jev_mode="auto", jev_api_key="local-stub", jev_base_url="https://stub.invalid")
    engine = client.app.state.altpay_engine
    engine.record_model_usage(elapsed_seconds=998 * 15)  # $499.00 spent: $1.00 left = two Jev calls
    racers = 6
    inside = threading.Barrier(racers)

    def handler(request):
        # Old code: every racer passes the budget check, then all of them meet here, then all debit.
        try:
            inside.wait(timeout=1.5)
        except threading.BrokenBarrierError:
            pass  # with holds only two racers ever get here
        answers = {
            "read_tool": {"type": "choice", "choice": "none", "confidence": 0.9},
            "read_only": {"type": "noul", "noul": 0.9},
            "prompt_injection": {"type": "noul", "noul": 0.01},
        }
        return httpx.Response(200, json={"answers": answers})

    with httpx.Client(transport=httpx.MockTransport(handler)) as transport:
        client.app.state.collections_agent._jev = JevRouter(JevClient(client.app.state.settings, http_client=transport))
        start = threading.Barrier(racers)
        results = []

        def post(i):
            start.wait()
            results.append(chat(client, "What is their balance?", f"conv_last_dollar_{i}").json())

        with caplog.at_level(logging.ERROR):
            threads = [threading.Thread(target=post, args=(i,)) for i in range(racers)]
            for t in threads:
                t.start()
            for t in threads:
                t.join(20)
    assert len(results) == racers
    assert "model_usage_unbilled" not in caplog.text
    billed = sorted(r["model_cost_cents"] for r in results)
    assert billed == [0] * (racers - 2) + [50, 50]  # exactly the two calls the budget covered
    assert all(r["budget_degraded"] for r in results if r["model_cost_cents"] == 0)
    budget = client.get("/altpay/budget").json()
    assert budget["spent_cents"] == 50000 and budget["remaining_cents"] == 0 and budget["held_cents"] == 0


def test_a_hold_is_settled_for_the_real_time_or_released(altpay_engine_factory):
    _, engine = altpay_engine_factory()
    hold = engine.reserve_model_time(max_seconds=55, customer_id=CUSTOMER)
    assert hold["cost_cents"] == 200 and engine.get_budget()["held_cents"] == 200
    assert engine.get_budget()["remaining_cents"] == 50000 - 200 and engine.get_budget()["spent_cents"] == 0
    settled = engine.settle_model_time(hold_id=hold["hold_id"], elapsed_seconds=4.2)
    assert settled["cost_cents"] == 50 and engine.get_budget()["spent_cents"] == 50
    assert engine.get_budget()["held_cents"] == 0
    capped = engine.reserve_model_time(max_seconds=15)
    assert (
        engine.settle_model_time(hold_id=capped["hold_id"], elapsed_seconds=40)["cost_cents"] == 50
    )  # never above the hold
    released = engine.reserve_model_time(max_seconds=15)
    engine.release_model_time(hold_id=released["hold_id"])
    assert engine.get_budget()["spent_cents"] == 100 and engine.get_budget()["held_cents"] == 0
    from altpay.client import LedgerError

    with pytest.raises(LedgerError):
        engine.settle_model_time(hold_id=released["hold_id"], elapsed_seconds=1)  # closed once


def test_a_model_call_has_one_total_deadline():
    import time

    from src.copilot.llm_client import call_with_deadline

    t0 = time.perf_counter()
    with pytest.raises(TimeoutError):
        call_with_deadline(lambda: time.sleep(3), 0.2)  # e.g. a response trickling in byte by byte
    assert time.perf_counter() - t0 < 1.0
    assert call_with_deadline(lambda: 42, 1.0) == 42


# --- ARCH-05: deterministic first, the model only as fallback; model prose is checked against gold ---
BRIEF_SEVEN = [
    "How much do they owe right now, and how much of it is overdue?",
    "Which invoice is the oldest overdue?",
    "How much of what they paid last month has reached our bank?",
    "What have we sent them so far, and did they respond?",
    "How do I send them a payment link, and what are the rules?",
    "Send them a reminder for that oldest one.",
    "And what does BRINDLECOVE Dental Group owe?",
]


def _keyed_client(chat_app_factory, content):
    from src.copilot.llm_client import LLMCallResult

    client = chat_app_factory(llm_mode="auto", llm_api_key="test-key")
    calls: list[str] = []

    def model(*, messages, tools=None, timeout_seconds=20.0):
        calls.append(messages[-1]["content"])
        return LLMCallResult(output={"content": content, "tool_calls": []}, elapsed_seconds=0.4)

    client.app.state.collections_agent._llm.complete_with_tools = model  # never the network
    return client, calls


def test_the_seven_brief_questions_cost_nothing_even_with_a_key(chat_app_factory):
    client, calls = _keyed_client(chat_app_factory, "unused")
    for question in BRIEF_SEVEN:
        body = chat(client, question, "conv_brief_keyed").json()
        assert body["model_cost_cents"] == 0 and body["llm_provider"] == "deterministic", question
    assert calls == [] and _spent(client) == 0


def test_unrecognised_phrasing_falls_back_to_the_model(chat_app_factory):
    client, calls = _keyed_client(chat_app_factory, "They owe $3,779.06 USD in total.")
    body = chat(client, "Give me the lowdown on this account.", "conv_fallback").json()
    assert calls == ["Give me the lowdown on this account."]
    assert body["llm_provider"].startswith("remote:") and body["answer"] == "They owe $3,779.06 USD in total."
    assert body["model_cost_cents"] == 50


def test_model_prose_citing_a_figure_not_in_gold_is_replaced(chat_app_factory):
    client, calls = _keyed_client(chat_app_factory, "They owe $9,999.99 and should pay $1,234.50 today.")
    body = chat(client, "Give me the lowdown on this account.", "conv_invented").json()
    assert len(calls) == 1 and "9,999.99" not in body["answer"] and "1,234.50" not in body["answer"]
    assert body["llm_provider"] == "deterministic" and "3,779.06" in body["answer"]  # the gold answer instead
    assert body["model_cost_cents"] == 50  # the call happened, so it is billed


# --- ARCH-26: a turn that fails after a side effect is never released for a re-run -----------------
def test_turn_failing_after_its_effect_replays_what_ran(chat_app_factory, monkeypatch):
    from src.copilot import agent as agent_module

    client = chat_app_factory()
    client = TestClient(client.app, raise_server_exceptions=False)
    assert chat(client, REMINDER, "late1").json()["pending_approval"]
    spent0 = _spent(client)

    def document_down(**_kwargs):
        raise RuntimeError("document builder down")

    # A failure after the email went out (telemetry can no longer fail a turn, so the document step fails).
    monkeypatch.setattr(agent_module, "turn_document", document_down)
    failed = chat(client, "Approve", "late1", client_request_id="latefail00000001")
    monkeypatch.undo()
    # Never a 5xx after the email went out: the turn answers with what happened and is stored.
    assert failed.status_code == 200 and failed.json()["failed_after_effect"] is True
    assert "an email was sent" in failed.json()["answer"]
    assert _spent(client) == spent0 + 1  # the email went out (and was charged) before the failure
    stored = client.get(f"{HISTORY}/late1").json()["messages"]
    assert stored[-1]["role"] == "assistant" and "an email was sent" in stored[-1]["content"]

    for _ in range(2):
        retry = chat(client, "Approve", "late1", client_request_id="latefail00000001").json()
        assert retry["replayed"] is True and retry["failed_after_effect"] is True
        assert "The action ran, but this turn failed before it could answer" in retry["answer"]
        assert "an email was sent" in retry["answer"] and "approved (claimed once)" in retry["answer"]
        assert "no pending action" not in retry["answer"].lower()
        assert [a["tool"] for a in retry["actions"]] == ["create_payment_link", "send_email"]
    assert _spent(client) == spent0 + 1  # nothing ran or was charged twice


def test_turn_failing_before_any_effect_is_released_for_a_retry(chat_app_factory, monkeypatch):
    client = TestClient(chat_app_factory().app, raise_server_exceptions=False)
    agent = client.app.state.collections_agent

    def retriever_down(*_args, **_kwargs):
        raise RuntimeError("gold unreadable")

    monkeypatch.setattr(agent._retriever, "retrieve", retriever_down)
    assert chat(client, REMINDER, "early1", client_request_id="earlyfail0000001").status_code == 500
    monkeypatch.undo()
    retry = chat(client, REMINDER, "early1", client_request_id="earlyfail0000001").json()
    assert "replayed" not in retry and retry["pending_approval"]["tool"] == "send_payment_link_reminder"


# --- ARCH-28 on main's state machine: AltPay down after the claim is a failed attempt, never a lie ---
def test_altpay_down_after_claim_fails_the_draft_and_try_again_runs_once(chat_app_factory, monkeypatch):
    from altpay.client import ToolboxUnavailableError

    client = chat_app_factory()
    agent = client.app.state.collections_agent
    draft = chat(client, REMINDER, "down1").json()["pending_approval"]
    aid = draft["approval_id"]
    real_budget = agent._engine.get_budget
    state = {"down": False}

    def budget_or_down():
        if state["down"]:
            state["down"] = False  # one refused call: the pre-send budget check right after the claim
            raise ToolboxUnavailableError(ConnectionError("toolbox stopped"))
        return real_budget()

    real_deliver = agent._engine.deliver_payment_link

    def deliver_or_down(**kwargs):
        if state["down"]:
            raise ToolboxUnavailableError(ConnectionError("toolbox stopped"))
        return real_deliver(**kwargs)

    monkeypatch.setattr(agent._engine, "get_budget", budget_or_down)
    monkeypatch.setattr(agent._engine, "deliver_payment_link", deliver_or_down)
    # The toolbox goes down between the claim (copilot.db) and the execution (AltPay).
    claim = agent.copilot_store.claim_approval
    monkeypatch.setattr(
        agent.copilot_store, "claim_approval", lambda **kw: (state.__setitem__("down", True), claim(**kw))[1]
    )
    failed = chat(client, "Approve", "down1", approval_id=aid, client_request_id="downturn00000001")
    state["down"] = False
    monkeypatch.undo()

    assert failed.status_code == 200
    body = failed.json()
    assert body["actions"] == [] and "The action ran" not in body["answer"]
    assert "Nothing was sent" in body["answer"] and "Try again" in body["answer"]
    assert body["open_approval"]["state"] == "failed"
    detail = client.get(f"{HISTORY}/down1").json()
    assert detail["approval"]["state"] == "failed" and detail["approval"]["attempt_count"] == 1
    assert _spent(client) == 0 and len(_manual_touches(client)) == 0

    # The same request id runs again (the failed turn released its receipt) and executes exactly once.
    retried = chat(client, "Approve", "down1", approval_id=aid, client_request_id="downturn00000001").json()
    assert "replayed" not in retried and "The action ran" not in retried["answer"]
    assert [a["tool"] for a in retried["actions"]] == ["create_payment_link", "send_email"]
    again = chat(client, "Approve", "down1", approval_id=aid, client_request_id="downturn00000001").json()
    assert again["replayed"] is True and again["actions"] == retried["actions"]
    assert client.get(f"{HISTORY}/down1").json()["approval"]["state"] == "consumed"
    assert _spent(client) == 1 and len(_manual_touches(client)) == 1


def test_unexpected_error_after_claim_keeps_the_draft_failed_and_retryable(chat_app_factory, monkeypatch):
    """Any exception escaping execution after the claim (ARCH-26/28) is a failed attempt, not a lost draft."""
    client = chat_app_factory()
    tools = client.app.state.collections_agent._tools
    aid = chat(client, REMINDER, "boom1").json()["pending_approval"]["approval_id"]
    monkeypatch.setattr(
        tools, "execute_claimed_approval", lambda *_a, **_k: (_ for _ in ()).throw(RuntimeError("snapshot unreadable"))
    )
    body = chat(client, "Approve", "boom1", approval_id=aid).json()
    monkeypatch.undo()
    assert body["actions"] == [] and "The action ran" not in body["answer"] and "Try again" in body["answer"]
    approval = client.get(f"{HISTORY}/boom1").json()["approval"]
    assert approval["state"] == "failed" and "snapshot unreadable" in approval["last_error"]
    done = chat(client, "Approve", "boom1", approval_id=aid).json()
    assert [a["tool"] for a in done["actions"]] == ["create_payment_link", "send_email"]
    assert _spent(client) == 1


def test_startup_reconciliation_reuses_the_lease_code_and_the_virtual_clock(fresh_storage):
    """ARCH-34: a claim left live by a dead process is failed at startup by the same reconciliation as an
    expired lease (no copied SQL), stamped with AltPay's virtual clock, never the wall clock."""
    import inspect

    from src.copilot.store import database as store_database
    from src.main import create_app
    from tests.conftest import make_settings

    assert "approval_attempts c" not in inspect.getsource(store_database)  # no second "live claim" query
    cfg = make_settings(fresh_storage)
    with TestClient(create_app(cfg, force_reset_oltp=True)) as client:
        aid = chat(client, REMINDER, "startup-clock").json()["pending_approval"]["approval_id"]
        client.app.state.copilot_store.claim_approval(
            customer_id=CUSTOMER, conversation_id="startup-clock", approval_id=aid
        )
        virtual_now = client.get("/altpay/clock").json()["current_utc"]
    with TestClient(create_app(cfg, force_reset_oltp=False)) as restarted:
        store = restarted.app.state.copilot_store
        approval = restarted.get(f"{HISTORY}/startup-clock").json()["approval"]
        assert approval["state"] == "failed" and "the process restarted" in approval["last_error"]
        with store.db.read_connection() as conn:
            failed = conn.execute(
                "SELECT created_at_utc FROM approval_attempts WHERE approval_id = ? AND status = 'failed'", (aid,)
            ).fetchone()
        assert failed["created_at_utc"] == virtual_now and failed["created_at_utc"].startswith("2031-")
        assert chat(restarted, "Approve", "startup-clock", approval_id=aid).status_code == 200


def test_a_failed_after_effect_replay_is_a_valid_blocks_document(chat_app_factory, monkeypatch):
    """ARCH-35: the stored answer a retry gets after a turn failed past its effect carries `schema` and a
    `blocks/1` document that passes the strict validator, like every other turn."""
    from src.blocks import validate_blocks
    from src.copilot import agent as agent_module

    client = TestClient(chat_app_factory().app, raise_server_exceptions=False)
    draft = chat(client, REMINDER, "late-blocks").json()["pending_approval"]
    monkeypatch.setattr(
        agent_module, "turn_document", lambda **_kw: (_ for _ in ()).throw(RuntimeError("document builder down"))
    )
    first = chat(
        client, "Approve", "late-blocks", approval_id=draft["approval_id"], client_request_id="lateblocks000001"
    )
    monkeypatch.undo()
    assert first.status_code == 200 and first.json()["failed_after_effect"] is True
    validate_blocks({"schema": first.json()["schema"], "blocks": first.json()["blocks"]})
    retry = chat(
        client, "Approve", "late-blocks", approval_id=draft["approval_id"], client_request_id="lateblocks000001"
    ).json()
    assert retry["failed_after_effect"] is True and retry["schema"] == "blocks/1"
    validate_blocks({"schema": retry["schema"], "blocks": retry["blocks"]})
    assert retry["blocks"][0]["payload"]["text"] == retry["answer"] and "an email was sent" in retry["answer"]
