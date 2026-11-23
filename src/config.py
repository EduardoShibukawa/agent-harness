"""Application configuration loaded exclusively from environment / .env (no hardcoded secrets)."""

from __future__ import annotations

import os
from dataclasses import dataclass
from pathlib import Path

from dotenv import load_dotenv

BASE_DIR = Path(__file__).resolve().parent.parent
load_dotenv(BASE_DIR / ".env", override=False)


def _resolve_path(raw_value: str) -> Path:
    path = Path(raw_value)
    if path.is_absolute():
        return path
    return BASE_DIR / path


@dataclass(frozen=True)
class Settings:
    """Immutable runtime settings populated from environment variables."""

    port: int
    llm_mode: str
    llm_base_url: str
    llm_api_key: str
    llm_model: str
    rate_limit_rpm: int
    data_dir: Path
    storage_dir: Path
    llm_keyless_hosts: tuple[str, ...] = ()
    # Which collector UI the `/` route serves: "legacy" (src/copilot/ui, the default for this delivery) or
    # "web" (web/dist, opt-in; preprod runs it). The `qb_ui` cookie set by `/ui/switch` overrides this per
    # browser. Making web the default is a config-only flip (ADR-009 "Switch when").
    ui_impl: str = "legacy"
    # The built web app's static root; a missing `index.html` falls back to the legacy UI.
    web_dist_dir: Path = BASE_DIR / "web" / "dist"
    toolbox_port: int = 8001
    altpay_base_url: str = ""
    # Jev (TypeSafe System-One decision model) — optional typed router/guard layer.
    # "off" never calls Jev; "auto" calls it when a key + base URL are configured and fails open.
    jev_mode: str = "off"
    jev_base_url: str = ""
    jev_api_key: str = ""
    jev_model: str = "jev-1.13"
    jev_timeout_seconds: float = 3.0
    # Optional System-1 provider (SPEC-007 section 1.1): "off", "jev" (remote TypeSafe/OpenCode
    # endpoint) or "laya" (local multilingual sidecar on loopback). An explicit "jev"/"laya"
    # implies jev_mode="auto"; an explicit "off" disables System-1 even when JEV_MODE=auto.
    systemone_provider: str = "off"
    log_level: str = "INFO"
    log_format: str = "json"
    langfuse_public_key: str = ""
    langfuse_secret_key: str = ""
    langfuse_host: str = "https://cloud.langfuse.com"
    # Global per-IP chat limit; 0 = 4x rate_limit_rpm.
    rate_limit_ip_rpm: int = 0
    # Bound for the remote LLM prompt context (ARQ-002 P2-3; see SPEC-004 section 6).
    prompt_max_history_turns: int = 6
    prompt_max_chars: int = 12_000
    prompt_max_estimated_tokens: int = 3_000
    prompt_max_section_chars: int = 4_000
    prompt_max_draft_chars: int = 1_200
    prompt_chars_per_token: int = 4
    # Test-only hooks (e.g. X-Simulate-Model-Seconds). Off unless ENABLE_TEST_HOOKS=1.
    enable_test_hooks: bool = False
    # Host headers the chat service accepts (TrustedHostMiddleware). "testserver" is Starlette's
    # TestClient host; load_settings() reads ALLOWED_HOSTS and does not include it by default.
    allowed_hosts: tuple[str, ...] = ("localhost", "127.0.0.1", "testserver")
    # Routing topic engine (ADR-007): "lr" = the exported weight table (src/copilot/routing/model.json, pure-Python
    # inference, no inference call); "lexicon" = the hand-written weighted lexicon (no learning).
    topic_engine: str = "lr"

    @property
    def medallion_dir(self) -> Path:
        return self.storage_dir / "medallion"

    @property
    def oltp_dir(self) -> Path:
        return self.storage_dir / "oltp"

    @property
    def oltp_db_path(self) -> Path:
        return self.oltp_dir / "state.db"

    @property
    def copilot_dir(self) -> Path:
        """The copilot's own state (conversations, approvals, turn receipts), never AltPay's (ARCH-10)."""
        return self.storage_dir / "copilot"

    @property
    def copilot_db_path(self) -> Path:
        return self.copilot_dir / "copilot.db"

    @property
    def docs_dir(self) -> Path:
        return BASE_DIR / "docs"

    @property
    def ui_dir(self) -> Path:
        return BASE_DIR / "src" / "copilot" / "ui"


