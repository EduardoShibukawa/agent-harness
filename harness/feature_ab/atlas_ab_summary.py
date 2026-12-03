"""SPEC-H41 T03d — offline summarizer for the atlas four-arm A/B (`.storage/feature_ab/atlas/`).

Reuses the SPEC-H39 outcome table, adds the atlas-specific tables from rows + per-run artifacts.
Pure stdlib, no network, no model calls.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections import Counter
from pathlib import Path

from harness.feature_ab import summarize as S

ARMS = ["none", "hkit", "atlas", "hkit_atlas"]
MARKER = "atlas-exit-nonzero"
GATE_KEYS = ["events", "refused", "overruns", "overrun_open"]
HANDLE_RE = re.compile(r'"type":"tool_result","content":"h:[0-9a-f]{10} ')


def _runs(rows: list[dict]) -> list[dict]:
    return [r for r in S.dedupe(rows) if r.get("status") == "ok"]


def _run_dir(results: Path, r: dict) -> Path:
    return results.parent / "runs" / f"{r['task']}-{r['arm']}-{r['rep']}"


def _hooklog(d: Path) -> list[dict]:
    p = d / "hooklog.jsonl"
    if not p.exists():
        return []
    return [json.loads(x) for x in p.read_text().splitlines() if x.strip()]


def _stdout(resp) -> str:
    return resp.get("stdout", "") if isinstance(resp, dict) else str(resp or "")


def rewrite_stats(events: list[dict]) -> dict:
    """Rewritten Bash call = PostToolUse command differs from the PreToolUse command of the same id."""
    pre: dict[str, str] = {}
    post_ids = set()
    rewritten = masked = interrupted = 0
    for e in events:
        s = e["stdin"]
        if s.get("tool_name") != "Bash":
            continue
        tid = s.get("tool_use_id")
        if e["event"] == "PreToolUse":
            pre[tid] = s["tool_input"]["command"]
        elif e["event"] == "PostToolUse":
            post_ids.add(tid)
            if tid in pre and s["tool_input"]["command"] != pre[tid]:
                rewritten += 1
                resp = s.get("tool_response")
                if _stdout(resp).rstrip().endswith(MARKER):
                    masked += 1
                if isinstance(resp, dict) and resp.get("interrupted"):
                    interrupted += 1
    return {
        "rewritten": rewritten,
        "masked": masked,
        "interrupted": interrupted,
        "pre_without_post": len(set(pre) - post_ids),
    }


def _denies_missing(d: Path) -> int:
    """1 when a hkit Bash pre-deny in hook_events has no matching Bash Pre-without-Post in hooklog."""
    p = d / "hook_events.jsonl"
    ev = [json.loads(x) for x in p.read_text().splitlines() if x.strip()] if p.exists() else []
    denies = sum(e.get("phase") == "pre" and e.get("decision") == "deny" and e.get("tool_name") == "Bash" for e in ev)
    return int(denies > rewrite_stats(_hooklog(d))["pre_without_post"])


def token_report(d: Path) -> dict:
    out = {"injection_lines": 0, "credit": 0}
    p = d / "token_report.tsv"
    for line in p.read_text().splitlines() if p.exists() else []:
        if line.startswith("hook injections:") and "none logged" not in line:
            out["injection_lines"] += 1
        parts = line.split("\t")
        if parts[0] == "net" and len(parts) > 1 and parts[1].startswith("credit "):
            out["credit"] += int(parts[1].split()[1])
    return out


def _handles(d: Path) -> int:
    return sum(len(HANDLE_RE.findall(f.read_text(errors="replace"))) for f in (d / "transcripts").glob("*.jsonl"))


def outcomes(runs: list[dict]) -> list[dict]:
    rows = []
    for arm in ARMS:
        ar = [r for r in runs if r["arm"] == arm]
        o = S.outcome_row("all", arm, ar)
        o["tokens_cache_read"] = S.spread([r.get("tokens_cache_read") for r in ar])
        o["cost_usd"] = round(sum(r.get("cost_usd") or 0 for r in ar), 4)
        rows.append(o)
    return rows


def gate_tables(runs: list[dict]) -> dict:
    rules: dict[str, dict] = {}
    for arm in ("hkit", "hkit_atlas"):
        for r in (x for x in runs if x["arm"] == arm):
            for rid, c in (r.get("rules") or {}).items():
                rec = rules.setdefault(
                    rid, {a: {"deny": 0, "allow": 0, "deny_runs": 0} for a in ("hkit", "hkit_atlas")}
                )
                rec[arm]["deny"] += c.get("deny", 0)
                rec[arm]["allow"] += c.get("allow", 0)
                rec[arm]["deny_runs"] += 1 if c.get("deny", 0) else 0
    return dict(sorted(rules.items()))


def atlas_runtime(results: Path, runs: list[dict]) -> dict:
    out = {}
    for arm in ("atlas", "hkit_atlas"):
        ar = [r for r in runs if r["arm"] == arm]
        gates: dict[str, dict] = {}
        for r in ar:
            for g, v in (r.get("atlas_gates") or {}).items():
                tot = gates.setdefault(g, dict.fromkeys(GATE_KEYS, 0))
                for k in GATE_KEYS:
                    tot[k] += v.get(k, 0)
        tr = [token_report(_run_dir(results, r)) for r in ar]
        hc = [_handles(_run_dir(results, r)) for r in ar]
        out[arm] = {
            "gates": dict(sorted(gates.items())),
            "atlas_fail_open": sum(r.get("atlas_fail_open") or 0 for r in ar),
            "compactions": sum(r.get("compactions") or 0 for r in ar),
            "order_source": dict(Counter(str(r.get("atlas_order_source")) for r in ar)),
            "injection_lines": sum(t["injection_lines"] for t in tr),
            "credit": sum(t["credit"] for t in tr),
            "handle_results": sum(hc),
            "handle_runs": sum(1 for c in hc if c),
        }
    return out


def isolation(results: Path) -> list[dict]:
    keys = ("owner_changes", "claude_json_hash_changed", "claude_json_new_projects")
    rows = []
    for p in sorted(results.parent.glob("results.meta.chunk*.json"), key=lambda x: int(re.findall(r"\d+", x.name)[0])):
        m = json.loads(p.read_text())
        rows.append({"file": p.name, **{k: m.get(k) for k in keys}, "batch_error": m.get("batch_error")})
    return rows


def build(results: Path) -> dict:
    rows = S.load_rows(results)
    runs = _runs(rows)
    rewrite = {}
    for arm in ARMS:
        ar = [r for r in runs if r["arm"] == arm]
        st = [rewrite_stats(_hooklog(_run_dir(results, r))) for r in ar]
        rewrite[arm] = {
            "rewrites_field": sum(r.get("rewrites") or 0 for r in ar),
            "runs_with_rewrite": sum(1 for r in ar if (r.get("rewrites") or 0) >= 1),
            **{k: sum(s[k] for s in st) for k in ("rewritten", "masked", "interrupted", "pre_without_post")},
        }
    cost = {a: o["cost_usd"] for a, o in ((o["arm"], o) for o in outcomes(runs))}
    cost["total"] = round(sum(cost.values()), 4)
    return {
        "results": str(results),
        "lines": len(rows),
        "runs": len(runs),
        "superseded_or_excluded": len(rows) - len(runs),
        "outcomes": outcomes(runs),
        "cost": cost,
        "rewrite": rewrite,
        "gates": gate_tables(runs),
        "expected_denies_missing": sum(
            _denies_missing(_run_dir(results, r)) for r in runs if r["arm"] in ("hkit", "hkit_atlas")
        ),
        "atlas_runtime": atlas_runtime(results, runs),
        "isolation": isolation(results),
    }


def _kv(title: str, d: dict) -> list[str]:
    return ["", f"## {title}", "", *["- " + f"{k}: {json.dumps(v)}" for k, v in d.items()]]


def render(s: dict) -> str:
    head = ["arm", "n", "pass", "wilson95", "escapes", *[f"{m} med (IQR)" for m in S.METRICS]]
    head += ["cache_read med (IQR)", "cost_usd"]
    body = [
        [
            o["arm"],
            o["n"],
            f"{o['pass']}/{o['n']}",
            f"{o['wilson_lo']:.4f}–{o['wilson_hi']:.4f}",
            o["defect_escapes"],
            *[S._cell(o[m]) for m in S.METRICS],
            S._cell(o["tokens_cache_read"]),
            o["cost_usd"],
        ]
        for o in s["outcomes"]
    ]
    out = [f"results: {s['results']} ({s['lines']} lines, {s['runs']} ok runs, {s['superseded_or_excluded']} dropped)"]
    out += ["", "## Outcomes", "", *S._table(head, body)]
    out += _kv("Cost (notional USD)", s["cost"]) + _kv("atlas command rewrite", s["rewrite"])
    out += ["", "## hkit gates (deny/allow/deny_runs per rule)", ""]
    out += S._table(
        [
            "rule_id",
            "hkit deny",
            "hkit allow",
            "hkit deny_runs",
            "hkit_atlas deny",
            "hkit_atlas allow",
            "hkit_atlas deny_runs",
        ],
        [
            [k, *(v[a][f] for a in ("hkit", "hkit_atlas") for f in ("deny", "allow", "deny_runs"))]
            for k, v in s["gates"].items()
        ],
    )
    out += ["", f"expected denies missing: {s['expected_denies_missing']}"]
    out += _kv("atlas runtime", s["atlas_runtime"])
    out += ["", "## Isolation", ""]
    out += S._table(
        ["chunk", "owner_changes", "claude_json_hash_changed", "claude_json_new_projects", "batch_error"],
        [
            [
                i["file"],
                i["owner_changes"],
                i["claude_json_hash_changed"],
                i["claude_json_new_projects"],
                i["batch_error"],
            ]
            for i in s["isolation"]
        ],
    )
    return "\n".join(out) + "\n"


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="harness.feature_ab.atlas_ab_summary")
    ap.add_argument("--results", type=Path, required=True)
    ap.add_argument("--json", action="store_true")
    args = ap.parse_args(argv)
    try:
        s = build(args.results)
    except (OSError, ValueError, KeyError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 2
    print(json.dumps(s, indent=2) if args.json else render(s), end="\n" if args.json else "")
    return 0


if __name__ == "__main__":
    sys.exit(main())
