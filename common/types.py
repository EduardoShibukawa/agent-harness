"""Shared domain newtypes across AltPay and the Collections Copilot (ARCH-32, GOV-004 §3.4).

Lives in ``common/`` so both bounded contexts can share money-as-cents and tenant-scope types
without importing each other.
"""

from __future__ import annotations

from typing import NewType

Cents = NewType("Cents", int)
CanonicalCustomerId = NewType("CanonicalCustomerId", str)
TenantScope = NewType("TenantScope", CanonicalCustomerId)


def as_tenant_scope(canonical_customer_id: str) -> TenantScope:
    """Wrap an already-resolved canonical customer id in a TenantScope boundary type."""
    return TenantScope(CanonicalCustomerId(canonical_customer_id))


__all__ = [
    "CanonicalCustomerId",
    "Cents",
    "TenantScope",
    "as_tenant_scope",
]
