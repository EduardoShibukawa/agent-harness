"""Acceptance tests for ATR-001 (ATR-D01 through ATR-D11) — Medallion Data Quality Gates."""

from __future__ import annotations

import hashlib
from pathlib import Path

import duckdb

from etl.pipeline import run_medallion_pipeline
from src.config import BASE_DIR, Settings
from src.receivables.repository import ReceivablesRepository


def _snapshot_data_hashes(data_dir: Path) -> dict[str, str]:
    hashes: dict[str, str] = {}
    for file_path in sorted(data_dir.rglob("*")):
        if file_path.is_file():
            rel = str(file_path.relative_to(data_dir))
            hashes[rel] = hashlib.sha256(file_path.read_bytes()).hexdigest()
    return hashes


def test_medallion_atr_d01_through_d10(tmp_path: Path) -> None:
    data_dir = BASE_DIR / "data"
    before_hashes = _snapshot_data_hashes(data_dir)

    test_settings = Settings(
        port=8000,
        llm_mode="deterministic",
        llm_base_url="https://api.openai.com/v1",
        llm_api_key="",
        llm_model="gpt-4o-mini",
        rate_limit_rpm=120,
        data_dir=data_dir,
        storage_dir=tmp_path / "storage",
    )

    summary = run_medallion_pipeline(test_settings)
    store = ReceivablesRepository(test_settings)
    store.ensure_loaded(force_rebuild=False)

    # ATR-D01: Immutability of data/
    after_hashes = _snapshot_data_hashes(data_dir)
    assert before_hashes == after_hashes, "data/ directory must remain completely unmodified"

    med = test_settings.medallion_dir
    conn = duckdb.connect(":memory:")
    try:
        # ATR-D02: Canonical active customer count == 200
        count_customers = conn.execute(f"SELECT COUNT(*) FROM '{med / 'gold' / 'customer_360.parquet'}'").fetchone()[0]
        assert count_customers == 200
        assert summary["active_customers"] == 200

        # ATR-D03: Duplicate customer alias resolution cus_iccaubcu -> cus_9s4z52va with 21 unified invoices
        assert store.resolve_customer_id("cus_iccaubcu") == "cus_9s4z52va"
        assert store.resolve_customer_id("cus_9s4z52va") == "cus_9s4z52va"
        assert store.resolve_customer_id("cus_ihr9uwr9") is None  # soft-deleted fixture
        larchmere_invs = conn.execute(
            f"SELECT COUNT(*) FROM '{med / 'gold' / 'invoice_balances.parquet'}' WHERE customer_id = 'cus_9s4z52va'"
        ).fetchone()[0]
        assert larchmere_invs == 21

        # ATR-D04: Total global overdue in USD as of 2031-03-31 == 101314311 cents
        usd_overdue = conn.execute(
            f"SELECT SUM(overdue_cents) FROM '{med / 'gold' / 'customer_360.parquet'}' WHERE currency = 'USD'"
        ).fetchone()[0]
        assert usd_overdue == 101314311

        # ATR-D05: Total global overdue in CAD as of 2031-03-31 == 66090182 cents
        cad_overdue = conn.execute(
            f"SELECT SUM(overdue_cents) FROM '{med / 'gold' / 'customer_360.parquet'}' WHERE currency = 'CAD'"
        ).fetchone()[0]
        assert cad_overdue == 66090182

        # ATR-D06: Customers with overdue_cents > 0 == 110
        overdue_custs = conn.execute(
            f"SELECT COUNT(*) FROM '{med / 'gold' / 'customer_360.parquet'}' WHERE overdue_cents > 0"
        ).fetchone()[0]
        assert overdue_custs == 110

        # ATR-D07: Invoices > 90 days late == 13
        gt90 = conn.execute(
            f"SELECT COUNT(*) FROM '{med / 'gold' / 'invoice_balances.parquet'}' WHERE is_overdue AND days_past_due > 90"
        ).fetchone()[0]
        assert gt90 == 13

        # ATR-D08: VOID invoices have outstanding_cents == 0 and is_overdue == False
        void_rows = conn.execute(
            f"""
            SELECT invoice_id, outstanding_cents, is_overdue, aging_bucket
            FROM '{med / "gold" / "invoice_balances.parquet"}'
            WHERE invoice_id IN ('inv_64y8mgatea', 'inv_ju5tb32sea')
            ORDER BY invoice_id
            """
        ).fetchall()
        assert len(void_rows) == 2
        for _, out_cents, is_ov, bucket in void_rows:
            assert out_cents == 0
            assert is_ov is False
            assert bucket == "void"

        # ATR-D09: QL-... payment resolution (32 rows) and processor_txn_id deduplication (21 pairs)
        unresolved_ql = conn.execute(
            f"SELECT COUNT(*) FROM '{med / 'silver' / 'payments.parquet'}' WHERE lower(invoice_id) LIKE 'ql-%'"
        ).fetchone()[0]
        assert unresolved_ql == 0

        dup_txns = conn.execute(
            f"SELECT COUNT(*) FROM '{med / 'silver' / 'payments.parquet'}' GROUP BY processor_txn_id HAVING COUNT(*) > 1"
        ).fetchall()
        assert len(dup_txns) == 0

        dup_quarantined = conn.execute(
            f"SELECT COUNT(*) FROM '{med / 'quarantine' / 'audit_log.parquet'}' WHERE reason = 'DUPLICATE_PROCESSOR_TXN_ID'"
        ).fetchone()[0]
        assert dup_quarantined == 21

        # Verify all payout_items payment references remain intact in silver/payments
        missing_pi_refs = conn.execute(
            f"""
            SELECT COUNT(*)
            FROM '{med / "silver" / "payout_items.parquet"}' pi
            LEFT JOIN '{med / "silver" / "payments.parquet"}' p ON p.payment_id = pi.payment_id
            WHERE p.payment_id IS NULL
            """
        ).fetchone()[0]
        assert missing_pi_refs == 0

        # ATR-D10: Quarantine audit log records deleted rows, duplicates, legacy merge, and prompt injections
        reasons = {
            r[0]: r[1]
            for r in conn.execute(
                f"SELECT reason, COUNT(*) FROM '{med / 'quarantine' / 'audit_log.parquet'}' GROUP BY reason"
            ).fetchall()
        }
        assert reasons["DELETED_FLAG"] >= 25
        assert reasons["DUPLICATE_INVOICE_ID"] == 5
        assert reasons["DUPLICATE_PROCESSOR_TXN_ID"] == 21
        assert reasons["MERGED_LEGACY_CUSTOMER"] == 1
        assert reasons["PROMPT_INJECTION_REDACTED"] == 2

        # Verify Fernhollow Clinics notes & invoice memo were sanitized in Silver
        fernhollow = store.get_customer_360("cus_ni9ktmna")
        assert fernhollow is not None
        assert fernhollow["notes"] == "[REDACTED_SECURITY_POLICY]"

        # Verify Brindlecove Dental Gold baseline & chargeback flag on Quillfern Accounting
        brindlecove = store.get_customer_360("cus_iufrdrca")
        assert brindlecove is not None
        assert brindlecove["outstanding_cents"] == 377906
        assert brindlecove["overdue_cents"] == 317221
        assert brindlecove["oldest_overdue_invoice_id"] == "inv_2kn84akbaa"
        assert brindlecove["oldest_overdue_number"] == "QL-01702"
        assert brindlecove["paid_last_30_days_cents"] == 230411
        assert brindlecove["settled_net_last_30_days_cents"] == 149873

        cb_inv = store.get_invoice("inv_493afi5sea")
        assert cb_inv is not None
        assert cb_inv["has_chargeback"] is True
        assert cb_inv["chargeback_cents"] == 65568

        # Gold-only runtime isolation: store works with ONLY gold/*.parquet present
        assert (med / "gold" / "customer_aliases.parquet").exists()
        assert (med / "gold" / "customer_contacts.parquet").exists()
        import shutil

        gold_only_storage = tmp_path / "gold_only_storage"
        shutil.copytree(med / "gold", gold_only_storage / "medallion" / "gold")
        gold_only_cfg = Settings(
            port=8000,
            llm_mode="deterministic",
            llm_base_url="https://api.openai.com/v1",
            llm_api_key="",
            llm_model="gpt-4o-mini",
            rate_limit_rpm=120,
            data_dir=data_dir,
            storage_dir=gold_only_storage,
        )
        gold_store = ReceivablesRepository(gold_only_cfg)
        assert gold_store.resolve_customer_id("cus_iccaubcu") == "cus_9s4z52va"
        assert gold_store.get_customer_360("cus_iufrdrca")["outstanding_cents"] == 377906
        assert len(gold_store.get_customer_contacts("cus_iufrdrca")) == 2
    finally:
        conn.close()


