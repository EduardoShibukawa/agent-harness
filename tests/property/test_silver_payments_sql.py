"""ARCH-04 sample: the payments silver step in SQL writes exactly what the row-by-row Python did.

`reference_process_payments` is the Python implementation the SQL replaced, kept here verbatim as
the oracle. Both run on the real bronze rows and on a synthetic batch with every case the step
handles; the silver Parquet must be byte-identical and the quarantine and rewrite records equal.
"""

from __future__ import annotations

import csv
from pathlib import Path
from typing import Any

import duckdb
import pytest

from etl.common.io import copy_table_to_parquet
from etl.common.normalizers import is_iso_date, normalize_optional_text, parse_amount_cents, parse_flexible_date
from etl.common.quarantine import QuarantineCollector, first_unparseable, unparseable_payload
from etl.silver.invoices import InvoiceSilverContext
from etl.silver.payments import process_payments
from etl.silver.payout_items import PayoutItemsSilverContext

ROOT = Path(__file__).resolve().parents[2]
COLUMNS = ["payment_id", "invoice_id", "paid_at", "amount", "method", "processor_txn_id", "deleted"]


def reference_process_payments(conn, rows, silver_dir, quarantine, invoice_ctx, payout_items_ctx, rewrites=None):
    """The pre-ARCH-04 implementation of etl/silver/payments.py::process_payments, plus the ARCH-38
    quarantine of unparseable values that every Python silver step applies the same way."""
    active_payments: list[dict[str, Any]] = []
    for row in rows:
        pay_id = normalize_optional_text(row.get("payment_id")).lower()
        if normalize_optional_text(row.get("deleted")).lower() == "true":
            quarantine.add("payments/payments.csv", pay_id, "REJECTED", "DELETED_FLAG", row)
            continue
        active_payments.append(row)
    grouped_by_txn: dict[str, list[dict[str, Any]]] = {}
    for row in active_payments:
        txn_id = normalize_optional_text(row.get("processor_txn_id")).lower()
        grouped_by_txn.setdefault(txn_id, []).append(row)
    silver_payments: list[tuple[Any, ...]] = []
    referenced_payment_ids = payout_items_ctx.referenced_payment_ids
    invoice_number_to_id = invoice_ctx.invoice_number_to_id
    for txn_id, group in grouped_by_txn.items():
        chosen = group[0]
        if len(group) > 1:
            for candidate in group:
                if normalize_optional_text(candidate.get("payment_id")).lower() in referenced_payment_ids:
                    chosen = candidate
                    break
            for other in group:
                other_id = normalize_optional_text(other.get("payment_id")).lower()
                chosen_id = normalize_optional_text(chosen.get("payment_id")).lower()
                if other_id != chosen_id:
                    quarantine.add("payments/payments.csv", other_id, "REJECTED", "DUPLICATE_PROCESSOR_TXN_ID", other)
        pay_id = normalize_optional_text(chosen.get("payment_id")).lower()
        # ARCH-40: the kept id stays (settlement links to it); its values come from the first readable copy,
        # referenced first. With no readable copy the payment is unparseable (and refuses the publish).
        readable = [r for r in group if not first_unparseable(r, amounts=("amount",), dates=("paid_at",))]
        readable.sort(key=lambda r: normalize_optional_text(r.get("payment_id")).lower() not in referenced_payment_ids)
        if not readable:
            bad = first_unparseable(chosen, amounts=("amount",), dates=("paid_at",))
            quarantine.add("payments/payments.csv", pay_id, "REJECTED", bad[0], unparseable_payload(chosen, bad[1]))
            continue
        values = readable[0]
        if values is not chosen and rewrites is not None:
            rewrites.add("payments/payments.csv", pay_id, "REWRITTEN", "VALUES_FROM_DUPLICATE", chosen)
        raw_iid = normalize_optional_text(values.get("invoice_id"))
        if raw_iid.upper().startswith("QL-"):
            resolved_iid = invoice_number_to_id.get(raw_iid.upper(), raw_iid.lower())
            if rewrites is not None:
                rewrites.add("payments/payments.csv", pay_id, "REWRITTEN", "PAYMENT_RESOLVED_BY_NUMBER", values)
        else:
            resolved_iid = raw_iid.lower()
            if rewrites is not None and raw_iid != resolved_iid:
                rewrites.add("payments/payments.csv", pay_id, "REWRITTEN", "INVOICE_REF_NORMALIZED", values)
        if rewrites is not None and not is_iso_date(values.get("paid_at")):
            rewrites.add("payments/payments.csv", pay_id, "REWRITTEN", "DATE_NORMALIZED", values)
        silver_payments.append(
            (
                pay_id,
                resolved_iid,
                parse_flexible_date(values.get("paid_at")),
                parse_amount_cents(values.get("amount")),
                normalize_optional_text(values.get("method")).lower(),
                txn_id,
            )
        )
    conn.execute(
        """
        CREATE TEMP TABLE silver_payments (
            payment_id VARCHAR, invoice_id VARCHAR, paid_at DATE,
            amount_cents BIGINT, method VARCHAR, processor_txn_id VARCHAR
        );
        """
    )
    conn.executemany("INSERT INTO silver_payments VALUES (?, ?, ?, ?, ?, ?)", silver_payments)
    copy_table_to_parquet(conn, "silver_payments", silver_dir / "payments.parquet")


