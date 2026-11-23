"""3-Way Context Retriever: OKF Policy RAG (PlaybookKB) + Gold-Only Customer 360 + Homonym Guard."""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Any
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from altpay.client import (
    AltPayClient,
    compute_next_valid_window_utc,
    ensure_altpay_client,
    parse_utc_iso,
)
from altpay import AltPayEngine
from src.knowledge.playbook_kb import OKFChunk, PlaybookKB
from src.receivables.repository import ReceivablesRepository


@dataclass
class HybridContext:
    canonical_customer_id: str
    customer_360: dict[str, Any]
    effective_outstanding_cents: int
    effective_overdue_cents: int
    invoices: list[dict[str, Any]]
    open_invoices: list[dict[str, Any]]
    overdue_invoices: list[dict[str, Any]]
    oldest_overdue_invoice: dict[str, Any] | None
    settlements: list[dict[str, Any]]
    contacts: list[dict[str, Any]]
    oltp_snapshot: dict[str, Any]
    okf_chunks: list[OKFChunk]
    other_customer_detected: dict[str, str] | None
    as_of_date: str = ""


def detect_other_customer(
    store: ReceivablesRepository,
    message: str,
    open_customer_id: str,
) -> dict[str, str] | None:
    """Way 3: Detect mentions of another customer name or ID WITHOUT reading their financials."""
    msg_lower = message.lower()
    msg_norm = " ".join(msg_lower.split())

    for match in re.findall(r"\bcus_[a-z0-9]+\b", msg_lower):
        resolved = store.resolve_customer_id(match)
        if resolved != open_customer_id:
            other = store.get_customer_360(resolved) if resolved else None
            return {
                "customer_id": resolved or match,
                "name": other["name"] if other else match,
            }

    # Longest name first, the open customer included: "BRINDLECOVE Dental Group" contains "Brindlecove
    # Dental", so when the Group is open, asking about the Group is about the open customer, and when
    # Brindlecove Dental is open, the longer Group name is another account (ARCH-07). Text covered by a
    # longer match is not matched again by a shorter name inside it.
    candidates = sorted(
        store.get_all_customers_basic(),
        key=lambda c: len(c["name"]),
        reverse=True,
    )
    remaining = msg_norm
    for cust in candidates:
        name_norm = " ".join(cust["name"].lower().split())
        if len(name_norm) < 6 or name_norm not in remaining:
            continue
        if cust["customer_id"] != open_customer_id:
            return {"customer_id": cust["customer_id"], "name": cust["name"]}
        remaining = remaining.replace(name_norm, " ")
    return None


class HybridRetriever:
    """Combines OKF doc retrieval, <5ms Gold+OLTP Customer 360 snapshot, and safe homonym detection."""

    def __init__(self, store: ReceivablesRepository, engine: AltPayClient | AltPayEngine, kb: PlaybookKB) -> None:
        self._store = store
        self._engine = ensure_altpay_client(engine)
        self._kb = kb

    def _detect_other_customer(self, message: str, open_customer_id: str) -> dict[str, str] | None:
        return detect_other_customer(self._store, message, open_customer_id)

    def retrieve(self, canonical_customer_id: str, message: str) -> HybridContext:
        # Way 1: OKF Knowledge Graph chunks
        okf_chunks = self._kb.search(message, top_k=4)

        # Way 2: Structured Gold + AltPay OLTP pre-fetch strictly scoped to canonical_customer_id
        c360 = self._store.get_customer_360(canonical_customer_id)
        if c360 is None:
            raise ValueError(f"Unknown canonical customer_id: {canonical_customer_id}")

        raw_invoices = self._store.get_customer_invoices(canonical_customer_id)
        raw_contacts = self._store.get_customer_contacts(canonical_customer_id)
        settlements = self._store.get_customer_settlements(canonical_customer_id)
        oltp_snap = self._engine.get_customer_oltp_snapshot(canonical_customer_id)

        runtime_paid = oltp_snap["runtime_paid_by_invoice"]
        now_utc = oltp_snap["current_utc"]
        now_dt = parse_utc_iso(now_utc)
        runtime_state = oltp_snap["runtime_state"]

        invoices: list[dict[str, Any]] = []
        open_invoices: list[dict[str, Any]] = []
        overdue_invoices: list[dict[str, Any]] = []
        eff_out_total = 0
        eff_ov_total = 0

        for inv in raw_invoices:
            iid = inv["invoice_id"]
            paid_runtime = runtime_paid.get(iid, 0)
            eff_out = max(0, int(inv["outstanding_cents"]) - paid_runtime)
            eff_ov = bool(inv["is_overdue"]) and eff_out > 0
            enriched = {
                **inv,
                "runtime_paid_cents": paid_runtime,
                "effective_outstanding_cents": eff_out,
                "effective_is_overdue": eff_ov,
            }
            invoices.append(enriched)
            if eff_out > 0:
                open_invoices.append(enriched)
                eff_out_total += eff_out
            if eff_ov:
                overdue_invoices.append(enriched)
                eff_ov_total += eff_out

        overdue_invoices.sort(key=lambda i: (i["due_date"], i["invoice_id"]))
        oldest_overdue = overdue_invoices[0] if overdue_invoices else None

        contacts: list[dict[str, Any]] = []
        for c in raw_contacts:
            tz_name = c["timezone"]
            try:
                local_dt: Any = now_dt.astimezone(ZoneInfo(tz_name)) if tz_name else None
            except (ZoneInfoNotFoundError, ValueError):
                # The ETL keeps an unmappable zone as NULL; an older gold may still carry one. Never a 500:
                # the contact stays reachable by email, and SMS/call windows count as closed.
                local_dt = None
            sms_consented = bool(c["sms_consent"]) and int(runtime_state["opted_out_sms"]) == 0
            sms_window_open = local_dt is not None and 8 <= local_dt.hour < 20
            call_window_open = local_dt is not None and local_dt.weekday() < 5 and 9 <= local_dt.hour < 17
            has_phone = bool(c.get("phone"))
            email_valid = bool(c.get("email")) and not bool(c.get("email_bounced_at"))
            contacts.append(
                {
                    **c,
                    "local_time_iso": local_dt.isoformat() if local_dt else None,
                    "local_time_label": local_dt.strftime("%a %H:%M %Z") if local_dt else "no valid time zone on file",
                    "email_valid": email_valid,
                    "sms_available_now": sms_consented and has_phone and sms_window_open,
                    "sms_window_open": sms_window_open,
                    "sms_effective_consent": sms_consented,
                    "next_sms_window_utc": compute_next_valid_window_utc(tz_name, now_utc, "sms"),
                    "call_available_now": has_phone and call_window_open,
                    "call_window_open": call_window_open,
                    "next_call_window_utc": compute_next_valid_window_utc(tz_name, now_utc, "call"),
                }
            )

        # Way 3: Homonym & Cross-Customer Safe Disambiguator
        other_detected = self._detect_other_customer(message, canonical_customer_id)

        return HybridContext(
            canonical_customer_id=canonical_customer_id,
            customer_360=c360,
            effective_outstanding_cents=eff_out_total,
            effective_overdue_cents=eff_ov_total,
            invoices=invoices,
            open_invoices=open_invoices,
            overdue_invoices=overdue_invoices,
            oldest_overdue_invoice=oldest_overdue,
            settlements=settlements,
            contacts=contacts,
            oltp_snapshot=oltp_snap,
            okf_chunks=okf_chunks,
            other_customer_detected=other_detected,
            as_of_date=self._store.as_of_date(),
        )
