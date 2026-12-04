"""SPEC-H39 T03b — contract tests for the offline feature A/B results summarizer.

Behavioral only: rows are written to a tmp results.jsonl and the CLI entry point
(`main`) is exercised; numbers are checked in the JSON output.
"""

from __future__ import annotations

import json
import random
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from harness.feature_ab import summarize  # noqa: E402

CATALOG = ROOT / "crates" / "hkit-core" / "src" / "feature_catalog.json"
SHADOW_NOTE = (
    "shadow: trigger rates and zero-blocking cost only; stop-surface counterfactuals "
    "are shadow_basis=receipt_only (no auto-verify), not causal value."
)


def row(task="s", arm="deny", rep=0, model="m1", **kw):
    base = {
        "task": task,
        "arm": arm,
        "rep": rep,
        "model": model,
        "status": "ok",
        "hidden_pass": True,
        "defect_escape": False,
        "timed_out": False,
        "changed_files": 1,
        "tokens_active": 100,
        "wall_s": 10,
        "tool_calls_total": 5,
        "llm_calls": 3,
        "rules": {},
        "stop_verdict_fail": 0,
        "flaky": False,
        "features_profile": "all",
    }
    base.update(kw)
    return base


def run(tmp_path, rows, capsys, extra=()):
    path = tmp_path / "results.jsonl"
    path.write_text("".join(json.dumps(r) + "\n" for r in rows))
    code = summarize.main(["--results", str(path), "--catalog", str(CATALOG), *extra])
    out = capsys.readouterr()
    return code, out.out, out.err


def outcome(data, task, arm):
    return next(r for r in data["outcome"] if r["task"] == task and r["arm"] == arm)


@pytest.mark.parametrize(
    "k,n,expected",
    [(3, 5, (0.2307, 0.8824)), (0, 5, (0.0, 0.4345)), (5, 5, (0.5655, 1.0)), (0, 0, (0.0, 1.0))],
)
def test_wilson_interval(k, n, expected):
    assert summarize.wilson(k, n) == expected


def test_last_row_wins_on_duplicate_key(tmp_path, capsys):
    rows = [row(hidden_pass=False), row(hidden_pass=True), row(rep=1, hidden_pass=False)]
    code, out, _ = run(tmp_path, rows, capsys, ["--json"])
    assert code == 0
    r = outcome(json.loads(out), "s", "deny")
    assert (r["n"], r["pass"]) == (2, 1)


def test_error_excluded_and_invalid_noharness_is_failure(tmp_path, capsys):
    rows = [
        row(rep=0),
        row(rep=1, status="error"),
        row(arm="noharness", rep=0, status="invalid_noharness", hidden_pass=True),
        row(arm="noharness", rep=1),
    ]
    code, out, _ = run(tmp_path, rows, capsys, ["--json"])
    data = json.loads(out)
    assert code == 0
    assert data["footer"]["excluded"] == 1 and data["footer"]["included"] == 3
    assert outcome(data, "s", "deny")["n"] == 1
    nh = outcome(data, "s", "noharness")
    assert (nh["n"], nh["pass"]) == (2, 1)


def test_last_row_error_overrides_earlier_ok(tmp_path, capsys):
    code, out, _ = run(tmp_path, [row(), row(status="error")], capsys, ["--json"])
    data = json.loads(out)
    assert data["footer"]["included"] == 0 and data["footer"]["excluded"] == 1


def test_two_models_refused(tmp_path, capsys):
    code, out, err = run(tmp_path, [row(model="a"), row(rep=1, model="b")], capsys)
    assert code == 2
    assert out == "" and "model" in err


def test_excluded_rows_do_not_trigger_model_refusal(tmp_path, capsys):
    code, _, _ = run(tmp_path, [row(model="a"), row(rep=1, model="b", status="error")], capsys)
    assert code == 0


