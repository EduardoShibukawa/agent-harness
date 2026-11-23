"""ARCH-38: one unparseable value is quarantined with file, row and id; too many refuse the publish.

Before, a single "12,34,56" anywhere aborted the whole refresh with a message that named neither the
file nor the row. Now the row is quarantined (`UNPARSEABLE_AMOUNT` / `UNPARSEABLE_DATE`) and the rest
publishes; above 1% of a table the run fails, names file, row, id and value, and gold stays as it was.
Every export here is a temporary copy; `data/` is never touched.
"""

from __future__ import annotations

import csv
import hashlib
import json
import shutil
from pathlib import Path

import duckdb
import pytest

from etl.common.quarantine import UnparseableExportError
from etl.pipeline import run_medallion_pipeline
from tests.conftest import make_settings

ROOT = Path(__file__).resolve().parents[2]


def _export(tmp_path: Path, edits: dict[str, dict[int, dict[str, str]]]) -> Path:
    """A copy of data/ where edits[file][row_index] overrides columns (row_index 1 = first data row)."""
    target = tmp_path / "export"
    shutil.copytree(ROOT / "data", target)
    for rel, rows in edits.items():
        path = target / rel
        with path.open(newline="", encoding="utf-8") as handle:
            reader = csv.DictReader(handle)
            fields, data = reader.fieldnames, list(reader)
        for index, values in rows.items():
            data[index - 1].update(values)
        with path.open("w", newline="", encoding="utf-8") as handle:
            writer = csv.DictWriter(handle, fieldnames=fields)
            writer.writeheader()
            writer.writerows(data)
    return target


def _column(rel: str, index: int, column: str) -> str:
    with (ROOT / "data" / rel).open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle))[index - 1][column]


def _quarantined(storage: Path, reason: str) -> list[tuple[str, str, dict]]:
    path = storage / "medallion" / "quarantine" / "audit_log.parquet"
    rows = (
        duckdb.connect()
        .execute(
            f"SELECT source_file, entity_id, raw_payload FROM read_parquet('{path}') WHERE reason = ? ORDER BY quarantine_id",
            [reason],
        )
        .fetchall()
    )
    return [(source, entity, json.loads(payload)) for source, entity, payload in rows]


def _gold_hashes(storage: Path) -> dict[str, str]:
    gold = storage / "medallion" / "gold"
    return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(gold.iterdir())}


def _row_index(rel: str, predicate) -> int:
    with (ROOT / "data" / rel).open(newline="", encoding="utf-8") as handle:
        return next(i for i, row in enumerate(csv.DictReader(handle), start=1) if predicate(row))


@pytest.fixture(scope="module")
def good_storage(tmp_path_factory) -> Path:
    """A storage with a published gold from the real export, copied per test that must protect it."""
    storage = tmp_path_factory.mktemp("good") / "storage"
    run_medallion_pipeline(make_settings(storage))
    return storage


def _protected_copy(good_storage: Path, tmp_path: Path) -> Path:
    storage = tmp_path / "storage"
    shutil.copytree(good_storage, storage)
    return storage


QL_01702 = _row_index("billing/invoices.csv", lambda r: r["number"] == "QL-01702")
MONEY_CASES = [
    ("payments/payments.csv", 5, {"amount": "12,34,56"}, "amount='12,34,56'"),
    ("payments/payments.csv", 5, {"paid_at": "20310315"}, "paid_at='20310315'"),  # ARCH-43: not 1970-08-24
    ("payments/payments.csv", 5, {"paid_at": "2031-03-15junk"}, "paid_at='2031-03-15junk'"),
    ("billing/invoices.csv", QL_01702, {"amount": "12,34,56"}, "amount='12,34,56'"),
    ("billing/invoices.csv", 7, {"due_date": "2031-02-30"}, "due_date='2031-02-30'"),
    # ARCH-46: only fields that feed a balance (was: credit note issued_at, payout gross_cents, now kept as NULL).
    ("billing/credit_notes.csv", 1, {"amount_cents": "12,34,56"}, "amount_cents='12,34,56'"),
    ("settlement/payouts.csv", 1, {"payout_date": "31/31/2031"}, "payout_date='31/31/2031'"),
    ("payments/payments.csv", 5, {"paid_at": "3/15/31"}, "paid_at='3/15/31'"),  # ARCH-48: no two-digit year
    ("settlement/payout_items.csv", 1, {"amount_cents": "1.2345"}, "amount_cents='1.2345'"),
]