def _bronze(conn: duckdb.DuckDBPyConnection, rows: list[dict[str, Any]]) -> None:
    cols = ", ".join(f"{c} VARCHAR" for c in COLUMNS)
    conn.execute(f"CREATE OR REPLACE TEMP TABLE bronze_payments ({cols}, _source_file VARCHAR, _row_number BIGINT)")
    conn.executemany(
        f"INSERT INTO bronze_payments VALUES ({', '.join('?' * (len(COLUMNS) + 2))})",
        [[r.get(c) for c in COLUMNS] + [r["_source_file"], r["_row_number"]] for r in rows],
    )


def _run(impl, rows, tmp: Path, numbers: dict[str, str], referenced: set[str]):
    conn = duckdb.connect()
    _bronze(conn, rows)
    tmp.mkdir()
    quarantine, rewrites = QuarantineCollector(), QuarantineCollector()
    contexts = (InvoiceSilverContext(numbers), PayoutItemsSilverContext(referenced))
    if impl is process_payments:  # the SQL step reads bronze_payments itself; no rows in Python (ARCH-04)
        impl(conn, tmp, quarantine, *contexts, rewrites)
    else:
        impl(conn, rows, tmp, quarantine, *contexts, rewrites)
    conn.close()
    return (tmp / "payments.parquet").read_bytes(), quarantine.records, rewrites.records


def _rows(raw: list[dict[str, str | None]]) -> list[dict[str, Any]]:
    return [
        {**{c: r.get(c) for c in COLUMNS}, "_source_file": "payments/payments.csv", "_row_number": i}
        for i, r in enumerate(raw, start=1)
    ]


def _assert_same(rows, tmp_path: Path, numbers: dict[str, str], referenced: set[str]) -> None:
    expected = _run(reference_process_payments, rows, tmp_path / "python", numbers, referenced)
    actual = _run(process_payments, rows, tmp_path / "sql", numbers, referenced)
    assert actual[1] == expected[1], "quarantine records differ"
    assert actual[2] == expected[2], "rewrite records differ"
    assert actual[0] == expected[0], "silver/payments.parquet differs"


def test_the_real_export_gives_identical_bytes_and_audit_records(tmp_path: Path) -> None:
    with (ROOT / "data" / "payments" / "payments.csv").open(newline="", encoding="utf-8") as handle:
        raw = [{k: (v if v != "" else None) for k, v in r.items()} for r in csv.DictReader(handle)]
    with (ROOT / "data" / "billing" / "invoices.csv").open(newline="", encoding="utf-8") as handle:
        numbers = {r["number"].strip().upper(): r["invoice_id"].strip().lower() for r in csv.DictReader(handle)}
    with (ROOT / "data" / "settlement" / "payout_items.csv").open(newline="", encoding="utf-8") as handle:
        referenced = {r["payment_id"].strip().lower() for r in csv.DictReader(handle) if r["deleted"] != "true"}
    rows = _rows(raw)
    assert len(rows) == 1715
    _assert_same(rows, tmp_path, numbers, referenced)