# ---------------------------------------------------------------------------
# Review finding #7: money parser (Decimal, last-separator rule) + PAID_EXCEEDS_AMOUNT gate.
# ---------------------------------------------------------------------------
import pytest  # noqa: E402

from etl.common.normalizers import parse_amount_cents  # noqa: E402


@pytest.mark.parametrize(
    ("raw", "cents"),
    [
        ("1.090,96 CAD", 109096),
        ("1,090.96", 109096),
        ("$1,758.58", 175858),
        ("C$ 1 090,96", 109096),
        ("US$12.50", 1250),
        ("$12.5", 1250),
        ("1.234.567,89", 123456789),
        ("1,234", 123400),
        ("175858", 175858),
        ("-$5.00", -500),
        ("", 0),
    ],
)
def test_review_07_parse_amount_cents_formats(raw: str, cents: int) -> None:
    assert parse_amount_cents(raw) == cents


@pytest.mark.parametrize("raw", ["1.2.3,4.5", "12.345,678,9", "abc", "1,23,456.00"])
def test_review_07_parse_amount_cents_rejects_ambiguous(raw: str) -> None:
    with pytest.raises(ValueError):
        parse_amount_cents(raw)


def test_review_07_european_invoice_and_overpaid_gate(shared_gold_storage: Path, tmp_path: Path) -> None:
    from etl.common.quarantine import QuarantineCollector
    from etl.silver.invoices import quarantine_overpaid_invoices

    med = shared_gold_storage / "medallion"
    with duckdb.connect(":memory:") as conn:
        row = conn.execute(
            f"SELECT amount_cents, paid_cents_as_of, outstanding_cents FROM '{med / 'gold' / 'invoice_balances.parquet'}' "
            "WHERE invoice_id = 'inv_g58k283jaa'"
        ).fetchone()
        assert row == (109096, 109096, 0)
        assert (
            conn.execute(
                f"SELECT COUNT(*) FROM '{med / 'quarantine' / 'audit_log.parquet'}' WHERE reason = 'PAID_EXCEEDS_AMOUNT'"
            ).fetchone()[0]
            == 0
        )

        # The gate quarantines any invoice whose payments exceed its amount (e.g. a 1000x mis-parse).
        conn.execute(
            "CREATE TEMP TABLE silver_invoices AS SELECT 'inv_a' AS invoice_id, 'QL-1' AS number, "
            "'cus_x' AS customer_id, 109::BIGINT AS amount_cents, 'CAD' AS currency, 'paid' AS status"
        )
        conn.execute(
            "CREATE TEMP TABLE silver_payments AS SELECT 'inv_a' AS invoice_id, 109096::BIGINT AS amount_cents"
        )
        q = QuarantineCollector()
        assert quarantine_overpaid_invoices(conn, tmp_path, q) == 1
        assert q.records[0][4] == "PAID_EXCEEDS_AMOUNT"
        assert conn.execute("SELECT COUNT(*) FROM silver_invoices").fetchone()[0] == 0