@pytest.mark.parametrize("rel, index, values, shown", MONEY_CASES, ids=[f"{c[0]}:{list(c[2])[0]}" for c in MONEY_CASES])
def test_one_unreadable_money_value_refuses_the_publish_and_names_the_row(
    good_storage: Path,
    tmp_path: Path,
    rel: str,
    index: int,
    values: dict,
    shown: str,
) -> None:
    """ARCH-40 (was: quarantined under 1% and published, so a payment showed up as debt and an invoice's
    debt vanished): a row that carries money is never dropped. One unreadable value refuses the publish,
    the error names file, row, id and value, and the previous gold keeps serving byte for byte."""
    storage = _protected_copy(good_storage, tmp_path)
    before = _gold_hashes(storage)
    export = _export(tmp_path, {rel: {index: values}})
    with pytest.raises(UnparseableExportError) as refused:
        run_medallion_pipeline(make_settings(storage, data_dir=export))
    message = str(refused.value)
    id_column = {
        "payments/payments.csv": "payment_id",
        "billing/invoices.csv": "invoice_id",
        "billing/credit_notes.csv": "credit_note_id",
        "settlement/payouts.csv": "payout_id",
        "settlement/payout_items.csv": "payout_item_id",
    }[rel]
    entity = _column(rel, index, id_column).strip().lower()
    assert f"{rel}: 1 of " in message and "rows with money are never dropped" in message
    assert f"row {index} id {entity} {shown}" in message
    assert _gold_hashes(storage) == before


def test_a_duplicated_payment_whose_kept_copy_is_unreadable_keeps_its_readable_twin(
    shared_gold_storage: Path,
    tmp_path: Path,
) -> None:
    """ARCH-40 [4]: the kept copy of a duplicated processor_txn_id is unreadable; its twin is the same payment.
    The payment keeps the id its payout references and the twin's values: QL-01054 stays paid, no debt is
    invented, and what reached the bank is unchanged."""
    with (ROOT / "data" / "payments" / "payments.csv").open(newline="", encoding="utf-8") as handle:
        rows = list(csv.DictReader(handle))
    con = duckdb.connect()
    base = shared_gold_storage / "medallion"
    kept_id, txn = con.execute(
        f"SELECT payment_id, processor_txn_id FROM read_parquet('{base}/silver/payments.parquet') p "
        f"JOIN read_parquet('{base}/gold/invoice_balances.parquet') i USING (invoice_id) WHERE i.number = 'QL-01054'"
    ).fetchone()
    copies = [i for i, r in enumerate(rows, start=1) if r["processor_txn_id"].strip().lower() == txn]
    assert len(copies) == 2
    kept_index = next(i for i in copies if rows[i - 1]["payment_id"].strip().lower() == kept_id)
    export = _export(tmp_path, {"payments/payments.csv": {kept_index: {"paid_at": "2031-02-30"}}})
    storage = tmp_path / "storage"
    run_medallion_pipeline(make_settings(storage, data_dir=export))

    gold = storage / "medallion" / "gold"
    query = "SELECT outstanding_cents FROM read_parquet('{}/invoice_balances.parquet') WHERE number = 'QL-01054'"
    assert con.execute(query.format(gold)).fetchone()[0] == con.execute(query.format(base / "gold")).fetchone()[0] == 0
    overdue = "SELECT sum(outstanding_cents) FROM read_parquet('{}/invoice_balances.parquet') WHERE is_overdue"
    assert con.execute(overdue.format(gold)).fetchone() == con.execute(overdue.format(base / "gold")).fetchone()
    settled = (
        "SELECT payment_id, gross_payment_cents, net_settled_cents, is_settled_in_bank "
        "FROM read_parquet('{}/settlement_reconciliation.parquet') WHERE payment_id = ?"
    )
    assert (
        con.execute(settled.format(gold), [kept_id]).fetchone()
        == con.execute(settled.format(base / "gold"), [kept_id]).fetchone()
    )
    rewrites = con.execute(
        f"SELECT entity_id FROM read_parquet('{storage}/medallion/quarantine/rewrite_log.parquet') "
        "WHERE reason = 'VALUES_FROM_DUPLICATE'"
    ).fetchall()
    assert rewrites == [(kept_id,)]

    # With no readable copy at all, the payment is unreadable: the publish is refused.
    both = _export(tmp_path / "both", {"payments/payments.csv": {i: {"paid_at": "2031-02-30"} for i in copies}})
    with pytest.raises(UnparseableExportError, match="payments/payments.csv: 1 of"):
        run_medallion_pipeline(make_settings(tmp_path / "both_storage", data_dir=both))


