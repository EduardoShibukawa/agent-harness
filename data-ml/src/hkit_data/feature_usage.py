"""Clean usage miner for hkit hook telemetry (SPEC-H37 AC-3)."""

from __future__ import annotations

import argparse
import json
import sys
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

CUT = "2026-11-26T23:12:29Z"
TEMP_PREFIXES = ("/tmp/", "/private/tmp/", "/var/folders/", "/private/var/folders/")


def _parse_iso(value: Any) -> datetime | None:
    if value is None:
        return None
    text = str(value).strip()
    if text.endswith(("Z", "z")):
        text = text[:-1] + "+00:00"
    try:
        dt = datetime.fromisoformat(text)
    except ValueError:
        return None
    return dt if dt.tzinfo is not None else dt.replace(tzinfo=UTC)


def _is_temp_root(root: Any) -> bool:
    return isinstance(root, str) and (
        any(root.startswith(p) for p in TEMP_PREFIXES) or "/pytest-" in root
    )


def _feature_of(rule_id: Any, direct: dict[str, str], catalog: dict[str, Any]) -> str:
    if rule_id in catalog.get("informational", []):
        return "informational"
    if rule_id in direct:
        return direct[rule_id]
    for key, value in catalog.get("derived_prefixes", {}).items():
        if isinstance(rule_id, str) and rule_id.startswith(key):
            derived = rule_id.replace(key, value, 1)
            if derived in direct:
                return direct[derived]
            if derived in catalog.get("informational", []):
                return "informational"
    return "unmapped"


def _group_of(feature: str, groups: dict[str, str]) -> str:
    if feature in ("informational", "unmapped"):
        return feature
    return groups.get(feature, feature)


def _empty_agg() -> dict[str, Any]:
    return {
        "allow": 0,
        "deny": 0,
        "warn": 0,
        "traces_set": set(),
        "hosts": {},
        "first_seen": None,
        "last_seen": None,
    }


def _inc(agg: dict[str, Any], decision: Any) -> None:
    if decision in ("allow", "deny", "warn"):
        agg[decision] += 1


def _touch(agg: dict[str, Any], ts: Any) -> None:
    if agg["first_seen"] is None or (ts is not None and ts < agg["first_seen"]):
        agg["first_seen"] = ts
    if agg["last_seen"] is None or (ts is not None and ts > agg["last_seen"]):
        agg["last_seen"] = ts


def _input_paths(repo: Path, events: list[Any] | None) -> list[Path]:
    paths: list[Path] = [repo / ".storage" / "harness" / "hook_events.jsonl"]
    archive = repo / ".storage" / "archive"
    if archive.exists():
        paths.extend(sorted(archive.rglob("hook_events.jsonl")))
    for raw in events or []:
        paths.append(Path(raw))
    return sorted(set(paths), key=lambda p: str(p))


