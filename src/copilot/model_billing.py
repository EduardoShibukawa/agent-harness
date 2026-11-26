"""Model time billing for a chat turn (CORRECTNESS-01): reserve the worst case, settle the real time."""

from __future__ import annotations

from typing import Any

from altpay.client import AltPayClient, LedgerError


class ModelTimeBilling:
    """Holds, settles and releases AltPay model time ($0.50 per 15 s block) for one agent."""

    def __init__(self, altpay: AltPayClient) -> None:
        self._altpay = altpay

    def hold(self, max_seconds: float, customer_id: str, conversation_id: str, kind: str) -> str | None:
        """Reserve the call's worst case (its total deadline in 15s blocks) as a provisional debit before
        calling. None when the budget cannot cover it: the turn degrades, no call."""
        try:
            return str(
                self._altpay.reserve_model_time(
                    max_seconds=max_seconds,
                    customer_id=customer_id,
                    metadata={"conversation_id": conversation_id, "kind": kind},
                )["hold_id"]
            )
        except LedgerError as err:
            if err.status_code == 402:
                return None
            raise

    def settle(
        self, model_calls: list[dict[str, Any]], hold_id: str, kind: str, seconds: float | None, conversation_id: str
    ) -> None:
        """Bill the call's real time against its hold (never more than reserved), or release the hold
        when no call was made. The hold pays for it, so this debit cannot be refused."""
        if not seconds or seconds <= 0:
            self._altpay.release_model_time(hold_id=hold_id)
            return
        usage = self._altpay.settle_model_time(
            hold_id=hold_id, elapsed_seconds=seconds, metadata={"conversation_id": conversation_id, "kind": kind}
        )
        model_calls.append(
            {"kind": kind, "seconds": round(seconds, 3), "blocks": usage["blocks"], "cost_cents": usage["cost_cents"]}
        )

    def release(self, hold_id: str) -> None:
        self._altpay.release_model_time(hold_id=hold_id)

    def bill_simulated(
        self, model_calls: list[dict[str, Any]], seconds: float, customer_id: str, conversation_id: str
    ) -> None:
        """The chaos/latency hook's synthetic call, debited up front (a 402 propagates)."""
        usage = self._altpay.record_model_usage(
            elapsed_seconds=seconds,
            customer_id=customer_id,
            metadata={"conversation_id": conversation_id, "kind": "simulated"},
        )
        model_calls.append(
            {
                "kind": "simulated",
                "seconds": round(seconds, 3),
                "blocks": usage["blocks"],
                "cost_cents": usage["cost_cents"],
            }
        )