def test_contacts_tolerate_max_one_or_one_percent_and_customers_are_defaulted(tmp_path: Path) -> None:
    """Rows without money may still be quarantined (an address with an unknown bounce state is not emailed),
    up to max(1, 1%) of the table (ARCH-43); a customer's unreadable created_at is defaulted, never dropped."""
    data_before = {p: p.stat().st_mtime_ns for p in (ROOT / "data").rglob("*.csv")}
    cus_id = _column("crm/customers.csv", 3, "customer_id")
    # 338 contacts: max(1, 3) = 3 tolerated.
    tolerated = _export(
        tmp_path / "ok",
        {
            "crm/contacts.csv": {i: {"email_bounced_at": "20310315"} for i in (1, 2, 3)},
            "crm/customers.csv": {3: {"created_at": "not a date"}},
        },
    )
    storage = tmp_path / "tolerated"
    summary = run_medallion_pipeline(make_settings(storage, data_dir=tolerated))
    assert summary["quarantine_by_reason"]["UNPARSEABLE_DATE"] == 3
    bad = _quarantined(storage, "UNPARSEABLE_DATE")
    assert [(b[0], b[2]["source_row"], b[2]["unparseable_column"]) for b in bad] == [
        ("crm/contacts.csv", i, "email_bounced_at") for i in (1, 2, 3)
    ]
    gold = storage / "medallion" / "gold"
    con = duckdb.connect()
    assert con.execute(f"SELECT count(*) FROM read_parquet('{gold}/customer_360.parquet')").fetchone()[0] == 200
    assert (
        con.execute(
            f"SELECT count(*) FROM read_parquet('{gold}/customer_360.parquet') WHERE customer_id = ?",
            [cus_id.strip().lower()],
        ).fetchone()[0]
        == 1
    )

    broken = _export(
        tmp_path / "bad", {"crm/contacts.csv": {i: {"email_bounced_at": "20310315"} for i in (1, 2, 3, 4)}}
    )
    with pytest.raises(UnparseableExportError, match=r"crm/contacts.csv: 4 of 338 rows unparseable \(limit 3"):
        run_medallion_pipeline(make_settings(tmp_path / "broken", data_dir=broken))
    assert {p: p.stat().st_mtime_ns for p in (ROOT / "data").rglob("*.csv")} == data_before


def test_a_small_table_tolerates_one_row_where_rows_carry_no_money() -> None:
    """ARCH-43: int(n * 1%) was 0 under 100 rows; the limit is max(1, 1%), and 0 only for money tables."""
    from etl.common.quarantine import MONEY_TABLES, unparseable_limit

    assert unparseable_limit("crm/contacts.csv", 35) == 1 and unparseable_limit("crm/contacts.csv", 338) == 3
    assert all(unparseable_limit(table, 10_000) == 0 for table in MONEY_TABLES)


