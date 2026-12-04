"""SPEC-H39 T03b — offline summarizer for `.storage/feature_ab/results.jsonl`.

Every AC-3 report number comes from this command. Pure stdlib, no network.
"""

from __future__ import annotations

import argparse
import json
import statistics
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_RESULTS = ROOT / ".storage" / "feature_ab" / "results.jsonl"
DEFAULT_CATALOG = ROOT / "crates" / "hkit-core" / "src" / "feature_catalog.json"
TASK_ORDER = ["s", "m", "c", "z"]
ARM_ORDER = ["deny", "shadow", "noharness", "completion_proof-receipt"]
# allow-path advisories that count as firing in the deny arm (HG-POST-RECORDED is an allow on every
# recorded failure and would inflate anti_loop, so it is deliberately absent).
ADVISORY_RULES = {"HG-POST-COMPACT"}
FIRED_NOTE = (
    "fired: deny/off arms = deny > 0 (or allow > 0 for advisory rules: HG-POST-COMPACT); "
    "shadow arm = shadow_deny + shadow_allow > 0."
)
METRICS = ["tokens_active", "wall_s", "tool_calls_total", "llm_calls"]
SHADOW_NOTE = (
    "shadow: trigger rates and zero-blocking cost only; stop-surface counterfactuals "
    "are shadow_basis=receipt_only (no auto-verify), not causal value."
)
Z = 1.96


class MixedModelsError(ValueError):
    pass


def wilson(k: int, n: int) -> tuple[float, float]:
    if n == 0:
        return (0.0, 1.0)
    p = k / n
    denom = 1 + Z * Z / n
    center = (p + Z * Z / (2 * n)) / denom
    half = Z * ((p * (1 - p) / n + Z * Z / (4 * n * n)) ** 0.5) / denom
    return (round(max(0.0, center - half), 4), round(min(1.0, center + half), 4))


def load_rows(path: Path) -> list[dict]:
    rows = []
    for line in path.read_text().splitlines():
        if line.strip():
            rows.append(json.loads(line))
    return rows


def dedupe(rows: list[dict]) -> list[dict]:
    """Last row wins per (task, arm, rep, model); first-seen key order is kept."""
    latest: dict[tuple, dict] = {}
    for r in rows:
        latest[(r.get("task"), r.get("arm"), r.get("rep"), r.get("model"))] = r
    return list(latest.values())


def _num(v) -> bool:
    return isinstance(v, (int, float)) and not isinstance(v, bool)


def spread(values: list) -> dict | None:
    vals = [v for v in values if _num(v)]
    if not vals:
        return None
    q1, _, q3 = statistics.quantiles(vals, n=4, method="inclusive") if len(vals) > 1 else (0, 0, 0)
    return {"median": statistics.median(vals), "iqr": q3 - q1 if len(vals) > 1 else 0}


def outcome_row(task: str, arm: str, runs: list[dict]) -> dict:
    n = len(runs)
    k = sum(1 for r in runs if r.get("hidden_pass"))
    lo, hi = wilson(k, n)
    out = {
        "task": task,
        "arm": arm,
        "n": n,
        "pass": k,
        "pass_rate": round(k / n, 4) if n else 0.0,
        "wilson_lo": lo,
        "wilson_hi": hi,
        "defect_escapes": sum(1 for r in runs if r.get("defect_escape")),
        "no_change": sum(1 for r in runs if r.get("changed_files") == 0),
        "timeouts": sum(1 for r in runs if r.get("timed_out")),
    }
    for m in METRICS:
        out[m] = spread([r.get(m) for r in runs])
    return out


def _ordered(items: set, order: list[str]) -> list[str]:
    return [x for x in order if x in items] + sorted(items - set(order))


def rule_group(rule_id: str, catalog: dict) -> str:
    exact = {rid: f["group"] for f in catalog["features"] for rid in f["rule_ids"]}
    if rule_id in exact:
        return exact[rule_id]
    for src, dst in catalog.get("derived_prefixes", {}).items():
        if rule_id.startswith(src + "-"):
            return exact.get(dst + rule_id[len(src) :], "unmapped")
    return "unmapped"