def collect_usage(
    repo: Path | str,
    *,
    events: list[Any] | None = None,
    catalog: Path | str | None = None,
    before: str | None = None,
) -> dict[str, Any]:
    repo = Path(repo)
    cat_path = (
        Path(catalog)
        if catalog is not None
        else repo / "crates" / "hkit-core" / "src" / "feature_catalog.json"
    )
    cat = json.loads(cat_path.read_text(encoding="utf-8"))
    direct: dict[str, str] = {}
    groups: dict[str, str] = {}
    for feat in cat.get("features", []):
        for rid in feat.get("rule_ids", []):
            direct[rid] = feat["id"]
        groups[feat["id"]] = feat["group"]

    paths = _input_paths(repo, events)
    all_lines: list[tuple[Path, str]] = []
    missing: list[str] = []
    inputs: list[dict[str, Any]] = []
    for p in paths:
        if not p.is_file():
            missing.append(str(p))
            inputs.append({"path": str(p), "lines": 0})
            continue
        text = p.read_text(encoding="utf-8")
        lines = text.splitlines()
        inputs.append({"path": str(p), "lines": len(lines)})
        for ln in lines:
            all_lines.append((p, ln))

    seen: set[str] = set()
    malformed = 0
    duplicates = 0
    parsed: list[dict[str, Any]] = []
    for _p, line in all_lines:
        if line in seen:
            duplicates += 1
            continue
        seen.add(line)
        try:
            obj = json.loads(line)
        except json.JSONDecodeError:
            malformed += 1
            continue
        if not isinstance(obj, dict):
            malformed += 1
            continue
        if not isinstance(obj.get("rule_id"), str):
            malformed += 1
            continue
        parsed.append(obj)

    before_dt = _parse_iso(before)
    kept: list[dict[str, Any]] = []
    dropped = 0
    for obj in parsed:
        ts_dt = _parse_iso(obj.get("timestamp_utc"))
        if before_dt is not None and ts_dt is not None and ts_dt >= before_dt:
            dropped += 1
            continue
        kept.append(obj)

    # contamination filter
    items = [
        {
            "i": i,
            "ev": ev,
            "dt": _parse_iso(ev.get("timestamp_utc")),
            "temp": _is_temp_root(ev.get("repo_root")),
        }
        for i, ev in enumerate(kept)
    ]

    non_temp_traces: set[Any] = set()
    for it in items:
        if not it["temp"]:
            tr = it["ev"].get("trace_id")
            if tr is not None:
                non_temp_traces.add(tr)

    cut_dt = _parse_iso(CUT)
    a_bypass: set[int] = set()
    for it in items:
        ev = it["ev"]
        if (
            ev.get("rule_id") == "HG-NO-VERIFY-BYPASS"
            and ev.get("payload_preview") is None
            and it["dt"] is not None
            and cut_dt is not None
            and it["dt"] < cut_dt
        ):
            a_bypass.add(it["i"])

    a_preceding: set[int] = set()
    for bi in a_bypass:
        bit = next(x for x in items if x["i"] == bi)
        bdt = bit["dt"]
        host = bit["ev"].get("host")
        root = bit["ev"].get("repo_root")
        for rule in ("HG-PRE-OK", "HG-POST-RESET"):
            cands = []
            for it in items:
                ev = it["ev"]
                if it["i"] == bi:
                    continue
                if ev.get("host") != host or ev.get("repo_root") != root:
                    continue
                if ev.get("payload_preview") is not None:
                    continue
                if ev.get("rule_id") != rule:
                    continue
                if it["dt"] is None or bdt is None or it["dt"] >= bdt:
                    continue
                if (bdt - it["dt"]).total_seconds() <= 1.0:
                    cands.append(it)
            if cands:
                best = max(cands, key=lambda x: (x["dt"], x["i"]))
                a_preceding.add(best["i"])

    a_set = a_bypass | a_preceding

    b_set: set[int] = set()
    for it in items:
        ev = it["ev"]
        if not it["temp"]:
            continue
        tr = ev.get("trace_id")
        if tr is None or tr not in non_temp_traces:
            b_set.add(it["i"])

    excluded_indices = a_set | b_set
    b_only = b_set - a_set

    by_rule: dict[Any, int] = {}
    for i in excluded_indices:
        rid = items[i]["ev"].get("rule_id")
        by_rule[rid] = by_rule.get(rid, 0) + 1
    by_rule = dict(sorted(by_rule.items(), key=lambda kv: str(kv[0])))

    # aggregation
    rules: dict[Any, dict[str, Any]] = {}
    feature_ids = [f["id"] for f in cat.get("features", [])]
    features: dict[str, dict[str, Any]] = {fid: _empty_agg() for fid in feature_ids}
    features["informational"] = _empty_agg()
    unmapped_counts: dict[Any, int] = {}
    rule_cleaned: dict[Any, int] = {}
    feature_cleaned: dict[str, int] = {fid: 0 for fid in feature_ids}
    feature_cleaned["informational"] = 0

    cleaned_items = [it for it in items if it["i"] not in excluded_indices]

    for it in cleaned_items:
        ev = it["ev"]
        rid = ev.get("rule_id")
        host = ev.get("host")
        ts = ev.get("timestamp_utc")
        trace = ev.get("trace_id")
        root = ev.get("repo_root")
        date = str(ts)[:10] if isinstance(ts, str) else ""
        trace_key = trace if trace is not None else f"{host}|{root}|{date}"
        fid = _feature_of(rid, direct, cat)
        rule_cleaned[rid] = rule_cleaned.get(rid, 0) + 1

        if rid not in rules:
            rules[rid] = _empty_agg()
            rules[rid]["feature"] = fid
            rules[rid]["group"] = _group_of(fid, groups)
        ragg = rules[rid]
        _inc(ragg, ev.get("decision"))
        ragg["traces_set"].add(trace_key)
        ragg["hosts"][host] = ragg["hosts"].get(host, 0) + 1
        _touch(ragg, ts)

        if fid in features:
            fagg = features[fid]
            _inc(fagg, ev.get("decision"))
            fagg["traces_set"].add(trace_key)
            fagg["hosts"][host] = fagg["hosts"].get(host, 0) + 1
            _touch(fagg, ts)
            feature_cleaned[fid] = feature_cleaned.get(fid, 0) + 1
        else:
            unmapped_counts[rid] = unmapped_counts.get(rid, 0) + 1

    # convert trace sets
    for rid in list(rules.keys()):
        rules[rid]["traces"] = len(rules[rid].pop("traces_set"))
    for fid in list(features.keys()):
        features[fid]["traces"] = len(features[fid].pop("traces_set"))

    # sort dicts
    rules = dict(sorted(rules.items(), key=lambda kv: str(kv[0])))
    features = dict(sorted(features.items(), key=lambda kv: str(kv[0])))
    unmapped_counts = dict(sorted(unmapped_counts.items(), key=lambda kv: str(kv[0])))

    # never fired
    catalog_rule_ids: list[Any] = []
    for feat in cat.get("features", []):
        catalog_rule_ids.extend(feat.get("rule_ids", []))
    catalog_rule_ids.extend(cat.get("informational", []))
    never_fired = sorted({rid for rid in catalog_rule_ids if rule_cleaned.get(rid, 0) == 0})
    features_never_fired = sorted(
        fid for fid in feature_ids + ["informational"] if feature_cleaned.get(fid, 0) == 0
    )

    result = {
        "excluded_test_events": {
            "total": len(excluded_indices),
            "by_rule": by_rule,
            "by_signature": {"a": len(a_set), "b": len(b_only)},
        },
        "rules": rules,
        "features": features,
        "unmapped": unmapped_counts,
        "never_fired": never_fired,
        "features_never_fired": features_never_fired,
        "missing": missing,
        "totals": {
            "lines_read": len(all_lines),
            "malformed": malformed,
            "duplicates": duplicates,
            "dropped_after_before": dropped,
            "excluded_test": len(excluded_indices),
            "cleaned": len(cleaned_items),
            "inputs": inputs,
        },
    }
    return result


