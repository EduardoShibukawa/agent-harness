import json

from harness.efficiency_eval import (
    EfficiencyConfigError,
    FIXTURE_PATH,
    main,
    spread_metrics,
)
from test_efficiency_eval import _good_metrics


def test_spread_shape_is_per_key_with_min_max_iqr():
    spread = spread_metrics([_good_metrics(tokens_input=10), _good_metrics(tokens_input=30)])
    assert set(spread.keys()) >= {"tokens_input"}
    assert set(spread["tokens_input"].keys()) == {"min", "max", "iqr"}


def test_spread_uses_inclusive_quartiles_for_two_runs():
    spread = spread_metrics([_good_metrics(tokens_input=10), _good_metrics(tokens_input=30)])
    assert spread["tokens_input"]["min"] == 10.0
    assert spread["tokens_input"]["max"] == 30.0
    assert spread["tokens_input"]["iqr"] == 10.0


def test_spread_single_run_has_zero_iqr():
    spread = spread_metrics([_good_metrics(tokens_input=2, tokens_cache_read=1)])
    assert spread["tokens_input"]["min"] == spread["tokens_input"]["max"]
    assert spread["active_tokens"]["iqr"] == 0.0


def test_spread_empty_raises():
    raised = False
    try:
        spread_metrics([])
    except EfficiencyConfigError:
        raised = True
    assert raised


def test_spread_flag_writes_per_key_spread_to_report():
    output = FIXTURE_PATH.parent / "tmp_spread_report.json"
    try:
        main(["--export", str(FIXTURE_PATH), "--spread", "--output", str(output)])
        report = json.loads(output.read_text(encoding="utf-8"))
        assert "spread" in report
        assert set(report["spread"]["tokens_input"].keys()) == {"min", "max", "iqr"}
    finally:
        output.unlink(missing_ok=True)


def test_default_report_has_no_spread_key():
    output = FIXTURE_PATH.parent / "tmp_nospread_report.json"
    try:
        main(["--export", str(FIXTURE_PATH), "--output", str(output)])
        report = json.loads(output.read_text(encoding="utf-8"))
        assert "spread" not in report
    finally:
        output.unlink(missing_ok=True)