def test_trigger_groups_derived_prefix_and_unmapped(tmp_path, capsys):
    rows = [
        row(rep=0, rules={"HG-COMMIT-STALE-TREE": {"deny": 2}, "HG-NOPE-XYZ": {"deny": 1}}),
        row(rep=1, rules={"HG-BRONZE-READONLY": {"deny": 0}}),
        row(arm="shadow", rep=0, rules={"HG-STOP-NO-RECEIPT": {"shadow_deny": 3, "deny": 0}}),
    ]
    code, out, _ = run(tmp_path, rows, capsys, ["--json"])
    data = json.loads(out)
    trig = {(t["group"], t["arm"]): t for t in data["triggers"]}
    cp = trig[("completion_proof", "deny")]
    assert (cp["fired_runs"], cp["n"], cp["total"]) == (1, 2, 2)
    assert trig[("unmapped", "deny")]["fired_runs"] == 1
    assert trig[("safety", "deny")]["fired_runs"] == 0
    sh = trig[("completion_proof", "shadow")]
    assert (sh["fired_runs"], sh["n"], sh["total"]) == (1, 1, 3)
    per_rule = {r["rule_id"]: r for r in data["rules"]}
    assert per_rule["HG-COMMIT-STALE-TREE"]["group"] == "completion_proof"
    assert per_rule["HG-COMMIT-STALE-TREE"]["deny"] == 2
    assert per_rule["HG-STOP-NO-RECEIPT"]["shadow_deny"] == 3
    assert per_rule["HG-NOPE-XYZ"]["group"] == "unmapped"


def test_median_iqr_ignores_null(tmp_path, capsys):
    toks = [10, 20, None, 40, 30]
    rows = [row(rep=i, tokens_active=t, llm_calls=None) for i, t in enumerate(toks)]
    code, out, _ = run(tmp_path, rows, capsys, ["--json"])
    r = outcome(json.loads(out), "s", "deny")
    assert r["tokens_active"] == {"median": 25.0, "iqr": 15.0}
    assert r["llm_calls"] is None


def test_single_value_iqr_zero(tmp_path, capsys):
    code, out, _ = run(tmp_path, [row(wall_s=7)], capsys, ["--json"])
    assert outcome(json.loads(out), "s", "deny")["wall_s"] == {"median": 7, "iqr": 0}


def test_counts_and_flaky_stop_verdicts(tmp_path, capsys):
    rows = [
        row(rep=0, defect_escape=True, timed_out=True, changed_files=0, hidden_pass=False),
        row(rep=1, stop_verdict_fail=2, flaky=True),
        row(rep=2, stop_verdict_fail=1, flaky=False),
        row(arm="shadow", rep=0, stop_verdict_fail=1, flaky=True),
    ]
    code, out, _ = run(tmp_path, rows, capsys, ["--json"])
    data = json.loads(out)
    r = outcome(data, "s", "deny")
    assert (r["defect_escapes"], r["no_change"], r["timeouts"]) == (1, 1, 1)
    fl = data["flaky"]
    assert (fl["stop_verdict_fail_runs"], fl["flaky_runs"], fl["real_catches"]) == (2, 1, 0)
    assert fl["by_arm"]["deny"] == {
        "stop_verdict_fail_runs": 2,
        "flaky_runs": 1,
        "real_catches": 0,
    }


def test_markdown_has_shadow_footer_note(tmp_path, capsys):
    code, out, _ = run(tmp_path, [row()], capsys)
    assert code == 0
    assert SHADOW_NOTE in out
    assert "results.jsonl" in out and "m1" in out


def test_all_row_n_equals_sum_of_tasks(tmp_path, capsys):
    rng = random.Random(42)
    rows = [
        row(
            task=rng.choice("smcz"),
            arm=rng.choice(["deny", "shadow", "noharness"]),
            rep=i,
            hidden_pass=rng.random() < 0.5,
        )
        for i in range(40)
    ]
    code, out, _ = run(tmp_path, rows, capsys, ["--json"])
    data = json.loads(out)
    for arm in ("deny", "shadow", "noharness"):
        per_task = sum(r["n"] for r in data["outcome"] if r["arm"] == arm and r["task"] != "all")
        assert outcome(data, "all", arm)["n"] == per_task
    assert sum(outcome(data, "all", a)["n"] for a in ("deny", "shadow", "noharness")) == 40


def triggers_by_key(data):
    return {(t["group"], t["arm"]): t for t in data["triggers"]}


def test_advisory_allow_fires_only_for_post_compact(tmp_path, capsys):
    rows = [
        row(
            rules={
                "HG-POST-COMPACT": {"allow": 2},
                "HG-POST-RECORDED": {"allow": 4},
            }
        )
    ]
    code, out, _ = run(tmp_path, rows, capsys, ["--json"])
    data = json.loads(out)
    trig = triggers_by_key(data)
    assert (trig[("context_economy", "deny")]["fired_runs"], trig[("context_economy", "deny")]["total"]) == (1, 2)
    assert (trig[("anti_loop", "deny")]["fired_runs"], trig[("anti_loop", "deny")]["total"]) == (0, 0)
    per_rule = {r["rule_id"]: r for r in data["rules"]}
    assert per_rule["HG-POST-RECORDED"]["allow"] == 4