def render_md(data: dict[str, Any], command: str, before: str | None) -> str:
    lines: list[str] = []
    lines.append("# Feature usage")
    lines.append("")
    lines.append(f"Command: `{command}`")
    lines.append("")
    lines.append("Inputs:")
    for inp in data["totals"]["inputs"]:
        lines.append(f"- {inp['path']} ({inp['lines']} lines)")
    lines.append("")
    lines.append(f"--before: {before if before else '(none)'}")
    lines.append("")
    lines.append("## Cleaned (sorted by deny desc)")
    lines.append("")
    lines.append("rule_id | feature | group | deny | allow | traces | hosts | first | last")
    lines.append("---|---|---|---|---|---|---|---|---")
    for rid, info in sorted(data["rules"].items(), key=lambda x: (-x[1].get("deny", 0), str(x[0]))):
        hosts = ",".join(f"{k}:{v}" for k, v in sorted(info.get("hosts", {}).items()))
        lines.append(
            f"{rid} | {info.get('feature')} | {info.get('group')} | {info.get('deny', 0)} | "
            f"{info.get('allow', 0)} | {info.get('traces', 0)} | {hosts} | "
            f"{info.get('first_seen')} | {info.get('last_seen')}"
        )
    lines.append("")
    lines.append("## Excluded test events")
    lines.append("")
    ex = data["excluded_test_events"]
    lines.append(f"total: {ex['total']}")
    lines.append(f"by_signature: a={ex['by_signature']['a']} b={ex['by_signature']['b']}")
    for rid, count in ex["by_rule"].items():
        lines.append(f"- {rid}: {count}")
    lines.append("")
    lines.append("## Never fired")
    lines.append("")
    for rid in data["never_fired"]:
        lines.append(f"- {rid}")
    lines.append("")
    lines.append("## Unmapped")
    lines.append("")
    for rid, count in data["unmapped"].items():
        lines.append(f"- {rid}: {count}")
    lines.append("")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="hkit clean usage miner")
    parser.add_argument("--repo", type=Path, default=Path("."))
    parser.add_argument("--events", nargs="*", default=[])
    parser.add_argument("--catalog", type=Path, default=None)
    parser.add_argument("--out", type=Path, default=None)
    parser.add_argument("--before", default=None)
    args = parser.parse_args(argv)

    repo = args.repo
    out_dir = args.out if args.out is not None else repo / ".storage" / "feature_usage"
    out_dir.mkdir(parents=True, exist_ok=True)

    data = collect_usage(repo, events=args.events, catalog=args.catalog, before=args.before)

    argv = sys.argv[1:] if argv is None else argv
    cmd = ("hkit-feature-usage " + " ".join(argv)).strip()
    md = render_md(data, cmd, args.before)

    (out_dir / "usage.json").write_text(
        json.dumps(data, sort_keys=True, indent=2) + "\n", encoding="utf-8"
    )
    (out_dir / "usage.md").write_text(md, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