def load_settings() -> Settings:
    """Read current environment variables into a fresh Settings instance."""
    raw_mode = os.getenv("LLM_MODE", "auto").strip().lower()
    if raw_mode not in {"auto", "remote", "deterministic"}:
        raw_mode = "auto"

    raw_ui_impl = os.getenv("UI_IMPL", "legacy").strip().lower()
    if raw_ui_impl not in {"legacy", "web"}:
        raw_ui_impl = "legacy"

    raw_jev_mode = os.getenv("JEV_MODE", "off").strip().lower()
    if raw_jev_mode not in {"off", "auto"}:
        raw_jev_mode = "off"
    llm_api_key = os.getenv("LLM_API_KEY", "").strip()

    # SYSTEMONE_PROVIDER is optional; when unset (or invalid) it is inferred from the legacy JEV_MODE
    # so existing deployments behave exactly as before (SPEC-007 section 1.1 backward compatibility).
    raw_provider = os.getenv("SYSTEMONE_PROVIDER", "").strip().lower()
    if raw_provider not in {"off", "jev", "laya"}:
        raw_provider = ""
    if not raw_provider:
        raw_provider = "jev" if raw_jev_mode == "auto" else "off"
    # An explicit provider choice wins over JEV_MODE: "off" disables System-1, "jev"/"laya" enable it.
    effective_jev_mode = "off" if raw_provider == "off" else "auto"

    explicit_jev_base_url = os.getenv("JEV_BASE_URL", "").strip()
    explicit_jev_model = os.getenv("JEV_MODEL", "").strip()
    if raw_provider == "laya":
        jev_base_url = (
            os.getenv("LAYA_BASE_URL", "").strip() or explicit_jev_base_url or "http://127.0.0.1:8090/v1/systemone"
        )
        jev_model = os.getenv("LAYA_MODEL", "").strip() or explicit_jev_model or "convaiinnovations/laya-multilingual"
    else:
        jev_base_url = explicit_jev_base_url or "https://opencode.ai/zen/v1/systemone"
        jev_model = explicit_jev_model or "jev-1.13"

    return Settings(
        systemone_provider=raw_provider,
        port=int(os.getenv("PORT", "8000")),
        llm_mode=raw_mode,
        llm_base_url=os.getenv("LLM_BASE_URL", "https://api.openai.com/v1").strip().rstrip("/"),
        llm_api_key=os.getenv("LLM_API_KEY", "").strip(),
        llm_keyless_hosts=tuple(
            host.strip().lower() for host in os.getenv("LLM_KEYLESS_HOSTS", "").split(",") if host.strip()
        ),
        llm_model=os.getenv("LLM_MODEL", "gpt-4o-mini").strip(),
        rate_limit_rpm=max(1, int(os.getenv("RATE_LIMIT_RPM", "120"))),
        rate_limit_ip_rpm=max(0, int(os.getenv("RATE_LIMIT_IP_RPM", "0"))),
        prompt_max_history_turns=max(0, int(os.getenv("PROMPT_MAX_HISTORY_TURNS", "6"))),
        prompt_max_chars=max(1_000, int(os.getenv("PROMPT_MAX_CHARS", "12000"))),
        prompt_max_estimated_tokens=max(256, int(os.getenv("PROMPT_MAX_ESTIMATED_TOKENS", "3000"))),
        prompt_max_section_chars=max(200, int(os.getenv("PROMPT_MAX_SECTION_CHARS", "4000"))),
        prompt_max_draft_chars=max(200, int(os.getenv("PROMPT_MAX_DRAFT_CHARS", "1200"))),
        prompt_chars_per_token=max(1, int(os.getenv("PROMPT_CHARS_PER_TOKEN", "4"))),
        data_dir=_resolve_path(os.getenv("DATA_DIR", "data")),
        storage_dir=_resolve_path(os.getenv("STORAGE_DIR", ".storage")),
        ui_impl=raw_ui_impl,
        web_dist_dir=_resolve_path(os.getenv("WEB_DIST_DIR", str(BASE_DIR / "web" / "dist"))),
        toolbox_port=int(os.getenv("TOOLBOX_PORT", "8001")),
        altpay_base_url=os.getenv("ALTPAY_BASE_URL", "").strip().rstrip("/"),
        jev_mode=effective_jev_mode,
        jev_base_url=jev_base_url.rstrip("/"),
        # Reuse the already-configured OpenCode token unless a dedicated JEV_API_KEY is provided.
        jev_api_key=(os.getenv("JEV_API_KEY", "").strip() or llm_api_key),
        jev_model=jev_model,
        jev_timeout_seconds=max(0.5, float(os.getenv("JEV_TIMEOUT_SECONDS", "3.0"))),
        log_level=os.getenv("LOG_LEVEL", "INFO").strip().upper(),
        log_format=os.getenv("LOG_FORMAT", "json").strip().lower(),
        langfuse_public_key=os.getenv("LANGFUSE_PUBLIC_KEY", "").strip(),
        langfuse_secret_key=os.getenv("LANGFUSE_SECRET_KEY", "").strip(),
        langfuse_host=os.getenv("LANGFUSE_HOST", "https://cloud.langfuse.com").strip().rstrip("/"),
        enable_test_hooks=os.getenv("ENABLE_TEST_HOOKS", "").strip() == "1",
        allowed_hosts=tuple(
            h.strip() for h in os.getenv("ALLOWED_HOSTS", "localhost,127.0.0.1").split(",") if h.strip()
        ),
        topic_engine=(os.getenv("TOPIC_ENGINE", "lr").strip().lower() or "lr"),
    )


settings = load_settings()