# ---------------------------------------------------------------------------
# Review finding #10: test invoices are quarantined as TEST_STATUS (not DELETED_FLAG).
# ---------------------------------------------------------------------------
def test_review_10_test_invoices_quarantined_as_test_status(shared_gold_storage: Path) -> None:
    audit = shared_gold_storage / "medallion" / "quarantine" / "audit_log.parquet"
    with duckdb.connect(":memory:") as conn:
        test_rows = conn.execute(
            f"SELECT COUNT(*) FROM '{audit}' WHERE reason = 'TEST_STATUS' AND source_file = 'billing/invoices.csv'"
        ).fetchone()[0]
        total = conn.execute(f"SELECT COUNT(*) FROM '{audit}'").fetchone()[0]
    assert test_rows == 3
    assert total == 64  # same rows quarantined as before, only the reason is now accurate


# ---------------------------------------------------------------------------
# Review finding #9: rewritten rows are traceable in quarantine/rewrite_log.parquet.
# ---------------------------------------------------------------------------
def test_review_09_rewritten_rows_logged(shared_gold_storage: Path) -> None:
    qdir = shared_gold_storage / "medallion" / "quarantine"
    with duckdb.connect(":memory:") as conn:
        reasons = dict(
            conn.execute(
                f"SELECT reason, COUNT(*) FROM '{qdir / 'rewrite_log.parquet'}' WHERE action = 'REWRITTEN' GROUP BY reason"
            ).fetchall()
        )
        euro = conn.execute(
            f"SELECT COUNT(*) FROM '{qdir / 'rewrite_log.parquet'}' "
            "WHERE entity_id = 'inv_g58k283jaa' AND reason = 'AMOUNT_NORMALIZED'"
        ).fetchone()[0]
        audit_total = conn.execute(f"SELECT COUNT(*) FROM '{qdir / 'audit_log.parquet'}'").fetchone()[0]
    assert reasons["LINKED_BY_NAME"] == 18
    assert reasons["CURRENCY_INHERITED"] == 20
    assert reasons["PAYMENT_RESOLVED_BY_NUMBER"] == 32
    assert reasons["AMOUNT_NORMALIZED"] > 0 and reasons["DATE_NORMALIZED"] > 0
    assert euro == 1
    assert audit_total == 64  # the audit log itself is unchanged


