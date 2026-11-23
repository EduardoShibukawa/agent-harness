"""Chat never answers 5xx after a charge (round 9, A3).

For every route that can bill (a model call; an approved action), a failure is injected at each later
step: the model itself, AltPay going down, block validation, the transcript store and the tracer. The
turn must answer below 500, the charge must be recorded exactly once, the turn must be stored when the
store works, and a retry with the same `client_request_id` must replay without charging again.
A failure before any charge keeps its status (tested at the end), so this is not "always 200".
"""

from __future__ import annotations

import sqlite3

import pytest
from fastapi.testclient import TestClient

from altpay.client import ToolboxUnavailableError
from src.copilot.llm_client import LLMCallResult, RemoteLLMError

CUSTOMER = "cus_iufrdrca"
HDRS = {"X-Customer-Id": CUSTOMER}
HISTORY = f"/api/customers/{CUSTOMER}/conversations"
REMINDER = "Send them a reminder for that oldest one."
LLM_QUESTION = "Give me the lowdown on this account."

LLM_STEPS = ["model_error", "altpay_down", "blocks", "blocks_and_fallback", "store_once", "store_down", "tracer"]
APPROVE_STEPS = ["altpay_down", "blocks", "blocks_and_fallback", "store_once", "store_down", "tracer"]


def _spent(client: TestClient) -> int:
    return int(client.get("/altpay/budget").json()["spent_cents"])


def _boom(exc: BaseException):
    def raiser(*_args, **_kwargs):
        raise exc

    return raiser


def _inject(step: str, client: TestClient, monkeypatch, *, after_charge: dict) -> None:
    """Make `step` fail. `after_charge["on"]` turns true once the route's charge happened."""
    import src.copilot.turn_document as document_module
    from src.copilot import agent as agent_module

    agent = client.app.state.collections_agent
    store = agent.copilot_store
    if step == "altpay_down":
        real_budget = agent._engine.get_budget

        def budget(*a, **k):
            if after_charge["on"]:
                raise ToolboxUnavailableError(ConnectionError("toolbox stopped"))
            return real_budget(*a, **k)

        def deliver(*a, **k):
            raise ToolboxUnavailableError(ConnectionError("toolbox stopped"))

        monkeypatch.setattr(agent._engine, "get_budget", budget)
        monkeypatch.setattr(agent._engine, "deliver_payment_link", deliver)
        monkeypatch.setattr(agent._engine, "send_payment_link_reminder", deliver, raising=False)
    elif step in ("blocks", "blocks_and_fallback"):
        from src.blocks import BlockValidationError

        monkeypatch.setattr(document_module, "build_turn_blocks", _boom(BlockValidationError("injected")))
        if step == "blocks_and_fallback":
            monkeypatch.setattr(document_module, "fallback_turn_blocks", _boom(BlockValidationError("injected")))
    elif step in ("store_once", "store_down"):
        real_append = store.append_turn
        state = {"failed": False}

        def append(**kwargs):
            if kwargs.get("role") == "assistant" and (step == "store_down" or not state["failed"]):
                state["failed"] = True
                raise sqlite3.OperationalError("disk I/O error")
            return real_append(**kwargs)

        monkeypatch.setattr(store, "append_turn", append)
    elif step == "tracer":
        monkeypatch.setattr(agent_module.langfuse_tracer, "record_chat_turn", _boom(RuntimeError("tracer down")))


def _remote_client(chat_app_factory, step: str, after_charge: dict) -> TestClient:
    client = chat_app_factory(llm_mode="remote", llm_api_key="test-key")
    client = TestClient(client.app, raise_server_exceptions=False)

    def model(**_kwargs):
        after_charge["on"] = True
        if step == "model_error":
            raise RemoteLLMError("upstream 500", elapsed_seconds=20.0)
        return LLMCallResult(output={"content": "Here is the summary."}, elapsed_seconds=0.2)

    client.app.state.collections_agent._llm.complete_with_tools = model
    return client


