"""ARCH-04: the DuckDB normalizer macros return what the Python normalizers return.

A silver step moved to SQL must not change a single value, so every macro is checked against
its Python twin on hand-picked edge cases (including the inputs that must raise) and on every
raw value of the matching columns in data/.
"""

from __future__ import annotations

from pathlib import Path

import duckdb
import pytest

from etl.common.normalizers import (
    is_iso_date,
    normalize_optional_text,
    parse_amount_cents,
    parse_flexible_date,
    try_parse_amount,
    try_parse_date,
)
from etl.common.sql_macros import install_sql_macros

ROOT = Path(__file__).resolve().parents[2]
ERR = "error"

AMOUNTS = [
    "175858",
    "-5999",
    "0",
    "$1,758.58",
    "1.090,96 CAD",
    "C$ 1 090,96",
    "US$12.50",
    "1,234",
    "44,400.90",
    "$19,422.87",
    "(12.50)",
    "-$3.10",
    "9.999,99 CAD",
    "1,234,567.89",
    "1.234.567,89",
    "12.5",
    "0,5",
    "1,234.500",
    "1,234.567",
    "1.2345",
    "12,34,56",
    "1.234,56.78",
    "abc",
    "$",
    ",50",
    "1'234.50",
    " 1,234.50 usd ",
    "",
    None,
    "N/A",
    "1,23",
    "123.4567",
    "cad 7",
    "1.000.000",
    "12,3456",
]
DATES = [
    "2031-03-11",
    "03/11/2031",
    "3/1/2031",
    "1904040000",
    "0",
    "2031-03-11T23:30:00Z",
    "2031-03-11T23:30:00-05:00",
    "2031-03-11T23:30:00.123+05:30",
    "2031-03-11T10:00:00+0530",
    "2031-03-11 10:00",
    "",
    None,
    "-",
    "13/40/2031",
    "2031-02-30",
    "garbage",
    "3/15/31",
    "12/31/99",
]
TEXTS = [" a ", "N/A", " x ", "\tnull\n", None, "--", "x y", "None", "na", "-1"]


def _py(fn, value):
    try:
        return fn(value)
    except ValueError:
        return ERR


def _sql(con: duckdb.DuckDBPyConnection, macro: str, value):
    try:
        return con.execute(f"SELECT {macro}(?)", [value]).fetchone()[0]
    except duckdb.Error:
        return ERR


@pytest.fixture(scope="module")
def con() -> duckdb.DuckDBPyConnection:
    connection = duckdb.connect()
    install_sql_macros(connection)
    return connection


def _raw_values(columns: dict[str, list[str]]) -> list[str | None]:
    reader = duckdb.connect()
    values: set[str | None] = set()
    for rel, cols in columns.items():
        path = (ROOT / "data" / rel).as_posix()
        for col in cols:
            rows = reader.execute(f"SELECT DISTINCT {col} FROM read_csv('{path}', all_varchar = true)").fetchall()
            values.update(r[0] for r in rows)
    return sorted(values, key=lambda v: (v is None, v or ""))


RAW_AMOUNTS = _raw_values(
    {
        "payments/payments.csv": ["amount"],
        "billing/invoices.csv": ["amount"],
        "billing/credit_notes.csv": ["amount_cents"],
        "settlement/payout_items.csv": ["amount_cents"],
    }
)
RAW_DATES = _raw_values(
    {
        "payments/payments.csv": ["paid_at"],
        "billing/invoices.csv": ["issue_date", "due_date", "paid_at"],
        "billing/credit_notes.csv": ["issued_at"],
        "settlement/payouts.csv": ["payout_date"],
    }
)


@pytest.mark.parametrize("value", AMOUNTS)
def test_parse_amount_cents_matches_python(con, value) -> None:
    assert _sql(con, "parse_amount_cents", value) == _py(parse_amount_cents, value)


@pytest.mark.parametrize("value", DATES)
def test_parse_flexible_date_matches_python(con, value) -> None:
    assert _sql(con, "parse_flexible_date", value) == _py(parse_flexible_date, value)


@pytest.mark.parametrize("value", TEXTS + DATES)
def test_norm_text_and_is_iso_date_match_python(con, value) -> None:
    assert _sql(con, "norm_text", value) == normalize_optional_text(value)
    assert _sql(con, "is_iso_date", value) == is_iso_date(value)


