"""API verifier: OpenAPI breaking-change diff and OTel span budget/secret checks."""

from __future__ import annotations

import argparse
import json
import math
import time
from pathlib import Path
from typing import Any

from hkit_data.verify_common import (
    _contains_unredacted_secret,
    build_report,
    exit_code,
    finding,
    print_verdict,
    write_report,
)

HTTP_METHODS = {"get", "put", "post", "delete", "patch", "head", "options", "trace"}
N1_SPAN_GROWTH = 1.20
N1_MIN_EXTRA = 2
P95_GROWTH = 1.5
P95_MIN_EXTRA_US = 100_000


def _resolve(spec: dict[str, Any], node: Any) -> Any:
    if isinstance(node, dict) and "$ref" in node:
        ref = str(node["$ref"])
        if ref.startswith("#/"):
            target: Any = spec
            for part in ref[2:].split("/"):
                target = target.get(part.replace("~1", "/").replace("~0", "~"), {})
            return _resolve(spec, target)
    return node


def _schema_types(node: Any) -> tuple[str, ...]:
    if not isinstance(node, dict):
        return ()
    kind = node.get("type")
    if isinstance(kind, str):
        return (kind,)
    if isinstance(kind, list):
        return tuple(sorted(str(k) for k in kind))
    if "properties" in node:
        return ("object",)
    return ()


def _response_fields(
    spec: dict[str, Any], op: dict[str, Any]
) -> dict[str, dict[str, tuple[str, ...]]]:
    fields: dict[str, dict[str, tuple[str, ...]]] = {}
    for code, response in (op.get("responses") or {}).items():
        response = _resolve(spec, response)
        code_fields = fields.setdefault(str(code), {})
        for media in (response.get("content") or {}).values():
            schema = _resolve(spec, (media or {}).get("schema") or {})
            props = schema.get("properties") or {}
            for name, prop in props.items():
                code_fields[name] = _schema_types(_resolve(spec, prop))
    return fields


def _required_body(spec: dict[str, Any], op: dict[str, Any]) -> set[str]:
    body = _resolve(spec, op.get("requestBody") or {})
    required: set[str] = set()
    for media in (body.get("content") or {}).values():
        schema = _resolve(spec, (media or {}).get("schema") or {})
        required.update(str(k) for k in schema.get("required") or [])
    return required


def _operations(spec: dict[str, Any]) -> dict[str, dict[str, Any]]:
    result: dict[str, dict[str, Any]] = {}
    for path, item in (spec.get("paths") or {}).items():
        for method, op in (item or {}).items():
            if method.lower() not in HTTP_METHODS or not isinstance(op, dict):
                continue
            params = (item.get("parameters") or []) + (op.get("parameters") or [])
            required = {
                f"{p['in']}:{p['name']}"
                for p in (_resolve(spec, raw) for raw in params)
                if isinstance(p, dict) and p.get("in") and p.get("name") and p.get("required")
            }
            result[f"{method.upper()} {path}"] = {
                "required_params": required,
                "required_body": _required_body(spec, op),
                "response_fields": _response_fields(spec, op),
            }
    return result


def diff_openapi(
    baseline: dict[str, Any], candidate: dict[str, Any], findings: list[dict[str, str]]
) -> dict[str, Any]:
    base_ops = _operations(baseline)
    cand_ops = _operations(candidate)
    metrics: dict[str, Any] = {
        "baseline_operations": len(base_ops),
        "candidate_operations": len(cand_ops),
        "removed_operations": 0,
        "broken_contracts": 0,
    }
    for key in sorted(set(base_ops) - set(cand_ops)):
        findings.append(finding("HG-API-ROUTE-REMOVED", "error", "operation removed", key))
        metrics["removed_operations"] += 1
    for key in sorted(set(base_ops) & set(cand_ops)):
        old, new = base_ops[key], cand_ops[key]
        for param in sorted(new["required_params"] - old["required_params"]):
            findings.append(
                finding("HG-API-REQUIRED-PARAM", "error", f"new required parameter {param}", key)
            )
            metrics["broken_contracts"] += 1
        for field in sorted(new["required_body"] - old["required_body"]):
            findings.append(
                finding("HG-API-REQUIRED-BODY", "error", f"new required body field {field}", key)
            )
            metrics["broken_contracts"] += 1
        for code, old_fields in old["response_fields"].items():
            new_fields = new["response_fields"].get(code, {})
            for name in sorted(set(old_fields) - set(new_fields)):
                findings.append(
                    finding(
                        "HG-API-RESPONSE-FIELD",
                        "error",
                        f"response {code} field {name!r} removed",
                        key,
                    )
                )
                metrics["broken_contracts"] += 1
            for name in sorted(set(old_fields) & set(new_fields)):
                old_types, new_types = old_fields[name], new_fields[name]
                if old_types and new_types and old_types != new_types:
                    findings.append(
                        finding(
                            "HG-API-TYPE",
                            "error",
                            f"response {code} field {name!r} type {old_types} -> {new_types}",
                            key,
                        )
                    )
                    metrics["broken_contracts"] += 1
    return metrics