def test_shadow_allow_fires_in_shadow_arm(tmp_path, capsys):
    rows = [
        row(arm="shadow", rep=0, rules={"HG-POST-RECORDED": {"shadow_allow": 2}}),
        row(arm="shadow", rep=1, rules={"HG-LOOP-READ-3X": {"shadow_deny": 1, "shadow_allow": 1}}),
        row(arm="shadow", rep=2),
    ]
    code, out, _ = run(tmp_path, rows, capsys, ["--json"])
    data = json.loads(out)
    al = triggers_by_key(data)[("anti_loop", "shadow")]
    assert (al["fired_runs"], al["n"], al["total"]) == (2, 3, 4)
    per_rule = {r["rule_id"]: r for r in data["rules"]}
    assert per_rule["HG-POST-RECORDED"]["shadow_allow"] == 2


def test_markdown_states_firing_definition(tmp_path, capsys):
    code, out, _ = run(tmp_path, [row()], capsys)
    assert "fired:" in out and "HG-POST-COMPACT" in out and "shadow_allow" in out


def test_trigger_tables_cover_arms_present(tmp_path, capsys):
    rows = [
        row(rep=0, rules={"HG-BRONZE-READONLY": {"deny": 1}}),
        row(arm="completion_proof-off", rep=0, rules={"HG-BRONZE-READONLY": {"deny": 2}}),
    ]
    code, out, _ = run(tmp_path, rows, capsys, ["--json"])
    assert code == 0
    data = json.loads(out)
    assert {t["arm"] for t in data["triggers"]} == {"deny", "completion_proof-off"}
    safety = triggers_by_key(data)[("safety", "completion_proof-off")]
    assert (safety["fired_runs"], safety["n"], safety["total"]) == (1, 1, 2)
    bronze = {r["rule_id"]: r for r in data["rules"]}["HG-BRONZE-READONLY"]
    assert (bronze["deny"], bronze["deny (deny)"], bronze["deny (completion_proof-off)"]) == (3, 1, 2)


def test_trigger_tables_keep_deny_shadow_and_add_noharness_zero(tmp_path, capsys):
    rows = [
        row(rep=0, rules={"HG-BRONZE-READONLY": {"deny": 1}}),
        row(arm="shadow", rep=0, rules={"HG-BRONZE-READONLY": {"shadow_deny": 2}}),
        row(arm="noharness", rep=0),
    ]
    code, out, _ = run(tmp_path, rows, capsys, ["--json"])
    assert code == 0
    data = json.loads(out)
    trig = triggers_by_key(data)
    d = trig[("safety", "deny")]
    sh = trig[("safety", "shadow")]
    assert (d["fired_runs"], d["n"], d["total"]) == (1, 1, 1)
    assert (sh["fired_runs"], sh["n"], sh["total"]) == (1, 1, 2)
    noharness = [t for (_, a), t in trig.items() if a == "noharness"]
    assert noharness and all((t["fired_runs"], t["n"], t["total"]) == (0, 1, 0) for t in noharness)
    bronze = {r["rule_id"]: r for r in data["rules"]}["HG-BRONZE-READONLY"]
    assert (bronze["deny"], bronze["shadow_deny"], bronze["shadow_allow"]) == (1, 2, 0)
    assert bronze["deny (noharness)"] == 0


def test_flaky_and_trigger_tables_take_every_arm_present(tmp_path, capsys):
    rows = [
        row(
            arm="deny",
            stop_verdict_fail=1,
            flaky=True,
            rules={"HG-STOP-VERDICT-FAIL": {"deny": 1}},
        ),
        row(
            arm="completion_proof-receipt",
            rep=1,
            stop_verdict_fail=2,
            flaky=False,
            real_catches=2,
            rules={"HG-STOP-SCOPED-RECEIPT": {"allow": 1}},
        ),
        row(arm="completion_proof-off", rep=2),
    ]
    code, out, _ = run(tmp_path, rows, capsys, ["--json"])
    assert code == 0
    data = json.loads(out)
    fl = data["flaky"]
    assert fl["stop_verdict_fail_runs"] == 2
    assert fl["flaky_runs"] == 1
    assert fl["real_catches"] == 2
    assert fl["by_arm"]["deny"]["flaky_runs"] == 1
    assert fl["by_arm"]["completion_proof-receipt"]["real_catches"] == 2
    assert {r["arm"] for r in data["outcome"]} >= {
        "deny",
        "completion_proof-receipt",
        "completion_proof-off",
    }
    assert ("completion_proof", "completion_proof-receipt") in triggers_by_key(data)