def _batch(con: duckdb.DuckDBPyConnection, macro: str, values: list[str | None]) -> list[object]:
    rows = con.execute(
        f"SELECT {macro}(v) FROM (SELECT unnest(?::VARCHAR[]) AS v, generate_subscripts(?::VARCHAR[], 1) AS i) ORDER BY i",
        [values, values],
    ).fetchall()
    return [r[0] for r in rows]


def test_every_raw_amount_and_date_in_the_export_parses_identically(con) -> None:
    assert _batch(con, "parse_amount_cents", RAW_AMOUNTS) == [parse_amount_cents(v) for v in RAW_AMOUNTS]
    assert _batch(con, "parse_flexible_date", RAW_DATES) == [parse_flexible_date(v) for v in RAW_DATES]
    assert _batch(con, "is_iso_date", RAW_DATES) == [is_iso_date(v) for v in RAW_DATES]


def test_the_edge_cases_include_failures_and_every_raw_format() -> None:
    assert sum(_py(parse_amount_cents, v) == ERR for v in AMOUNTS) >= 6
    assert sum(_py(parse_flexible_date, v) == ERR for v in DATES) >= 3
    assert len(RAW_AMOUNTS) > 1000 and len(RAW_DATES) > 500


EDGE_AMOUNTS = [
    "92233720368547758.07",
    "92233720368547758.08",
    "-92233720368547758.08",
    "9223372036854775807",
    "9223372036854775808",
    "1" * 40,
    "1,234,567,890,123,456,789.00",
]
EDGE_DATES = [
    "99999999999999",
    "253402300799",
    "-62135596800",
    "0/1/2031",
    "1/1/0",
    "13/1/2031",
    "2031-13-01T00:00Z",
    "2031-02-29",
]


def _result(con: duckdb.DuckDBPyConnection, macro: str, values: list[str | None]) -> list[tuple[object, bool]]:
    """(value, ok) per input from amount_result / date_result, which never raise (ARCH-38)."""
    field = "cents" if macro == "amount_result" else "d"
    rows = con.execute(
        f"SELECT r.{field}, r.err IS NULL FROM (SELECT {macro}(v) AS r, i FROM "
        "(SELECT unnest(?::VARCHAR[]) AS v, generate_subscripts(?::VARCHAR[], 1) AS i)) ORDER BY i",
        [values, values],
    ).fetchall()
    return [(r[0], r[1]) for r in rows]


def test_the_reporting_macros_match_try_parse_and_never_raise(con) -> None:
    amounts = AMOUNTS + EDGE_AMOUNTS + RAW_AMOUNTS
    dates = DATES + EDGE_DATES + RAW_DATES
    expected_amounts = [(v, e is None) for v, e in map(try_parse_amount, amounts)]
    expected_dates = [(v, e is None) for v, e in map(try_parse_date, dates)]
    assert _result(con, "amount_result", amounts) == expected_amounts
    assert _result(con, "date_result", dates) == expected_dates
    assert sum(not ok for _, ok in expected_amounts) >= 10 and sum(not ok for _, ok in expected_dates) >= 8


def _fuzz(pieces: list[str], n: int, seed: int) -> list[str]:
    import random

    rng = random.Random(seed)
    return ["".join(rng.choice(pieces) for _ in range(rng.randint(0, 9))) for _ in range(n)]


def test_fuzzed_amounts_and_dates_parse_the_same_in_python_and_sql(con) -> None:
    """ARCH-38 attacks its own parity: 4 000 generated amounts and 4 000 dates, compared value by value."""
    amounts = _fuzz(
        [
            "0",
            "1",
            "5",
            "9",
            "12",
            "123",
            "1234",
            ".",
            ",",
            "-",
            "(",
            ")",
            "$",
            "US$",
            "C$",
            " ",
            "USD",
            "cad",
            "'",
            " ",
            "e",
            "00",
            "99999999999",
        ],
        4000,
        seed=38,
    )
    dates = _fuzz(
        [
            "2031",
            "-",
            "03",
            "31",
            "/",
            "1",
            "12",
            "13",
            "29",
            "02",
            "T",
            "10:00",
            ":00",
            "Z",
            "+05:30",
            " ",
            "0",
            "1904040000",
            "99999999999999",
            "x",
        ],
        4000,
        seed=83,
    )
    assert _result(con, "amount_result", amounts) == [(v, e is None) for v, e in map(try_parse_amount, amounts)]
    assert _result(con, "date_result", dates) == [(v, e is None) for v, e in map(try_parse_date, dates)]