def _span_duration_us(span: dict[str, Any]) -> int:
    """Normalize to microseconds: Jaeger `duration` is us; OTel exports nanoseconds."""
    for key in ("duration_us", "durationUs"):
        if key in span:
            return int(span[key] or 0)
    if "durationMs" in span:
        return int(float(span["durationMs"]) * 1000)
    if "startTimeUnixNano" in span and "endTimeUnixNano" in span:
        return (int(span["endTimeUnixNano"]) - int(span["startTimeUnixNano"])) // 1000
    return int(span.get("duration") or 0)


def _attribute_value(raw: Any) -> Any:
    if isinstance(raw, dict):
        for key in ("stringValue", "intValue", "boolValue", "doubleValue"):
            if key in raw:
                return raw[key]
    return raw


def _span_attributes(span: dict[str, Any]) -> dict[str, Any]:
    attrs = span.get("attributes")
    if isinstance(attrs, dict):
        return attrs
    pairs = attrs if isinstance(attrs, list) else span.get("tags") or []
    return {
        str(item.get("key")): _attribute_value(item.get("value"))
        for item in pairs
        if isinstance(item, dict) and item.get("key")
    }


def load_spans(path: Path) -> list[dict[str, Any]]:
    data = json.loads(path.read_text(encoding="utf-8"))
    if isinstance(data, list):
        raw = data
    elif isinstance(data, dict) and "spans" in data:
        raw = data["spans"]
    elif isinstance(data, dict) and "data" in data:
        raw = [span for trace in data["data"] for span in trace.get("spans", [])]
    else:
        raise ValueError(f"unrecognized span export: {path}")
    return [span for span in raw if isinstance(span, dict)]


def _is_root(span: dict[str, Any]) -> bool:
    """Root = no live parent id and no CHILD_OF reference (Jaeger keeps parents there)."""
    for key in ("parentSpanId", "parentSpanID", "parent_span_id", "parentId"):
        parent = str(span.get(key) or "")
        if parent and parent.strip("0") and parent.lower() not in {"none", "null"}:
            return False
    for ref in span.get("references") or []:
        if not isinstance(ref, dict) or str(ref.get("refType", "")).upper() != "CHILD_OF":
            continue
        if str(ref.get("spanID") or "").strip("0"):
            return False
    return True


def span_metrics(spans: list[dict[str, Any]]) -> dict[str, Any]:
    durations = sorted(_span_duration_us(s) for s in spans) or [0]
    index = max(0, math.ceil(len(durations) * 0.95) - 1)
    return {
        "spans": len(spans),
        "child_spans": sum(1 for s in spans if not _is_root(s)),
        "p95_us": durations[index],
        "p95_ms": round(durations[index] / 1000, 3),
    }


