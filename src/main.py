"""Unified Modular Monolith entrypoint delegating to the Copilot & Gateway module."""

from __future__ import annotations

from src.copilot.app import CUSTOMER_ID_RE, ChatRequest, create_copilot_app

create_chat_app = create_copilot_app
create_app = create_copilot_app
app = create_app(eager_init=False)

__all__ = ["CUSTOMER_ID_RE", "ChatRequest", "app", "create_app", "create_chat_app", "create_copilot_app"]
