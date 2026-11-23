"""The copilot store's own error (ARCH-32): a `DomainError`, never AltPay's `LedgerError`."""

from __future__ import annotations

from common.errors import DomainError


class StoreError(DomainError):
    """A refusal from the copilot's own state (unknown or closed draft, bad pagination, a reused turn id)."""