VOID_INDEX = _row_index("billing/invoices.csv", lambda r: r["invoice_id"].strip().lower() == "inv_64y8mgatea")
PAID_INDEX = _row_index("billing/invoices.csv", lambda r: r["number"] == "QL-00697")


def _nulled(storage: Path) -> list[tuple[str, str, str]]:
    path = storage / "medallion" / "quarantine" / "audit_log.parquet"
    rows = (
        duckdb.connect()
        .execute(
            f"SELECT source_file, entity_id, raw_payload FROM read_parquet('{path}') WHERE action = 'NULLED' "
            "ORDER BY quarantine_id"
        )
        .fetchall()
    )
    return [(source, entity, json.loads(payload)["unparseable_column"]) for source, entity, payload in rows]


def test_void_and_informational_fields_never_refuse_the_publish(shared_gold_storage: Path, tmp_path: Path) -> None:
    """ARCH-46 (a): zero tolerance only for what feeds a balance. A void invoice counts as 0, so its amount and
    due date are not validated; an invoice's issue/paid dates, a credit note's issue date and a payout's own
    gross/fees/net are informational. Each unreadable one is kept as NULL with a NULLED record, and every
    figure stays as it was."""
    export = _export(
        tmp_path,
        {
            "billing/invoices.csv": {
                VOID_INDEX: {"due_date": "2031-02-30", "amount": "12,34,56"},
                PAID_INDEX: {"paid_at": "2030-02-30", "issue_date": "3/15/31"},
            },
            "billing/credit_notes.csv": {1: {"issued_at": "31/31/2031"}},
            "settlement/payouts.csv": {1: {"gross_cents": "12,34,56"}},
        },
    )
    storage = tmp_path / "storage"
    run_medallion_pipeline(make_settings(storage, data_dir=export))
    void_id, paid_id = (
        _column("billing/invoices.csv", i, "invoice_id").strip().lower() for i in (VOID_INDEX, PAID_INDEX)
    )
    assert sorted(_nulled(storage)) == sorted(
        [
            ("billing/invoices.csv", void_id, "amount"),
            ("billing/invoices.csv", void_id, "due_date"),
            ("billing/invoices.csv", paid_id, "issue_date"),
            ("billing/invoices.csv", paid_id, "paid_at"),
            (
                "billing/credit_notes.csv",
                _column("billing/credit_notes.csv", 1, "credit_note_id").strip().lower(),
                "issued_at",
            ),
            (
                "settlement/payouts.csv",
                _column("settlement/payouts.csv", 1, "payout_id").strip().lower(),
                "gross_cents",
            ),
        ]
    )
    con = duckdb.connect()
    figures = (
        "SELECT sum(outstanding_cents) FILTER (is_overdue), count(*), sum(outstanding_cents) "
        "FROM read_parquet('{}/medallion/gold/invoice_balances.parquet')"
    )
    assert (
        con.execute(figures.format(storage)).fetchone() == con.execute(figures.format(shared_gold_storage)).fetchone()
    )
    settled = "SELECT sum(net_settled_cents) FROM read_parquet('{}/medallion/gold/settlement_reconciliation.parquet')"
    assert (
        con.execute(settled.format(storage)).fetchone() == con.execute(settled.format(shared_gold_storage)).fetchone()
    )
    status = json.loads((storage / "medallion" / "refresh_status.json").read_text())
    assert status["state"] == "ok"


