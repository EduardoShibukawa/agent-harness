"""Single source of truth for cross-layer limits (Phase 4 quality gate).

Every bound below is declared exactly once here and imported by every layer that enforces it: the
chat app (``src/copilot/app.py``: request fields and history query bounds), the copilot's own store
(``src/copilot/store/``: history pagination and the approval claim lease), and the AltPay router and
ledger (``altpay/router.py``: clock advance; ``altpay/infrastructure/ledger.py``: weekly budget). No
other module may re-declare a literal for one of these limits; ``tests/contract/test_limits_contract.py``
enforces that rule and checks that annotations and store checks agree end to end.

It lives in ``common/`` (ARCH-32): a leaf that imports nothing from ``altpay``, ``src`` or ``etl``, so
the vendor and the product share it without depending on each other.
"""

from __future__ import annotations

import re

# --- Chat request limits ------------------------------------------------------------------------
MAX_MESSAGE_CHARS = 4000
# A 4000-char message is ~16 KB; bodies above this are refused with 413 before parsing.
MAX_BODY_BYTES = 64 * 1024

# --- Conversation identity ----------------------------------------------------------------------
# Used for URL recoverability, history rows and POST /chat's conversation_id.
CONVERSATION_ID_RE = re.compile(r"[A-Za-z0-9_-]{1,128}")

# --- History pagination / bounds ----------------------------------------------------------------
HISTORY_MAX_LIMIT = 100
SQLITE_MAX_INT = 2**63 - 1

# --- Virtual clock / approval lease --------------------------------------------------------------
MAX_ADVANCE_DAYS = 366.0
APPROVAL_CLAIM_LEASE_SECONDS = 30.0

# --- Weekly AltPay budget (USD cents, Monday-Sunday, no rollover) ---------------------------------
WEEKLY_BUDGET_CENTS = 50000

__all__ = [
    "APPROVAL_CLAIM_LEASE_SECONDS",
    "CONVERSATION_ID_RE",
    "HISTORY_MAX_LIMIT",
    "MAX_ADVANCE_DAYS",
    "MAX_BODY_BYTES",
    "MAX_MESSAGE_CHARS",
    "SQLITE_MAX_INT",
    "WEEKLY_BUDGET_CENTS",
]