def _assert_stored_and_replays(client, conversation, request_id, step, spent_after, message, **extra) -> None:
    messages = client.get(f"{HISTORY}/{conversation}").json()["messages"]
    if step != "store_down":
        assert [m["role"] for m in messages][-2:] == ["user", "assistant"], messages
        assert sum(m["role"] == "user" for m in messages if m["content"] == message) == 1  # never stored twice
    if request_id:
        retry = client.post(
            "/chat",
            headers=HDRS,
            json={"message": message, "conversation_id": conversation, "client_request_id": request_id, **extra},
        )
        assert retry.status_code == 200 and retry.json().get("replayed") is True
        assert _spent(client) == spent_after  # the retry charged nothing


@pytest.mark.parametrize("request_id", [None, "chaosllm00000001"])
@pytest.mark.parametrize("step", LLM_STEPS)
def test_a_model_turn_failing_after_its_charge_is_never_a_5xx(chat_app_factory, monkeypatch, step, request_id):
    after_charge = {"on": False}
    client = _remote_client(chat_app_factory, step, after_charge)
    _inject(step, client, monkeypatch, after_charge=after_charge)
    body = {"message": LLM_QUESTION, "conversation_id": "chaos-llm"}
    if request_id:
        body["client_request_id"] = request_id
    r = client.post("/chat", headers=HDRS, json=body)
    monkeypatch.undo()
    assert r.status_code < 500, (step, r.status_code, r.text[:300])
    expected = 100 if step == "model_error" else 50
    if step == "tracer":  # telemetry never fails a turn: the normal answer, not a failure report
        assert not r.json().get("failed_after_effect") and r.json()["answer"] == "Here is the summary."
    assert r.json()["model_cost_cents"] == expected
    assert _spent(client) == expected  # charged exactly once
    _assert_stored_and_replays(client, "chaos-llm", request_id, step, expected, LLM_QUESTION)


@pytest.mark.parametrize("request_id", [None, "chaosapr00000001"])
@pytest.mark.parametrize("step", APPROVE_STEPS)
def test_an_approval_failing_after_its_action_is_never_a_5xx(chat_app_factory, monkeypatch, step, request_id):
    client = TestClient(chat_app_factory().app, raise_server_exceptions=False)
    draft = client.post("/chat", headers=HDRS, json={"message": REMINDER, "conversation_id": "chaos-apr"}).json()
    aid = draft["pending_approval"]["approval_id"]
    after_charge = {"on": False}
    _inject(step, client, monkeypatch, after_charge=after_charge)
    extra = {"approval_id": aid}
    body = {"message": "Approve", "conversation_id": "chaos-apr", **extra}
    if request_id:
        body["client_request_id"] = request_id
    r = client.post("/chat", headers=HDRS, json=body)
    monkeypatch.undo()
    assert r.status_code < 500, (step, r.status_code, r.text[:300])
    if step == "altpay_down":
        # The send never happened: a failed attempt waiting for Try again, nothing charged.
        assert r.json()["actions"] == [] and "Try again" in r.json()["answer"] and _spent(client) == 0
        return
    assert [a["tool"] for a in r.json()["actions"]] == ["create_payment_link", "send_email"]
    assert _spent(client) == 1  # the email, once
    _assert_stored_and_replays(client, "chaos-apr", request_id, step, 1, "Approve", **extra)
    assert client.get(f"{HISTORY}/chaos-apr").json()["approval"]["state"] == "consumed"


def test_a_failure_before_any_charge_keeps_its_status(chat_app_factory, monkeypatch) -> None:
    """The guarantee is about charges: a model that fails instantly (nothing billed) is still a 502, and
    AltPay down before anything ran is still a 503, so nothing is papered over."""
    client = TestClient(chat_app_factory(llm_mode="remote", llm_api_key="test-key").app, raise_server_exceptions=False)
    client.app.state.collections_agent._llm.complete_with_tools = _boom(RemoteLLMError("refused", elapsed_seconds=0))
    r = client.post("/chat", headers=HDRS, json={"message": LLM_QUESTION, "conversation_id": "early"})
    assert r.status_code == 502 and _spent(client) == 0
    agent = client.app.state.collections_agent
    monkeypatch.setattr(agent._retriever, "retrieve", _boom(ToolboxUnavailableError(ConnectionError("down"))))
    assert client.post("/chat", headers=HDRS, json={"message": REMINDER, "conversation_id": "early"}).status_code == 503
    assert _spent(client) == 0