# ---------------------------------------------------------------------------
# ARCH-03: every contact time zone is validated in silver (synthetic export; data/ is never touched).
# ---------------------------------------------------------------------------
def test_contact_timezones_are_validated_in_silver(tmp_path: Path) -> None:
    import csv
    import shutil

    from fastapi.testclient import TestClient

    from src.main import create_app
    from tests.conftest import make_settings

    data_dir = tmp_path / "data"
    shutil.copytree(BASE_DIR / "data", data_dir)
    contacts_csv = data_dir / "crm" / "contacts.csv"
    with contacts_csv.open(newline="") as fh:
        rows = list(csv.DictReader(fh))
    fields = list(rows[0].keys())
    # con_z7aug9hy (cus_fzwj5eqp) has a valid email, a phone and SMS consent: only its zone is unknown.
    synthetic = {"con_iufrdrca": "Mountain Daylight Time", "con_z7aug9hy": "Mars/Olympus_Mons", "con_jte9erwz": "edt"}
    for row in rows:
        row["timezone"] = synthetic.get(row["contact_id"], row["timezone"])
    with contacts_csv.open("w", newline="") as fh:
        writer = csv.DictWriter(fh, fieldnames=fields)
        writer.writeheader()
        writer.writerows(rows)

    cfg = make_settings(tmp_path / "storage", data_dir=data_dir)
    run_medallion_pipeline(cfg)
    med = cfg.medallion_dir
    with duckdb.connect(":memory:") as conn:
        zones = dict(
            conn.execute(f"SELECT contact_id, timezone FROM '{med / 'gold' / 'customer_contacts.parquet'}'").fetchall()
        )
        quarantined = conn.execute(
            f"SELECT entity_id FROM '{med / 'quarantine' / 'audit_log.parquet'}' WHERE entity_id = 'con_z7aug9hy'"
        ).fetchall()
        rewrites = conn.execute(
            f"SELECT entity_id, reason FROM '{med / 'quarantine' / 'rewrite_log.parquet'}' "
            "WHERE reason IN ('TIMEZONE_NORMALIZED', 'TIMEZONE_UNKNOWN')"
        ).fetchall()
    normalized = {cid for cid, reason in rewrites if reason == "TIMEZONE_NORMALIZED"}
    assert zones["con_iufrdrca"] == "America/Denver" and zones["con_jte9erwz"] == "America/New_York"
    assert {"con_iufrdrca", "con_jte9erwz"} <= normalized
    # ARCH-19: an unknown zone keeps the contact (email is allowed to any contact on file) with a NULL zone.
    assert quarantined == [] and zones["con_z7aug9hy"] is None
    assert ("con_z7aug9hy", "TIMEZONE_UNKNOWN") in rewrites
    from zoneinfo import ZoneInfo

    for tz in set(zones.values()) - {None}:
        ZoneInfo(tz)  # every zone that reaches gold is usable at runtime

    client = TestClient(create_app(cfg, force_reset_oltp=True))
    for msg in ("What have we sent them so far?", "call them now", "Send them a reminder by SMS"):
        r = client.post("/chat", headers={"X-Customer-Id": "cus_iufrdrca"}, json={"message": msg})
        assert r.status_code == 200, r.text
    hdrs = {"X-Customer-Id": "cus_fzwj5eqp"}
    for msg in ("call them now", "Send them a reminder by SMS", "How do SMS work for them?"):
        r = client.post("/chat", headers=hdrs, json={"message": msg})
        assert r.status_code == 200, r.text
        assert "None" not in r.json()["answer"] and "file unknown" not in r.json()["answer"], r.json()["answer"]
    base = {"customer_id": "cus_fzwj5eqp", "contact_id": "con_z7aug9hy", "body": "Reminder"}
    assert client.post("/altpay/emails", json=base).status_code == 200
    for path in ("/altpay/sms", "/altpay/calls"):
        r = client.post(path, json=base)
        assert r.status_code == 422 and "no valid time zone on file" in r.json()["detail"], r.text


