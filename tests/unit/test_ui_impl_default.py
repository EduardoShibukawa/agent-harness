"""`UI_IMPL` default: legacy is the delivered default; the web UI is opt-in (ADR-009 "Switch when").

Covers the three places the default lives — the `Settings` dataclass, the `os.getenv("UI_IMPL", ...)`
fallback in `load_settings`, and the invalid-value fallback — so a typo in a deployment never silently
switches collectors to the web UI before it meets the switch criteria.
"""

from __future__ import annotations

import dataclasses

import pytest

from src.config import Settings, load_settings


def test_settings_dataclass_defaults_to_legacy() -> None:
    defaults = {f.name: f.default for f in dataclasses.fields(Settings)}
    assert defaults["ui_impl"] == "legacy"


def test_load_settings_without_ui_impl_is_legacy(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("UI_IMPL", raising=False)
    assert load_settings().ui_impl == "legacy"


@pytest.mark.parametrize("raw", ["web", "WEB", " web "])
def test_web_still_parses(monkeypatch: pytest.MonkeyPatch, raw: str) -> None:
    monkeypatch.setenv("UI_IMPL", raw)
    assert load_settings().ui_impl == "web"


@pytest.mark.parametrize("raw", ["mobile", "", "  ", "web;legacy"])
def test_invalid_values_fall_back_to_legacy(monkeypatch: pytest.MonkeyPatch, raw: str) -> None:
    monkeypatch.setenv("UI_IMPL", raw)
    assert load_settings().ui_impl == "legacy"
