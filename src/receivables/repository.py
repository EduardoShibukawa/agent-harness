"""Fast (< 5ms) thread-safe read-only Receivables Repository over Gold Parquet tables (SPEC-001, SPEC-004)."""

from __future__ import annotations

import json
import threading
from datetime import date
from typing import Any

import duckdb

from src.config import Settings, settings


def _iso(val: Any) -> str | None:
    if val is None:
        return None
    if isinstance(val, date):
        return val.isoformat()
    return str(val)


class ReceivablesRepository:
    """In-process cached read-only repository backed by DuckDB reads over Gold Parquet projections."""

    def __init__(self, app_settings: Settings | None = None) -> None:
        self._settings = app_settings or settings
        self._lock = threading.RLock()
        self._loaded = False
        self._aliases: dict[str, str] = {}
        self._customers: dict[str, dict[str, Any]] = {}
        self._customer_360: dict[str, dict[str, Any]] = {}
        self._contacts_by_customer: dict[str, list[dict[str, Any]]] = {}
        self._invoices_by_customer: dict[str, list[dict[str, Any]]] = {}
        self._invoice_by_id: dict[str, dict[str, Any]] = {}
        self._settlements_by_customer: dict[str, list[dict[str, Any]]] = {}
        self._customers_list: list[dict[str, Any]] = []

    def ensure_loaded(self, force_rebuild: bool = False) -> None:
        with self._lock:
            if self._loaded and not force_rebuild:
                return
            gold_c360 = self._settings.medallion_dir / "gold" / "customer_360.parquet"
            gold_contacts = self._settings.medallion_dir / "gold" / "customer_contacts.parquet"
            if not gold_c360.exists() or not gold_contacts.exists():
                raise FileNotFoundError(
                    f"Receivables Gold Parquet tables not found in '{self._settings.medallion_dir / 'gold'}'. "
                    "Run 'make pipeline' (python -m etl.pipeline) first."
                )
            self._load_from_parquet()
            self._loaded = True

    def _load_from_parquet(self) -> None:
        gold = self._settings.medallion_dir / "gold"
        conn = duckdb.connect(":memory:")
        try:
            aliases = {}
            for raw_id, canon_id in conn.execute(
                f"SELECT raw_customer_id, canonical_customer_id FROM '{gold / 'customer_aliases.parquet'}'"
            ).fetchall():
                aliases[raw_id] = canon_id

            customers: dict[str, dict[str, Any]] = {}
            c360: dict[str, dict[str, Any]] = {}
            rel = conn.execute(f"SELECT * FROM '{gold / 'customer_360.parquet'}' ORDER BY name ASC")
            cols = [d[0] for d in rel.description]
            customers_list: list[dict[str, Any]] = []
            for row in rel.fetchall():
                rec = dict(zip(cols, row))
                rec["created_at"] = _iso(rec.get("created_at"))
                cid = rec["customer_id"]
                customers[cid] = rec
                c360[cid] = rec
                customers_list.append(rec)

            contacts_by_cust: dict[str, list[dict[str, Any]]] = {}
            rel = conn.execute(
                f"SELECT * FROM '{gold / 'customer_contacts.parquet'}' ORDER BY CASE WHEN role = 'primary' THEN 0 ELSE 1 END, contact_id ASC"
            )
            cols = [d[0] for d in rel.description]
            for row in rel.fetchall():
                rec = dict(zip(cols, row))
                rec["email_bounced_at"] = _iso(rec.get("email_bounced_at"))
                contacts_by_cust.setdefault(rec["customer_id"], []).append(rec)

            invs_by_cust: dict[str, list[dict[str, Any]]] = {}
            inv_by_id: dict[str, dict[str, Any]] = {}
            rel = conn.execute(
                f"SELECT * FROM '{gold / 'invoice_balances.parquet'}' ORDER BY due_date ASC, invoice_id ASC"
            )
            cols = [d[0] for d in rel.description]
            for row in rel.fetchall():
                rec = dict(zip(cols, row))
                rec["issue_date"] = _iso(rec.get("issue_date"))
                rec["due_date"] = _iso(rec.get("due_date"))
                invs_by_cust.setdefault(rec["customer_id"], []).append(rec)
                inv_by_id[rec["invoice_id"]] = rec

            settlements_by_cust: dict[str, list[dict[str, Any]]] = {}
            rel = conn.execute(
                f"SELECT * FROM '{gold / 'settlement_reconciliation.parquet'}' ORDER BY paid_at DESC, payment_id ASC"
            )
            cols = [d[0] for d in rel.description]
            for row in rel.fetchall():
                rec = dict(zip(cols, row))
                rec["paid_at"] = _iso(rec.get("paid_at"))
                rec["payout_date"] = _iso(rec.get("payout_date"))
                settlements_by_cust.setdefault(rec["customer_id"], []).append(rec)

            self._aliases = aliases
            self._customers = customers
            self._customer_360 = c360
            self._contacts_by_customer = contacts_by_cust
            self._invoices_by_customer = invs_by_cust
            self._invoice_by_id = inv_by_id
            self._settlements_by_customer = settlements_by_cust
            self._customers_list = customers_list
        finally:
            conn.close()

    def _gold_meta(self) -> dict[str, Any]:
        meta_path = self._settings.medallion_dir / "gold" / "meta.json"
        if not meta_path.exists():
            raise FileNotFoundError(f"'{meta_path}' not found. Run 'make pipeline' (python -m etl.pipeline) first.")
        return dict(json.loads(meta_path.read_text(encoding="utf-8")))

    def as_of_date(self) -> str:
        """The export's as-of date (YYYY-MM-DD) written by the pipeline to gold/meta.json."""
        return str(self._gold_meta()["as_of"])[:10]

    def fx_usd_cad(self) -> float:
        """The export's fixed rate (1 USD = n CAD) from gold/meta.json."""
        return float(self._gold_meta()["fx"]["USD_CAD"])

    def resolve_customer_id(self, raw_customer_id: str | None) -> str | None:
        self.ensure_loaded()
        if not raw_customer_id:
            return None
        key = raw_customer_id.strip().lower()
        return self._aliases.get(key)

    def list_customers(self) -> list[dict[str, Any]]:
        self.ensure_loaded()
        return [dict(c) for c in self._customers_list]

    def get_customer_360(self, customer_id: str) -> dict[str, Any] | None:
        self.ensure_loaded()
        canon_id = self.resolve_customer_id(customer_id)
        if not canon_id:
            return None
        rec = self._customer_360.get(canon_id)
        return dict(rec) if rec else None

    def get_customer_contacts(self, customer_id: str) -> list[dict[str, Any]]:
        self.ensure_loaded()
        canon_id = self.resolve_customer_id(customer_id)
        if not canon_id:
            return []
        return [dict(c) for c in self._contacts_by_customer.get(canon_id, [])]

    def get_customer_invoices(self, customer_id: str) -> list[dict[str, Any]]:
        self.ensure_loaded()
        canon_id = self.resolve_customer_id(customer_id)
        if not canon_id:
            return []
        return [dict(i) for i in self._invoices_by_customer.get(canon_id, [])]

    def get_invoice(self, invoice_id: str) -> dict[str, Any] | None:
        self.ensure_loaded()
        rec = self._invoice_by_id.get(invoice_id.strip().lower())
        return dict(rec) if rec else None

    def get_customer_settlements(self, customer_id: str) -> list[dict[str, Any]]:
        self.ensure_loaded()
        canon_id = self.resolve_customer_id(customer_id)
        if not canon_id:
            return []
        return [dict(s) for s in self._settlements_by_customer.get(canon_id, [])]

    def get_all_customers_basic(self) -> list[dict[str, str]]:
        """Return only canonical IDs and names for safe homonym disambiguation."""
        self.ensure_loaded()
        return [{"customer_id": c["customer_id"], "name": c["name"]} for c in self._customers_list]


receivables_repository = ReceivablesRepository()