def _count(run: dict, rule_id: str, key: str) -> int:
    v = (run.get("rules") or {}).get(rule_id, {}).get(key)
    return v if _num(v) else 0


def _fired_count(run: dict, rule_id: str, arm: str) -> int:
    if arm == "shadow":
        return _count(run, rule_id, "shadow_deny") + _count(run, rule_id, "shadow_allow")
    allow = _count(run, rule_id, "allow") if rule_id in ADVISORY_RULES else 0
    return _count(run, rule_id, "deny") + allow


def trigger_tables(runs: list[dict], catalog: dict) -> tuple[list[dict], list[dict]]:
    groups = list(dict.fromkeys(f["group"] for f in catalog["features"])) + ["unmapped"]
    arms = _ordered({r["arm"] for r in runs}, ARM_ORDER)
    rules: dict[str, dict] = {}
    for r in runs:
        for rid in r.get("rules") or {}:
            rules.setdefault(rid, {"rule_id": rid, "group": rule_group(rid, catalog)})
    for rec in rules.values():
        rid = rec["rule_id"]
        rec["deny"] = sum(_count(r, rid, "deny") for r in runs if r["arm"] != "shadow")
        rec["allow"] = sum(_count(r, rid, "allow") for r in runs if r["arm"] != "shadow")
        rec["shadow_deny"] = sum(_count(r, rid, "shadow_deny") for r in runs if r["arm"] == "shadow")
        rec["shadow_allow"] = sum(_count(r, rid, "shadow_allow") for r in runs if r["arm"] == "shadow")
        for arm in (a for a in arms if a != "shadow"):
            rec[f"deny ({arm})"] = sum(_count(r, rid, "deny") for r in runs if r["arm"] == arm)
    triggers = []
    for group in groups:
        for arm in arms:
            arm_runs = [r for r in runs if r["arm"] == arm]
            members = [rid for rid, rec in rules.items() if rec["group"] == group]
            counts = [sum(_fired_count(r, rid, arm) for rid in members) for r in arm_runs]
            triggers.append(
                {
                    "group": group,
                    "arm": arm,
                    "fired_runs": sum(1 for c in counts if c > 0),
                    "n": len(arm_runs),
                    "total": sum(counts),
                }
            )
    return triggers, sorted(rules.values(), key=lambda x: x["rule_id"])


def build_summary(rows: list[dict], catalog: dict, results_path: str) -> dict:
    final = dedupe(rows)
    runs, excluded = [], {}
    for r in final:
        status = r.get("status")
        if status == "ok":
            runs.append(r)
        elif status == "invalid_noharness":
            runs.append({**r, "hidden_pass": False})
        else:
            excluded[str(status)] = excluded.get(str(status), 0) + 1
    models = sorted({str(r.get("model")) for r in runs})
    if len(models) > 1:
        raise MixedModelsError(f"refusing to mix models in one table: {', '.join(models)}")
    outcome = []
    for arm in _ordered({r["arm"] for r in runs}, ARM_ORDER):
        arm_runs = [r for r in runs if r["arm"] == arm]
        for task in _ordered({r["task"] for r in arm_runs}, TASK_ORDER):
            outcome.append(outcome_row(task, arm, [r for r in arm_runs if r["task"] == task]))
        outcome.append(outcome_row("all", arm, arm_runs))
    triggers, rules = trigger_tables(runs, catalog)
    failing = [r for r in runs if r["arm"] != "shadow" and (r.get("stop_verdict_fail") or 0) > 0]
    return {
        "outcome": outcome,
        "triggers": triggers,
        "rules": rules,
        "flaky": {
            "stop_verdict_fail_runs": len(failing),
            "flaky_runs": sum(1 for r in failing if r.get("flaky")),
            "real_catches": sum(int(r.get("real_catches") or 0) for r in failing),
            "by_arm": {
                arm: {
                    "stop_verdict_fail_runs": sum(1 for r in failing if r["arm"] == arm),
                    "flaky_runs": sum(1 for r in failing if r["arm"] == arm and r.get("flaky")),
                    "real_catches": sum(int(r.get("real_catches") or 0) for r in failing if r["arm"] == arm),
                }
                for arm in _ordered({r["arm"] for r in failing}, ARM_ORDER)
            },
        },
        "footer": {
            "results": results_path,
            "included": len(runs),
            "excluded": sum(excluded.values()),
            "excluded_by_status": excluded,
            "model": models[0] if models else None,
            "note": SHADOW_NOTE,
        },
    }


