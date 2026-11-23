"""The single money formatter shared by the chat service and the AltPay vendor.

Money is integer cents end-to-end (``*_cents``); this is the one place it is rendered for a human:
two decimals and a thousands separator, e.g. ``$3,779.06 USD``.
"""

from __future__ import annotations


def fmt_money(cents: int | float, currency: str = "USD") -> str:
    """Format integer cents as a human-readable amount: ``$1,234.56 USD``.

    Pass an empty ``currency`` for a suffix-less amount (``$1,234.56``) when the context already
    names the currency (the AltPay budget) or for a mechanism price tag (``$0.01``).
    """
    amount = f"${int(cents) / 100:,.2f}"
    return f"{amount} {currency}" if currency else amount
