"""Exact-host, keyless access for explicitly trusted local model endpoints."""

from dataclasses import replace

from src.config import load_settings, settings
from src.copilot.llm_client import LLMClient
from src.copilot.jev import JevClient


def test_keyless_hosts_are_exact_http_hosts_and_loopback_remains_allowed(monkeypatch) -> None:
    monkeypatch.setenv("LLM_KEYLESS_HOSTS", " host.k3d.internal, model.internal ")
    parsed = load_settings()
    assert parsed.llm_keyless_hosts == ("host.k3d.internal", "model.internal")

    def can_call(url: str, *, hosts: tuple[str, ...] = (), key: str = "") -> bool:
        cfg = replace(settings, llm_base_url=url, llm_keyless_hosts=hosts, llm_api_key=key)
        return LLMClient(cfg).can_call_remote

    assert can_call("http://host.k3d.internal:8080/v1", hosts=parsed.llm_keyless_hosts)
    assert not can_call("http://other.host.k3d.internal:8080/v1", hosts=parsed.llm_keyless_hosts)
    assert not can_call("https://host.k3d.internal.evil/v1", hosts=parsed.llm_keyless_hosts)
    assert not can_call("ftp://host.k3d.internal/v1", hosts=parsed.llm_keyless_hosts)
    assert not can_call("http://host.k3d.internal/v1")
    assert can_call("http://localhost:8080/v1")
    assert can_call("https://example.invalid/v1", key="configured-key")
    laya_cfg = replace(
        settings,
        systemone_provider="laya",
        jev_base_url="http://host.k3d.internal:8090/v1/systemone",
        llm_keyless_hosts=parsed.llm_keyless_hosts,
        jev_api_key="",
    )
    assert JevClient(laya_cfg).enabled


def test_listed_keyless_hosts_never_receive_configured_api_keys(monkeypatch) -> None:
    sent_headers: list[dict[str, str]] = []

    class Response:
        status_code = 200

        def raise_for_status(self) -> None:
            return None

        def json(self) -> dict:
            return {
                "choices": [{"message": {"content": "ok"}}],
                "usage": {},
                "content": [],
                "answers": {"intent": {"answer": "read"}},
            }

    class Client:
        def __init__(self, *_args, **_kwargs) -> None:
            pass

        def __enter__(self):
            return self

        def __exit__(self, *_args) -> None:
            return None

        def post(self, _url, *, headers, **_kwargs):
            sent_headers.append(headers)
            return Response()

    monkeypatch.setattr("src.copilot.llm_client.httpx.Client", Client)
    cfg = replace(
        settings,
        llm_base_url="http://host.k3d.internal:18080/v1",
        llm_keyless_hosts=("host.k3d.internal",),
        llm_api_key="sk-canary",
        jev_base_url="http://host.k3d.internal:18090/v1/systemone",
        jev_api_key="sk-canary",
        systemone_provider="laya",
    )
    llm = LLMClient(cfg)
    llm._call_openai(messages=[{"role": "user", "content": "hello"}], tools=None, timeout_seconds=1)
    llm._call_anthropic(messages=[{"role": "user", "content": "hello"}], tools=None, timeout_seconds=1)
    assert JevClient(cfg, http_client=Client()).decide({}, {"intent": {"question": "intent"}})
    assert len(sent_headers) == 3
    assert all("Authorization" not in headers and "x-api-key" not in headers for headers in sent_headers)