def _fmt(v) -> str:
    if v is None:
        return "—"
    return f"{v:g}" if isinstance(v, float) else str(v)


def _cell(s: dict | None) -> str:
    return "—" if s is None else f"{_fmt(s['median'])} ({_fmt(s['iqr'])})"


def _table(header: list[str], body: list[list]) -> list[str]:
    lines = ["| " + " | ".join(header) + " |", "|" + "---|" * len(header)]
    lines += ["| " + " | ".join(str(c) for c in r) + " |" for r in body]
    return lines


def render_markdown(s: dict) -> str:
    head = ["task", "arm", "n", "pass", "rate", "wilson95", "escapes", "no_change", "timeouts"]
    head += [f"{m} med (IQR)" for m in METRICS]
    body = [
        [
            r["task"],
            r["arm"],
            r["n"],
            f"{r['pass']}/{r['n']}",
            f"{r['pass_rate']:.4f}",
            f"{r['wilson_lo']:.4f}–{r['wilson_hi']:.4f}",
            r["defect_escapes"],
            r["no_change"],
            r["timeouts"],
            *[_cell(r[m]) for m in METRICS],
        ]
        for r in s["outcome"]
    ]
    out = ["## Outcomes", "", *_table(head, body), "", "## Trigger rates by group", ""]
    out += _table(
        ["group", "arm", "fired/n", "total"],
        [[t["group"], t["arm"], f"{t['fired_runs']}/{t['n']}", t["total"]] for t in s["triggers"]],
    )
    out += ["", "## Per-rule counts", ""]
    arm_cols = [k for k in (s["rules"][0] if s["rules"] else {}) if k.startswith("deny (")]
    head_rules = ["rule_id", "group", "deny", "allow"] + arm_cols + ["shadow_deny", "shadow_allow"]
    out += _table(
        head_rules,
        [
            [r["rule_id"], r["group"], r["deny"], r["allow"]]
            + [r[k] for k in arm_cols]
            + [r["shadow_deny"], r["shadow_allow"]]
            for r in s["rules"]
        ],
    )
    f, fl = s["footer"], s["flaky"]
    by_status = ", ".join(f"{k}: {v}" for k, v in sorted(f["excluded_by_status"].items()))
    out += [
        "",
        "## Flaky stop verdicts",
        "",
        f"runs with stop_verdict_fail > 0: {fl['stop_verdict_fail_runs']}; of those flaky: {fl['flaky_runs']}; real catches: {fl['real_catches']}",
        "",
        "---",
        f"results: {f['results']}",
        f"included: {f['included']}; excluded: {f['excluded']}" + (f" ({by_status})" if by_status else ""),
        f"model: {_fmt(f['model'])}",
        FIRED_NOTE,
        f["note"],
    ]
    return "\n".join(out) + "\n"


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="harness.feature_ab.summarize")
    ap.add_argument("--results", type=Path, default=DEFAULT_RESULTS)
    ap.add_argument("--catalog", type=Path, default=DEFAULT_CATALOG)
    ap.add_argument("--json", action="store_true")
    args = ap.parse_args(argv)
    try:
        catalog = json.loads(args.catalog.read_text())
        summary = build_summary(load_rows(args.results), catalog, str(args.results))
    except MixedModelsError as e:
        print(f"error: {e}", file=sys.stderr)
        return 2
    except (OSError, ValueError, KeyError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 2
    print(json.dumps(summary, indent=2) if args.json else render_markdown(summary), end="\n" if args.json else "")
    return 0


if __name__ == "__main__":
    sys.exit(main())
