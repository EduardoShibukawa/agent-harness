"""The one domain-error shape both contexts map to HTTP 4xx (ARCH-32).

AltPay raises `LedgerError`, the copilot store raises `StoreError`; both are a `DomainError`
(`status_code` + `detail`), so the chat service maps either to a clean 4xx without the store
depending on the vendor's exception type."""

from __future__ import annotations


class DomainError(Exception):
    """A refusal with an HTTP status and a collector-readable detail (never a 500)."""

    def __init__(self, status_code: int, detail: str) -> None:
        super().__init__(detail)
        self.status_code = status_code
        self.detail = detail
