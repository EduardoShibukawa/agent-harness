"""ARCH-14: gold is published atomically; SYN-01: the pipeline summary counts quarantine by reason."""

from __future__ import annotations

import hashlib
from pathlib import Path

import pytest

import etl.gold as gold_module
from etl.pipeline import run_medallion_pipeline
from tests.conftest import make_settings


def _snapshot(gold: Path) -> dict[str, str]:
    return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(gold.iterdir())}


def test_failing_gate_leaves_the_previous_gold_intact(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    cfg = make_settings(tmp_path / "storage")
    run_medallion_pipeline(cfg)
    gold = cfg.medallion_dir / "gold"
    before = _snapshot(gold)
    assert {"invoice_balances.parquet", "customer_360.parquet", "meta.json"} <= set(before)

    def gate_fails(*_args, **_kwargs):  # the same failure the currency gate raises (logs/arch-gold_fail.py)
        raise ValueError("Customers with invoices in more than one currency reached gold: [simulated]")

    # invoice_balances and settlement_reconciliation are built before this gate: they must not leak.
    monkeypatch.setattr(gold_module, "build_gold_customer_360", gate_fails)
    with pytest.raises(ValueError, match="more than one currency"):
        run_medallion_pipeline(cfg)
    assert _snapshot(gold) == before  # every file of the previous generation, byte for byte
    assert not (cfg.medallion_dir / "gold.tmp").exists() and not (cfg.medallion_dir / "gold.prev").exists()


def test_a_publish_interrupted_between_renames_is_recovered(tmp_path: Path) -> None:
    cfg = make_settings(tmp_path / "storage")
    run_medallion_pipeline(cfg)
    gold = cfg.medallion_dir / "gold"
    gold.rename(cfg.medallion_dir / "gold.prev")  # crash after `gold -> gold.prev`, before `gold.tmp -> gold`
    summary = run_medallion_pipeline(cfg)
    assert summary["active_customers"] == 200 and (gold / "meta.json").exists()
    assert not (cfg.medallion_dir / "gold.prev").exists()


def test_summary_counts_quarantine_by_reason(tmp_path: Path) -> None:
    summary = run_medallion_pipeline(make_settings(tmp_path / "storage"))
    by_reason = summary["quarantine_by_reason"]
    assert sum(by_reason.values()) == summary["quarantine_count"] == 64
    assert by_reason["DELETED_FLAG"] == 27 and by_reason["DUPLICATE_PROCESSOR_TXN_ID"] == 21