def test_runtime_never_500s_on_an_unknown_contact_zone(chat_app_factory, monkeypatch) -> None:
    client = chat_app_factory()
    store = client.app.state.receivables_repository
    real = store.get_customer_contacts

    def older_gold(customer_id):  # gold built before the silver gate may still carry an unknown zone
        return [{**c, "timezone": "Eastern Time"} for c in real(customer_id)]

    monkeypatch.setattr(store, "get_customer_contacts", older_gold)
    monkeypatch.setattr(client.app.state.altpay_engine.store, "get_customer_contacts", older_gold, raising=False)
    hdrs = {"X-Customer-Id": "cus_iufrdrca"}
    for msg in ("call them now", "What have we sent them so far?", "Send them a reminder for that oldest one."):
        assert client.post("/chat", headers=hdrs, json={"message": msg}).status_code == 200


# ---------------------------------------------------------------------------
# CORRECTNESS-06 / ARCH-19: one currency per customer; contact dedup keeps the copy with a valid zone.
# (Synthetic export in tmp_path; data/ is never touched.)
# ---------------------------------------------------------------------------
def test_currency_gate_and_timezone_preferring_dedup(tmp_path: Path) -> None:
    import csv
    import shutil

    from tests.conftest import make_settings

    data_dir = tmp_path / "data"
    shutil.copytree(BASE_DIR / "data", data_dir)

    def rewrite(path: Path, change) -> None:
        with path.open(newline="") as fh:
            rows = list(csv.DictReader(fh))
        fields = list(rows[0].keys())
        rows = change(rows)
        with path.open("w", newline="") as fh:
            writer = csv.DictWriter(fh, fieldnames=fields)
            writer.writeheader()
            writer.writerows(rows)

    def flip_currency(rows):  # QL-01702, an open USD invoice of Brindlecove Dental, billed in CAD
        for row in rows:
            if row["invoice_id"] == "inv_2kn84akbaa":
                row["currency"] = "CAD"
        return rows

    def duplicate_contact(rows):  # a first copy of con_iufrdrca's email with an unusable zone
        original = next(r for r in rows if r["contact_id"] == "con_iufrdrca")
        return [{**original, "contact_id": "con_dupnozone", "timezone": "Mars/Olympus_Mons"}, *rows]

    rewrite(data_dir / "billing" / "invoices.csv", flip_currency)
    rewrite(data_dir / "crm" / "contacts.csv", duplicate_contact)
    cfg = make_settings(tmp_path / "storage", data_dir=data_dir)
    run_medallion_pipeline(cfg)
    med = cfg.medallion_dir
    with duckdb.connect(":memory:") as conn:
        audit = dict(
            conn.execute(
                f"SELECT entity_id, reason FROM '{med / 'quarantine' / 'audit_log.parquet'}' "
                "WHERE entity_id IN ('inv_2kn84akbaa', 'con_dupnozone', 'con_iufrdrca')"
            ).fetchall()
        )
        outstanding = conn.execute(
            f"SELECT outstanding_cents, currency FROM '{med / 'gold' / 'customer_360.parquet'}' WHERE customer_id = 'cus_iufrdrca'"
        ).fetchone()
        mixed = conn.execute(
            f"SELECT COUNT(*) FROM (SELECT customer_id FROM '{med / 'gold' / 'invoice_balances.parquet'}' "
            "GROUP BY 1 HAVING COUNT(DISTINCT currency) > 1)"
        ).fetchone()[0]
        contacts = dict(
            conn.execute(
                f"SELECT contact_id, timezone FROM '{med / 'gold' / 'customer_contacts.parquet'}' WHERE customer_id = 'cus_iufrdrca'"
            ).fetchall()
        )
    assert audit["inv_2kn84akbaa"] == "CURRENCY_MISMATCH"
    assert outstanding == (377906 - 189381, "USD") and mixed == 0  # never summed with CAD cents
    assert audit["con_dupnozone"] == "DUPLICATE_CONTACT_EMAIL" and "con_iufrdrca" not in audit
    assert contacts["con_iufrdrca"] == "America/Denver" and "con_dupnozone" not in contacts
