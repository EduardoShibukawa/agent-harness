"""Plan §7.3 — UI_IMPL toggle, `qb_ui` cookie and the safe `/ui/switch` redirect.

The default implementation comes from `Settings.ui_impl` (`UI_IMPL`, default `legacy`), overridable per
browser by the `qb_ui` cookie. `/ui/switch` sets that cookie for allowlisted values and 303-redirects
only to a same-origin, router-known deep link — otherwise to `/`, so the endpoint can never be used as
an open redirect. Web builds are gitignored, so these tests always pin `web_dist_dir` explicitly: the
served UI must never depend on whether this checkout happens to have a `web/dist` bundle.
"""

from __future__ import annotations

from pathlib import Path
from typing import Callable

import pytest
from fastapi.testclient import TestClient

LEGACY_SHELL_MARKER = "/ui/js/main.js"  # the legacy workspace's module script


@pytest.fixture()
def web_dist(tmp_path: Path) -> Path:
    web = tmp_path / "webdist"
    web.mkdir()
    (web / "index.html").write_text("<html><body>NEW WORKSPACE</body></html>", encoding="utf-8")
    return web


# --- UI implementation toggle / cookie -----------------------------------------------------------------------
def test_default_is_legacy_even_with_a_web_build(chat_app_factory: Callable[..., TestClient], web_dist: Path) -> None:
    # No `ui_impl` override: the Settings default (legacy) wins even when a web bundle exists.
    res = chat_app_factory(web_dist_dir=web_dist).get("/")
    assert res.status_code == 200
    assert "text/html" in res.headers["content-type"]
    assert LEGACY_SHELL_MARKER in res.text
    assert "NEW WORKSPACE" not in res.text


def test_web_opt_in_serves_web_dist(chat_app_factory: Callable[..., TestClient], web_dist: Path) -> None:
    # `UI_IMPL=web` (opt-in, preprod) serves the web bundle when it exists.
    res = chat_app_factory(ui_impl="web", web_dist_dir=web_dist).get("/")
    assert res.status_code == 200
    assert "NEW WORKSPACE" in res.text


def test_web_falls_back_to_legacy_when_dist_is_missing(
    chat_app_factory: Callable[..., TestClient], tmp_path: Path
) -> None:
    # UI_IMPL=web + a web_dist_dir without index.html (e.g. CI without a build): serve legacy, never 500/blank.
    res = chat_app_factory(ui_impl="web", web_dist_dir=tmp_path / "no-such-dist").get("/")
    assert res.status_code == 200
    assert "text/html" in res.headers["content-type"]
    assert res.text.strip()
    assert LEGACY_SHELL_MARKER in res.text  # the legacy UI is served
    assert "NEW WORKSPACE" not in res.text


def test_legacy_ui_remains_supported(chat_app_factory: Callable[..., TestClient], web_dist: Path) -> None:
    # `UI_IMPL=legacy` (the rollback) still serves the legacy workspace even with a web build present.
    res = chat_app_factory(ui_impl="legacy", web_dist_dir=web_dist).get("/")
    assert res.status_code == 200
    assert LEGACY_SHELL_MARKER in res.text
    assert "NEW WORKSPACE" not in res.text


def test_web_selected_without_a_build_falls_back_to_legacy(chat_app_factory: Callable[..., TestClient]) -> None:
    # Selecting web with no build at the configured dist must not 500/blank: legacy UI answers.
    res = chat_app_factory(ui_impl="web", web_dist_dir=Path("tests") / "no-such-web-dist").get("/")
    assert res.status_code == 200
    assert "text/html" in res.headers["content-type"]
    assert res.text.strip()


def test_cookie_overrides_default_and_invalid_cookie_is_ignored(
    chat_app_factory: Callable[..., TestClient], web_dist: Path
) -> None:
    # A valid cookie flips the served implementation even when UI_IMPL=web would serve the bundle.
    legacy_client = chat_app_factory(ui_impl="web", web_dist_dir=web_dist)
    legacy_client.cookies.set("qb_ui", "legacy")
    assert "NEW WORKSPACE" not in legacy_client.get("/").text
    assert LEGACY_SHELL_MARKER in legacy_client.get("/").text
    # An invalid cookie is ignored, so the configured (web) UI is served.
    bad_client = chat_app_factory(ui_impl="web", web_dist_dir=web_dist)
    bad_client.cookies.set("qb_ui", "mobile")
    assert "NEW WORKSPACE" in bad_client.get("/").text