def check_spans(
    baseline: list[dict[str, Any]], candidate: list[dict[str, Any]], findings: list[dict[str, str]]
) -> dict[str, Any]:
    base, cand = span_metrics(baseline), span_metrics(candidate)
    leaks = 0
    for span in candidate:
        for key, value in _span_attributes(span).items():
            if _contains_unredacted_secret(f"{key}={value}"):
                leaks += 1
                findings.append(
                    finding(
                        "HG-API-SECRET-LEAK",
                        "error",
                        f"span attribute {str(key)[:80]!r} contains an unredacted secret",
                        str(span.get("name") or span.get("operationName") or "?"),
                    )
                )
    extra = cand["child_spans"] - base["child_spans"]
    grew = cand["child_spans"] > base["child_spans"] * N1_SPAN_GROWTH
    if base["child_spans"] and grew and extra >= N1_MIN_EXTRA:
        findings.append(
            finding(
                "HG-API-N-PLUS-1",
                "error",
                f"child spans grew {base['child_spans']} -> {cand['child_spans']} (+{extra})",
            )
        )
    latency_delta = cand["p95_us"] - base["p95_us"]
    if (
        base["p95_us"]
        and cand["p95_us"] > base["p95_us"] * P95_GROWTH
        and latency_delta > P95_MIN_EXTRA_US
    ):
        findings.append(
            finding(
                "HG-API-P95-REGRESSION",
                "error",
                f"p95 latency {base['p95_ms']}ms -> {cand['p95_ms']}ms",
            )
        )
    return {
        "baseline_spans": base["spans"],
        "candidate_spans": cand["spans"],
        "baseline_p95_ms": base["p95_ms"],
        "candidate_p95_ms": cand["p95_ms"],
        "span_delta": extra,
        "secret_leaks": leaks,
    }


def verify_api(
    *,
    repo: Path,
    openapi_baseline: Path | None = None,
    openapi_candidate: Path | None = None,
    spans_baseline: Path | None = None,
    spans_candidate: Path | None = None,
) -> dict[str, Any]:
    started = time.monotonic()
    findings: list[dict[str, str]] = []
    metrics: dict[str, Any] = {}
    artifacts: list[str] = []
    if bool(openapi_baseline) != bool(openapi_candidate):
        findings.append(
            finding("HG-API-INPUT-PAIR", "error", "both OpenAPI baseline and candidate required")
        )
    if bool(spans_baseline) != bool(spans_candidate):
        findings.append(
            finding("HG-API-INPUT-PAIR", "error", "both span baseline and candidate required")
        )
    if openapi_baseline and openapi_candidate:
        try:
            base_spec = json.loads(openapi_baseline.read_text(encoding="utf-8"))
            cand_spec = json.loads(openapi_candidate.read_text(encoding="utf-8"))
            metrics.update(diff_openapi(base_spec, cand_spec, findings))
            artifacts.extend([str(openapi_baseline), str(openapi_candidate)])
        except (OSError, json.JSONDecodeError) as exc:
            findings.append(finding("HG-API-OPENAPI-INVALID", "error", str(exc)[:200]))
    if spans_baseline and spans_candidate:
        try:
            base_spans = load_spans(spans_baseline)
            cand_spans = load_spans(spans_candidate)
            metrics.update(check_spans(base_spans, cand_spans, findings))
            artifacts.extend([str(spans_baseline), str(spans_candidate)])
        except (OSError, ValueError, json.JSONDecodeError) as exc:
            findings.append(finding("HG-API-SPANS-INVALID", "error", str(exc)[:200]))
    if not artifacts and not findings:
        findings.append(finding("HG-API-NO-INPUT", "error", "no OpenAPI or span inputs provided"))
    errors = sum(1 for f in findings if f["severity"] == "error")
    report = build_report(
        layer="api",
        findings=findings,
        metrics=metrics,
        summary=f"API verify: findings={len(findings)} errors={errors}",
        started=started,
        repo=repo,
        artifacts=artifacts,
    )
    return report


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="hkit API/OTel verifier (verify/2)")
    parser.add_argument("--openapi-baseline", type=Path)
    parser.add_argument("--openapi-candidate", type=Path)
    parser.add_argument("--spans-baseline", type=Path)
    parser.add_argument("--spans-candidate", type=Path)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--repo", type=Path, default=Path("."))
    args = parser.parse_args(argv)
    report = verify_api(
        repo=args.repo,
        openapi_baseline=args.openapi_baseline,
        openapi_candidate=args.openapi_candidate,
        spans_baseline=args.spans_baseline,
        spans_candidate=args.spans_candidate,
    )
    target = write_report(report, args.out, args.repo)
    print_verdict(report, target)
    return exit_code(report)


if __name__ == "__main__":
    raise SystemExit(main())