def test_a_refused_refresh_keeps_serving_the_previous_gold_with_a_banner(good_storage: Path, tmp_path: Path) -> None:
    """ARCH-46 (b): a refused refresh leaves the previous gold byte for byte, records why beside it, and the
    workspace says so on every answer and screen until a refresh succeeds."""
    from fastapi.testclient import TestClient

    from src.main import create_app

    storage = _protected_copy(good_storage, tmp_path)
    before = _gold_hashes(storage)
    built_at = json.loads((storage / "medallion" / "gold" / "meta.json").read_text())["built_at_utc"]
    export = _export(tmp_path, {"billing/invoices.csv": {QL_01702: {"due_date": "2031-02-30"}}})
    with pytest.raises(UnparseableExportError):
        run_medallion_pipeline(make_settings(storage, data_dir=export))
    assert _gold_hashes(storage) == before
    status = json.loads((storage / "medallion" / "refresh_status.json").read_text())
    entity = _column("billing/invoices.csv", QL_01702, "invoice_id").strip().lower()
    assert status["state"] == "refused" and status["serving_built_at_utc"] == built_at
    assert status["problems"][0] | {"value": None} == {
        "file": "billing/invoices.csv",
        "row": QL_01702,
        "id": entity,
        "column": "due_date",
        "value": None,
        "rule": "rows with money are never dropped",
    }
    notice = status["notice"]
    assert notice.startswith(
        f"Data refresh refused at {status['refused_at_utc']}: billing/invoices.csv row {QL_01702} "
        f"id {entity}: due_date='2031-02-30' could not be read"
    )
    assert notice.endswith(f"; showing data from {built_at}.")

    with TestClient(create_app(make_settings(storage), force_reset_oltp=True)) as client:
        assert client.get("/health").json()["data_refresh"]["notice"] == notice
        body = client.post(
            "/chat", headers={"X-Customer-Id": "cus_iufrdrca"}, json={"message": "What do they owe right now?"}
        ).json()
        assert body["data_notice"] == notice and "3,779.06" in body["answer"]  # the previous figures, labelled

    run_medallion_pipeline(make_settings(storage))  # a good refresh clears the notice
    assert json.loads((storage / "medallion" / "refresh_status.json").read_text())["state"] == "ok"
    with TestClient(create_app(make_settings(storage), force_reset_oltp=True)) as client:
        assert client.get("/health").json()["data_refresh"]["notice"] is None


@pytest.mark.parametrize("has_previous_gold", [True, False])
def test_the_pipeline_command_explains_a_refusal_without_a_traceback(
    good_storage: Path,
    tmp_path: Path,
    has_previous_gold: bool,
) -> None:
    """`make run` runs `python -m etl.pipeline`: exit 3 keeps serving the previous data (and starts the app),
    exit 1 means there is nothing to serve. Either way the reason is one precise line, never a stack trace."""
    import os
    import subprocess
    import sys

    storage = _protected_copy(good_storage, tmp_path) if has_previous_gold else tmp_path / "empty"
    export = _export(tmp_path, {"billing/invoices.csv": {QL_01702: {"amount": "12,34,56"}}})
    result = subprocess.run(
        [sys.executable, "-m", "etl.pipeline"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        env={**os.environ, "DATA_DIR": str(export), "STORAGE_DIR": str(storage)},
    )
    assert "Traceback" not in result.stderr + result.stdout
    assert (
        f"billing/invoices.csv row {QL_01702} id inv_2kn84akbaa: amount='12,34,56' could not be read" in result.stderr
    )
    if has_previous_gold:
        assert result.returncode == 3 and "The previous data keeps serving" in result.stderr
    else:
        assert result.returncode == 1 and "There is no previous data to serve" in result.stderr
        assert "no previous data to show" in result.stderr


def test_make_run_starts_on_the_previous_data_after_a_refusal() -> None:
    makefile = (ROOT / "Makefile").read_text(encoding="utf-8")
    run = makefile.split("\nrun: sync", 1)[1].split("\n\n", 1)[0]
    assert "$(VENV_PY) -m etl.pipeline; rc=$$?;" in run and "if [ $$rc -eq 3 ]" in run
    assert "elif [ $$rc -ne 0 ]; then exit $$rc; fi" in run