def test_legacy_cookie_overrides_legacy_default(chat_app_factory: Callable[..., TestClient], web_dist: Path) -> None:
    # A valid cookie also flips the implementation when the default is legacy.
    web_client = chat_app_factory(ui_impl="legacy", web_dist_dir=web_dist)
    web_client.cookies.set("qb_ui", "web")
    assert "NEW WORKSPACE" in web_client.get("/").text


# --- /ui/switch: cookie + redirect ----------------------------------------------------------------------------
@pytest.mark.parametrize("impl", ["legacy", "web"])
def test_switch_sets_cookie_and_redirects(chat_app_factory: Callable[..., TestClient], impl: str) -> None:
    res = chat_app_factory().get(f"/ui/switch?to={impl}", follow_redirects=False)
    assert res.status_code == 303
    assert res.headers["location"] == "/"
    assert res.cookies.get("qb_ui") == impl
    set_cookie = res.headers["set-cookie"]
    assert "httponly" in set_cookie.lower()
    assert "samesite=lax" in set_cookie.lower()
    assert "path=/" in set_cookie.lower()


def test_switch_rejects_unknown_implementation(chat_app_factory: Callable[..., TestClient]) -> None:
    res = chat_app_factory().get("/ui/switch?to=mobile", follow_redirects=False)
    assert res.status_code == 422


def test_switch_defaults_to_root_without_next(chat_app_factory: Callable[..., TestClient]) -> None:
    res = chat_app_factory().get("/ui/switch?to=web", follow_redirects=False)
    assert res.status_code == 303
    assert res.headers["location"] == "/"


# --- /ui/switch deep links ------------------------------------------------------------------------------------
@pytest.mark.parametrize(
    "deep_link",
    [
        "/c/cus_abc/invoices",
        "/c/cus_iufrdrca/overview",
        "/conversations",
        "/conversations?customer=cus_iufrdrca",
        "/c/cus_abc/chat/conv_1",
        "/",
    ],
)
def test_safe_deep_link_is_preserved(chat_app_factory: Callable[..., TestClient], deep_link: str) -> None:
    res = chat_app_factory().get("/ui/switch", params={"to": "web", "next": deep_link}, follow_redirects=False)
    assert res.status_code == 303
    assert res.headers["location"] == deep_link


@pytest.mark.parametrize(
    "attack",
    [
        "//evil.com",
        "//evil.com/path",
        "https://evil.com",
        "https://evil.com/path?q=1",
        "/\\evil.com",
        "/\\evil.com/path",
        "\\\\evil.com",
        "javascript:alert(1)",
        "https:///evil.com",
        "/c/cus_abc/invoices#frag",
        "c/cus_abc/invoices",  # no leading slash
    ],
)
def test_open_redirect_attempts_fall_back_to_root(chat_app_factory: Callable[..., TestClient], attack: str) -> None:
    res = chat_app_factory().get("/ui/switch", params={"to": "web", "next": attack}, follow_redirects=False)
    assert res.status_code == 303
    assert res.headers["location"] == "/"


def test_overlong_next_falls_back_to_root(chat_app_factory: Callable[..., TestClient]) -> None:
    long_next = "/c/" + "a" * 300
    res = chat_app_factory().get("/ui/switch", params={"to": "web", "next": long_next}, follow_redirects=False)
    assert res.status_code == 303
    assert res.headers["location"] == "/"


def test_switch_cookie_then_navigation_serves_selected_ui(
    chat_app_factory: Callable[..., TestClient], web_dist: Path
) -> None:
    client = chat_app_factory(web_dist_dir=web_dist)
    res = client.get("/ui/switch?to=web", follow_redirects=False)
    assert res.status_code == 303
    # A subsequent navigation carries the cookie set by the switch endpoint.
    assert "NEW WORKSPACE" in client.get("/").text


def test_switch_to_legacy_overrides_web_default(chat_app_factory: Callable[..., TestClient], web_dist: Path) -> None:
    # The rollback path: under UI_IMPL=web, /ui/switch?to=legacy still gives the legacy workspace.
    client = chat_app_factory(ui_impl="web", web_dist_dir=web_dist)
    res = client.get("/ui/switch?to=legacy", follow_redirects=False)
    assert res.status_code == 303
    text = client.get("/").text
    assert "NEW WORKSPACE" not in text
    assert LEGACY_SHELL_MARKER in text
