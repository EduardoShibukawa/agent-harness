"""Oracle for spread_metrics: per-key dispersion, edge cases, CLI flag and line budget."""

from __future__ import annotations

import json
import shutil
import sys
from pathlib import Path
from typing import Any

import pytest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from harness import efficiency_eval
from harness.efficiency_eval import EfficiencyConfigError, _NUMERIC_KEYS, spread_metrics
from harness.eval import RunMetrics, recompute_derived_metrics

FIXTURE = ROOT / "harness" / "tests" / "fixtures" / "opencode_export_min.json"


def _metrics(**overrides: Any) -> RunMetrics:
    values: dict[str, Any] = {
        "run_id": "run_clean",
        "trace_id": "trace_clean",
        "status": "PASS",
        "duration_ms": 405600,
        "tool_calls_total": 65,
        "tool_calls_failed": 0,
        "tool_call_success_rate": 1.0,
        "hook_allows": 0,
        "hook_denies": 0,
        "deny_rate": 0.0,
        "llm_calls": 44,
        "tokens_input": 106016,
        "tokens_output": 10796,
        "tokens_total": 116812,
        "token_efficiency": 0.0,
        "latency_p50_ms": 1000.0,
        "latency_p95_ms": 2000.0,
        "latency_p99_ms": 3000.0,
        "cost_cents": 0,
        "cpu_avg_percent": None,
        "memory_peak_gb": None,
        "gpu_peak_gb": None,
        "single_slot_valid": True,
        "started_at": "2026-01-01T00:00:00Z",
        "ended_at": "2026-01-01T00:06:45Z",
        "tokens_reasoning": 12602,
        "tokens_cache_read": 3137792,
        "active_tokens": 0,
        "cache_hit_ratio": 0.0,
        "read_calls": 22,
        "full_reads": 10,
        "range_reads": 12,
        "explore_before_edit": 23,
        "hints_claimed": 6,
        "hints_delivered": 6,
        "hints_search": 1,
        "hints_edit": 5,
    }
    values.update(overrides)
    return recompute_derived_metrics(RunMetrics(**values))


def test_three_runs_min_max_iqr() -> None:
    runs = [
        _metrics(duration_ms=100, tool_calls_total=10, tokens_input=1000),
        _metrics(duration_ms=200, tool_calls_total=20, tokens_input=2000),
        _metrics(duration_ms=400, tool_calls_total=40, tokens_input=4000),
    ]
    spread = spread_metrics(runs)
    assert spread["duration_ms"] == {"min": 100.0, "max": 400.0, "iqr": 150.0}
    assert spread["tool_calls_total"] == {"min": 10.0, "max": 40.0, "iqr": 15.0}
    assert spread["tokens_input"] == {"min": 1000.0, "max": 4000.0, "iqr": 1500.0}


def test_single_run_has_zero_iqr_and_equal_extremes() -> None:
    spread = spread_metrics([_metrics(duration_ms=123, tokens_input=777)])
    for key in ("duration_ms", "tokens_input"):
        assert spread[key]["min"] == spread[key]["max"]
        assert spread[key]["iqr"] == 0.0


def test_empty_list_is_a_config_error() -> None:
    with pytest.raises(EfficiencyConfigError):
        spread_metrics([])


def test_every_numeric_key_has_exactly_min_max_iqr() -> None:
    spread = spread_metrics([_metrics(), _metrics(duration_ms=999)])
    assert set(spread) == set(_NUMERIC_KEYS)
    assert all(set(value) == {"min", "max", "iqr"} for value in spread.values())
    assert all(isinstance(number, float) for value in spread.values() for number in value.values())


def test_cli_spread_flag_controls_report_key(tmp_path: Path) -> None:
    runs_dir = tmp_path / "runs"
    for index in range(2):
        run_dir = runs_dir / f"run_{index}"
        run_dir.mkdir(parents=True)
        shutil.copyfile(FIXTURE, run_dir / "session_export.json")
    with_spread = tmp_path / "with.json"
    efficiency_eval.main(["--evaluate-runs-dir", str(runs_dir), "--spread", "--output", str(with_spread)])
    payload = json.loads(with_spread.read_text(encoding="utf-8"))
    assert set(payload["spread"]) == set(_NUMERIC_KEYS)
    without_spread = tmp_path / "without.json"
    efficiency_eval.main(["--evaluate-runs-dir", str(runs_dir), "--output", str(without_spread)])
    assert "spread" not in json.loads(without_spread.read_text(encoding="utf-8"))


def test_all_harness_python_files_fit_the_line_budget() -> None:
    oversized = [
        str(path.relative_to(ROOT))
        for path in ROOT.glob("harness/**/*.py")
        if len(path.read_text(encoding="utf-8").splitlines()) > 750
    ]
    assert oversized == []