def test_every_case_the_step_handles_gives_identical_results(tmp_path: Path) -> None:
    raw = [
        {
            "payment_id": "pay_a",
            "invoice_id": "inv_1",
            "paid_at": "2031-03-01",
            "amount": "1000",
            "processor_txn_id": "t1",
        },
        {
            "payment_id": " PAY_B ",
            "invoice_id": "QL-00001",
            "paid_at": "03/02/2031",
            "amount": "$1,234.50",
            "method": " Card ",
            "processor_txn_id": "T2",
        },
        {
            "payment_id": "pay_c",
            "invoice_id": " ql-00002 ",
            "paid_at": "1904040000",
            "amount": "1.090,96 CAD",
            "processor_txn_id": "t3",
        },
        {
            "payment_id": "pay_d",
            "invoice_id": "QL-99999",
            "paid_at": "2031-03-04T23:30:00-05:00",
            "amount": "N/A",
            "processor_txn_id": "t4",
        },
        {
            "payment_id": "pay_e",
            "invoice_id": " INV_2 ",
            "paid_at": "2031-03-05",
            "amount": "500",
            "processor_txn_id": "t5",
            "deleted": "true",
        },
        # Duplicates: the second copy is the one a payout references, so it wins.
        {
            "payment_id": "pay_f1",
            "invoice_id": "inv_3",
            "paid_at": "2031-03-06",
            "amount": "700",
            "processor_txn_id": "t6",
        },
        {
            "payment_id": "pay_f2",
            "invoice_id": "inv_3",
            "paid_at": "2031-03-06",
            "amount": "700",
            "processor_txn_id": "T6 ",
        },
        # Duplicates nobody references: the first copy wins; a same-id third copy is not quarantined.
        {"payment_id": "pay_g1", "invoice_id": "inv_4", "paid_at": "-", "amount": "-25", "processor_txn_id": "t7"},
        {"payment_id": "pay_g2", "invoice_id": "inv_4", "paid_at": None, "amount": "(1.50)", "processor_txn_id": "t7"},
        {
            "payment_id": "PAY_G1",
            "invoice_id": "inv_4",
            "paid_at": "2031-03-07",
            "amount": "25",
            "processor_txn_id": "t7",
        },
        # Two payments with no processor txn id are grouped together, as before.
        {"payment_id": "pay_h1", "invoice_id": "inv_5", "paid_at": "2031-03-08", "amount": "10"},
        {
            "payment_id": "pay_h2",
            "invoice_id": "inv_6",
            "paid_at": "2031-03-08",
            "amount": "20",
            "processor_txn_id": "null",
        },
        {
            "payment_id": "pay_i",
            "invoice_id": "inv_7",
            "paid_at": "2031-03-09",
            "amount": "30",
            "processor_txn_id": "t1",
            "deleted": " TRUE ",
        },
    ]
    numbers = {"QL-00001": "inv_1", "QL-00002": "inv_2"}
    _assert_same(_rows(raw), tmp_path, numbers, {"pay_f2", "pay_a"})


@pytest.mark.parametrize("amount", ["12,34,56", "1.2345", "abc", "9223372036854775808"])
def test_an_unparseable_value_is_quarantined_the_same_way_by_both_paths(tmp_path: Path, amount: str) -> None:
    """ARCH-38 (was: "still fails the run"): one bad amount or date no longer aborts the step; both paths
    quarantine the same row with the same reason, row number and column, and keep the rest."""
    rows = _rows(
        [
            {
                "payment_id": "pay_ok",
                "invoice_id": "inv_1",
                "paid_at": "2031-03-01",
                "amount": "100",
                "processor_txn_id": "t0",
            },
            {
                "payment_id": "pay_x",
                "invoice_id": "inv_1",
                "paid_at": "2031-03-01",
                "amount": amount,
                "processor_txn_id": "t1",
            },
            {
                "payment_id": "pay_d",
                "invoice_id": "inv_1",
                "paid_at": "2031-02-30",
                "amount": "5",
                "processor_txn_id": "t2",
            },
            # The duplicate is quarantined as a duplicate, the kept copy as unparseable.
            {
                "payment_id": "pay_y1",
                "invoice_id": "QL-00001",
                "paid_at": "garbage",
                "amount": "7",
                "processor_txn_id": "t3",
            },
            {
                "payment_id": "pay_y2",
                "invoice_id": "QL-00001",
                "paid_at": "2031-03-02",
                "amount": "7",
                "processor_txn_id": "t3",
            },
        ]
    )
    _assert_same(rows, tmp_path, {"QL-00001": "inv_1"}, set())
    _bytes, quarantined, _rewrites = _run(process_payments, rows, tmp_path / "again", {"QL-00001": "inv_1"}, set())
    reasons = [(r[2], r[4]) for r in quarantined]
    # ARCH-40 (was: the unreadable kept copy pay_y1 was quarantined and its readable twin rejected, so the
    # payment vanished): pay_y1 keeps its id with pay_y2's values, and only the true duplicate is rejected.
    assert reasons == [
        ("pay_x", "UNPARSEABLE_AMOUNT"),
        ("pay_d", "UNPARSEABLE_DATE"),
        ("pay_y2", "DUPLICATE_PROCESSOR_TXN_ID"),
    ]
    assert '"source_row": 2' in quarantined[0][5] and '"unparseable_column": "amount"' in quarantined[0][5]


def test_bronze_payments_never_become_python_rows(tmp_path: Path) -> None:
    """ARCH-04 next step: the SQL step's bronze table stays in DuckDB; only audited rows are read back."""
    from etl.bronze.ingest import SQL_SILVER_TABLES, ingest_bronze_layer

    conn = duckdb.connect()
    rows = ingest_bronze_layer(conn, ROOT / "data", tmp_path, "2031-03-31T14:00:00Z")
    assert SQL_SILVER_TABLES == {"payments"} and rows["payments"] is None
    assert all(rows[key] for key in rows if key != "payments")
    assert conn.execute("SELECT count(*) FROM bronze_payments").fetchone()[0] == 1715
