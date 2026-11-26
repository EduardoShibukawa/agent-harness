"""UI verifier: Playwright trace extraction, L0/L1 structure, L2 pixel diff, L3 visual judge."""

from __future__ import annotations

import argparse
import json
import re
import struct
import time
import zipfile
import zlib
from pathlib import Path
from typing import Any

from hkit_data.verify_common import (
    build_report,
    exit_code,
    finding,
    new_run_id,
    print_verdict,
    validate_payload,
    write_report,
)
from hkit_data.vision_judge import build_visual_judge_request, run_visual_judge

PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
PIXEL_DELTA = 8.0
MAX_SUMMARY_BYTES = 3800
RGB = list[bytearray]


def _paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    return b if pb <= pc else c


def read_png(path: Path) -> tuple[int, int, RGB]:
    """Decode 8-bit non-interlaced PNGs (gray/gray-alpha/RGB/RGBA) using only stdlib."""
    raw = path.read_bytes()
    if raw[:8] != PNG_SIGNATURE:
        raise ValueError(f"not a PNG: {path}")
    pos, width, height, depth, color, interlace = 8, 0, 0, 0, 0, 0
    idat = bytearray()
    while pos + 12 <= len(raw):
        length = int.from_bytes(raw[pos : pos + 4], "big")
        ctype = raw[pos + 4 : pos + 8]
        data = raw[pos + 8 : pos + 8 + length]
        pos += length + 12
        if ctype == b"IHDR":
            width, height = struct.unpack(">II", data[:8])
            depth, color, interlace = data[8], data[9], data[12]
        elif ctype == b"IDAT":
            idat.extend(data)
        elif ctype == b"IEND":
            break
    channels = {0: 1, 2: 3, 4: 2, 6: 4}.get(color)
    if depth != 8 or channels is None or interlace != 0 or not width or not height:
        raise ValueError(f"unsupported PNG (depth={depth} color={color} interlace={interlace})")
    stride = width * channels
    data = zlib.decompress(bytes(idat))
    if len(data) < height * (stride + 1):
        raise ValueError(f"truncated PNG scanlines: {path}")
    prev = bytearray(stride)
    rows: RGB = []
    for y in range(height):
        offset = y * (stride + 1)
        kind = data[offset]
        line = bytearray(data[offset + 1 : offset + 1 + stride])
        for i in range(stride):
            a = line[i - channels] if i >= channels else 0
            b = prev[i]
            c = prev[i - channels] if i >= channels else 0
            if kind == 1:
                line[i] = (line[i] + a) & 0xFF
            elif kind == 2:
                line[i] = (line[i] + b) & 0xFF
            elif kind == 3:
                line[i] = (line[i] + (a + b) // 2) & 0xFF
            elif kind == 4:
                line[i] = (line[i] + _paeth(a, b, c)) & 0xFF
        prev = line
        rows.append(_to_rgb(line, channels))
    return width, height, rows


def _to_rgb(line: bytearray, channels: int) -> bytearray:
    if channels == 3:
        return line
    if channels < 3:
        return bytearray(value for byte in line for value in (byte, byte, byte))
    out = bytearray()
    for i in range(0, len(line), channels):
        out.extend(line[i : i + 3])
    return out


def _chunk(ctype: bytes, data: bytes) -> bytes:
    return (
        struct.pack(">I", len(data))
        + ctype
        + data
        + struct.pack(">I", zlib.crc32(ctype + data) & 0xFFFFFFFF)
    )


def write_png(path: Path, width: int, height: int, rows: RGB) -> None:
    raw = b"".join(b"\x00" + bytes(row) for row in rows)
    body = (
        PNG_SIGNATURE
        + _chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
        + _chunk(b"IDAT", zlib.compress(raw, 9))
        + _chunk(b"IEND", b"")
    )
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(body)


def _blank(width: int, height: int) -> RGB:
    return [bytearray(b"\xff" * (width * 3)) for _ in range(height)]


def _blit(target: RGB, src: RGB, x0: int, y0: int) -> None:
    """Clip-copy `src` at (x0, y0); never grows a target row out of shape."""
    for y, line in enumerate(src):
        if y0 + y >= len(target):
            break
        dst = target[y0 + y]
        start = x0 * 3
        end = min(len(dst), start + len(line))
        if start < end:
            dst[start:end] = line[: end - start]


def _pad(rows: RGB, width: int, height: int) -> RGB:
    out = _blank(width, height)
    _blit(out, rows, 0, 0)
    return out


def pixel_diff(
    before: Path, after: Path, out_dir: Path
) -> tuple[dict[str, Any], list[dict[str, str]]]:
    findings: list[dict[str, str]] = []
    bw, bh, brows = read_png(before)
    aw, ah, arows = read_png(after)
    resized = (bw, bh) != (aw, ah)
    if resized:
        findings.append(
            finding(
                "HG-UI-DIMENSION",
                "error",
                f"image size changed {bw}x{bh} -> {aw}x{ah}",
                before.name,
            )
        )
        width, height = max(bw, aw), max(bh, ah)
        brows, arows = _pad(brows, width, height), _pad(arows, width, height)
    else:
        width, height = bw, bh
    changed = 0
    min_x, min_y, max_x, max_y = width, height, -1, -1
    diff_rows: RGB = []
    for y in range(height):
        row_b, row_a = brows[y], arows[y]
        out_row = bytearray()
        for x in range(width):
            i = x * 3
            delta = max(
                abs(row_b[i] - row_a[i]),
                abs(row_b[i + 1] - row_a[i + 1]),
                abs(row_b[i + 2] - row_a[i + 2]),
            )
            if delta > PIXEL_DELTA:
                changed += 1
                min_x, min_y = min(min_x, x), min(min_y, y)
                max_x, max_y = max(max_x, x), max(max_y, y)
                out_row.extend(b"\xff\x00\x00")
            else:
                out_row.extend(b"\xdc\xdc\xdc")
        diff_rows.append(out_row)
    if resized:
        ratio, bbox = 1.0, [0, 0, width - 1, height - 1]
    else:
        ratio = changed / (width * height) if width and height else 0.0
        bbox = [min_x, min_y, max_x, max_y] if changed else None
    diff_path = out_dir / "diff.png"
    write_png(diff_path, width, height, diff_rows)
    gap = 4
    sheet = _blank(width * 3 + gap * 2, height)
    _blit(sheet, brows, 0, 0)
    _blit(sheet, arows, width + gap, 0)
    _blit(sheet, diff_rows, width * 2 + gap * 2, 0)
    sheet_path = out_dir / "contact_sheet.png"
    write_png(sheet_path, width * 3 + gap * 2, height, sheet)
    metrics = {
        "diff_ratio": round(ratio, 6),
        "diff_pixels": changed,
        "bbox": bbox,
        "diff_png": str(diff_path),
        "contact_sheet": str(sheet_path),
    }
    return metrics, findings


DESIGN_HEADING_RE = re.compile(r"^##\s+(?:\d+[.)]\s*)?Design\s*$")
DESIGN_FIELD_RE = re.compile(r"^-\s+\*\*([^*]+)\*\*:\s*(.*)$")
DESIGN_FIELDS = ("identity", "palette", "typography", "mood", "dials")
DESIGN_VALUE_LIMIT = 512


def _extract_design(spec: Path) -> dict[str, str]:
    """Read only the first '## [n.] Design' body; each field is bounded data, never code."""
    try:
        text = spec.read_text(encoding="utf-8")
    except OSError:
        return {}
    lines = text.splitlines()
    start = next((i for i, line in enumerate(lines) if DESIGN_HEADING_RE.match(line.strip())), None)
    if start is None:
        return {}
    design: dict[str, str] = {}
    for line in lines[start + 1 :]:
        if line.startswith("## "):
            break
        match = DESIGN_FIELD_RE.match(line.strip())
        if not match:
            continue
        field = match.group(1).strip().lower()
        if field in DESIGN_FIELDS:
            design[field] = match.group(2).strip()[:DESIGN_VALUE_LIMIT]
    return design


def _num(value: Any) -> float:
    try:
        return float(value)
    except (TypeError, ValueError):
        return 0.0


def _geom(element: dict[str, Any]) -> dict[str, Any]:
    return {
        "selector": str(element.get("selector") or "?"),
        **{k: _num(element.get(k)) for k in ("x", "y", "width", "height")},
    }


def _overlap(a: dict[str, Any], b: dict[str, Any]) -> float:
    w = min(a["x"] + a["width"], b["x"] + b["width"]) - max(a["x"], b["x"])
    h = min(a["y"] + a["height"], b["y"] + b["height"]) - max(a["y"], b["y"])
    return w * h if w > 0 and h > 0 else 0.0


PLACEHOLDER_WORDS = ("lorem ipsum", "john doe", "jane doe", "example.com")
PLACEHOLDER_RE = re.compile(
    r"\b(?:" + "|".join(re.escape(term) for term in PLACEHOLDER_WORDS) + r")\b", re.IGNORECASE
)
ANCHOR_RE = re.compile(r"^#(.+)$")


def _placeholder(text: str) -> str | None:
    match = PLACEHOLDER_RE.search(text)
    return match.group(0) if match else None


def analyze_structure(snapshot: dict[str, Any]) -> tuple[list[dict[str, str]], dict[str, Any]]:
    """L0/L1 invariants: console/page errors, 5xx, overflow, AABB collisions, axe impact,
    plus deterministic element anti-slop rules (HG-UI-DEAD-LINK, HG-UI-DEAD-ANCHOR,
    HG-UI-PLACEHOLDER, HG-UI-FIELDS-MISSING).
    """
    findings: list[dict[str, str]] = []
    console = snapshot.get("console_errors") or []
    page_errors = snapshot.get("page_errors") or []
    responses = snapshot.get("responses") or []
    axe = [a for a in snapshot.get("axe_violations") or [] if isinstance(a, dict)]
    if console:
        findings.append(
            finding("HG-UI-CONSOLE", "error", f"{len(console)} console errors", "console")
        )
    if page_errors:
        findings.append(
            finding("HG-UI-PAGEERROR", "error", f"{len(page_errors)} page errors", "page")
        )
    bad = [r for r in responses if isinstance(r, dict) and int(r.get("status") or 0) >= 500]
    if bad:
        findings.append(
            finding("HG-UI-HTTP-5XX", "error", f"{len(bad)} HTTP 5xx responses", "network")
        )
    elements = [e for e in snapshot.get("elements") or [] if isinstance(e, dict)]
    rects = [_geom(e) for e in elements]
    ids = {str(e["id"]) for e in elements if e.get("id")}
    dead_links, dead_anchors, placeholders = [], [], []
    has_fields = False
    for element in elements:
        if any(key in element for key in ("tag", "href", "id", "text")):
            has_fields = True
        href = element.get("href")
        selector = str(element.get("selector") or "?")
        if element.get("tag") == "a" and (
            not href or href == "#" or str(href).lower().startswith("javascript:")
        ):
            dead_links.append(selector)
        match = ANCHOR_RE.match(str(href)) if isinstance(href, str) else None
        if match and match.group(1) not in ids:
            dead_anchors.append(selector)
        text = element.get("text")
        if element.get("in_code") is not True and isinstance(text, str):
            hit = _placeholder(text)
            if hit:
                placeholders.append(f"{selector}:{hit}")
    if dead_links:
        findings.append(
            finding(
                "HG-UI-DEAD-LINK",
                "error",
                f"{len(dead_links)} dead links: {dead_links[:5]}",
                "navigation",
            )
        )
    if dead_anchors:
        findings.append(
            finding(
                "HG-UI-DEAD-ANCHOR",
                "error",
                f"{len(dead_anchors)} dead anchors: {dead_anchors[:5]}",
                "navigation",
            )
        )
    if placeholders:
        findings.append(
            finding(
                "HG-UI-PLACEHOLDER",
                "error",
                f"{len(placeholders)} placeholders: {placeholders[:5]}",
                "content",
            )
        )
    if not has_fields:
        findings.append(
            finding(
                "HG-UI-FIELDS-MISSING",
                "info",
                "snapshot elements lack tag/href/id/text; anti-slop rules not applicable",
                "content",
            )
        )
    viewport = snapshot.get("viewport") or {}
    width = int(_num(viewport.get("width")))
    height = int(_num(viewport.get("height")))
    overflow = [
        r["selector"]
        for r in rects
        if width > 0 and (r["x"] + r["width"] > width + 1 or r["x"] < -1)
    ]
    if overflow:
        findings.append(
            finding("HG-UI-OVERFLOW", "error", f"horizontal overflow: {overflow[:5]}", "layout")
        )
    constrained = rects[:200]
    collisions = [
        (left["selector"], right["selector"])
        for i, left in enumerate(constrained)
        for right in constrained[i + 1 :]
        if _overlap(left, right) > 4
    ]
    if collisions:
        findings.append(
            finding(
                "HG-UI-AABB-COLLISION",
                "error",
                f"{len(collisions)} AABB collisions: {collisions[:5]}",
                "layout",
            )
        )
    critical = [a for a in axe if str(a.get("impact", "")) in {"critical", "serious"}]
    if critical:
        findings.append(
            finding(
                "HG-UI-AXE",
                "error",
                f"{len(critical)} critical/serious axe violations",
                "accessibility",
            )
        )
    hurt = {selector for pair in collisions for selector in pair} | set(overflow)
    spatial = [
        {"selector": r["selector"], **{k: int(r[k]) for k in ("x", "y", "width", "height")}}
        for r in rects
        if r["selector"] in hurt
    ][:20]
    metrics = {
        "console_errors": len(console),
        "page_errors": len(page_errors),
        "http_5xx": len(bad),
        "overflow_count": len(overflow),
        "aabb_collisions": len(collisions),
        "axe_critical": len(critical),
        "dead_links": len(dead_links),
        "dead_anchors": len(dead_anchors),
        "placeholders": len(placeholders),
        "spatial_map": json.dumps(spatial, separators=(",", ":")),
        "viewport_width": width,
        "viewport_height": height,
    }
    return findings, metrics


def _bounded(payload: dict[str, Any]) -> dict[str, Any]:
    """Shrink the payload below 4 KB without ever emptying a non-empty list in one step."""
    lists = ["screenshots", "request_ids", "http_errors", "console_errors", "last_actions"]
    while len(json.dumps(payload).encode()) > MAX_SUMMARY_BYTES:
        shrinkable = [key for key in lists if len(payload.get(key) or []) > 1]
        if shrinkable:
            key = max(shrinkable, key=lambda k: len(json.dumps(payload[k])))
            items = payload[key]
            payload[key] = items[: max(1, len(items) // 2)]
            payload["truncated"] = True
            continue
        strings = [k for k, v in payload.items() if isinstance(v, str) and len(v) > 40]
        if not strings:
            break
        key = max(strings, key=lambda k: len(payload[k]))
        payload[key] = payload[key][: len(payload[key]) // 2]
        payload["truncated"] = True
    return payload


def extract_playwright_trace(trace_zip: Path, max_actions: int = 20) -> dict[str, Any]:
    """Parse Playwright NDJSON ZIP members into a bounded (< 4 KB) failure summary."""
    console: list[str] = []
    page_errors: list[str] = []
    http_errors: list[dict[str, Any]] = []
    request_ids: list[str] = []
    actions: list[dict[str, Any]] = []
    screenshots: list[str] = []
    with zipfile.ZipFile(trace_zip) as archive:
        for name in archive.namelist():
            if name.lower().endswith((".png", ".jpg", ".jpeg")):
                screenshots.append(name)
                continue
            if not name.endswith((".trace", ".network", ".ndjson")):
                continue
            for line in archive.read(name).decode("utf-8", "ignore").splitlines():
                try:
                    event = json.loads(line)
                except json.JSONDecodeError:
                    continue
                if not isinstance(event, dict):
                    continue
                console.extend(_trace_console(event))
                page_errors.extend(_trace_page_error(event))
                http, ids = _trace_network(event)
                http_errors.extend(http)
                request_ids.extend(ids)
                if event.get("type") in {"before", "after"} and event.get("method"):
                    actions.append(
                        {
                            "type": event["type"],
                            "method": str(event["method"])[:120],
                            "error": bool(event.get("error")),
                        }
                    )
    summary = {
        "console_errors": console[:10],
        "page_errors": page_errors[:10],
        "http_errors": http_errors[:10],
        "request_ids": sorted(set(request_ids))[:20],
        "last_actions": actions[-max_actions:] if max_actions > 0 else [],
        "screenshots": screenshots[:50],
        "action_count": len(actions),
        "console_count": len(console),
        "http_error_count": len(http_errors),
        "screenshot_count": len(screenshots),
        "truncated": False,
    }
    return _bounded(summary)


def _trace_console(event: dict[str, Any]) -> list[str]:
    kind = event.get("type")
    is_console = kind == "console" or (kind == "event" and event.get("method") == "console")
    if is_console and str(event.get("messageType", "")) == "error":
        return [str(event.get("text", ""))[:200]]
    return []


def _trace_page_error(event: dict[str, Any]) -> list[str]:
    if event.get("type") == "event" and event.get("method") == "pageError":
        params = event.get("params") or {}
        error = params.get("error") or {}
        return [str(error.get("message", ""))[:200]]
    if event.get("type") == "pageError":
        error = event.get("error") or {}
        return [str(error.get("message", ""))[:200]]
    return []


def _trace_network(event: dict[str, Any]) -> tuple[list[dict[str, Any]], list[str]]:
    http: list[dict[str, Any]] = []
    ids: list[str] = []
    snapshot = event.get("snapshot") or {}
    response = snapshot.get("response") or {}
    request = snapshot.get("request") or {}
    status = response.get("status")
    if isinstance(status, int) and status >= 400:
        headers = response.get("headers") or []
        if isinstance(headers, dict):
            pairs = headers.items()
        else:
            pairs = [
                (h.get("name", ""), h.get("value", "")) for h in headers if isinstance(h, dict)
            ]
        rid = next((str(v) for k, v in pairs if str(k).lower() == "x-request-id"), None)
        http.append(
            {
                "status": status,
                "url": str(request.get("url", ""))[:200],
                "request_id": rid,
            }
        )
        if rid:
            ids.append(rid)
    return http, ids


def _affected_selectors(elements: list[Any], bbox: list[int] | None) -> list[str]:
    if not bbox:
        return []
    box = {"x": bbox[0], "y": bbox[1], "width": bbox[2] - bbox[0], "height": bbox[3] - bbox[1]}
    return [
        rect["selector"]
        for rect in (_geom(e) for e in elements if isinstance(e, dict))
        if _overlap(box, rect) > 0
    ][:20]


def verify_ui(
    *,
    repo: Path,
    trace: Path | None = None,
    snapshot: Path | None = None,
    before: Path | None = None,
    after: Path | None = None,
    spec: Path | None = None,
    threshold: float = 0.01,
    judge: bool = False,
    offline: bool = False,
    out_dir: Path | None = None,
) -> dict[str, Any]:
    started = time.monotonic()
    run_id = new_run_id("ui")
    work = out_dir or repo / ".storage" / "verify-ui" / run_id
    work.mkdir(parents=True, exist_ok=True)
    findings: list[dict[str, str]] = []
    metrics: dict[str, Any] = {}
    artifacts: list[str] = []
    affected: list[str] = []
    snapshot_data: dict[str, Any] = {}

    if trace:
        try:
            summary = extract_playwright_trace(trace)
        except (OSError, zipfile.BadZipFile) as exc:
            findings.append(finding("HG-UI-TRACE-INVALID", "error", str(exc)[:200], str(trace)))
            summary = {}
        if summary:
            trace_path = work / "trace_summary.json"
            trace_path.write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
            artifacts.append(str(trace_path))
            snapshot_data["console_errors"] = summary["console_errors"]
            snapshot_data["page_errors"] = summary["page_errors"]
            snapshot_data["responses"] = summary["http_errors"]
            metrics.update(
                trace_actions=summary["action_count"],
                trace_console_errors=summary["console_count"],
                trace_http_errors=summary["http_error_count"],
                trace_screenshots=summary["screenshot_count"],
                trace_request_ids=len(summary["request_ids"]),
            )

    if snapshot:
        try:
            snapshot_data.update(json.loads(snapshot.read_text(encoding="utf-8")))
        except (OSError, json.JSONDecodeError) as exc:
            findings.append(finding("HG-UI-SNAPSHOT-INVALID", "error", str(exc)[:200]))

    structure, spatial = analyze_structure(snapshot_data)
    findings.extend(structure)
    metrics.update(spatial)
    failures = [f"{f['rule_id']}: {f['message']}" for f in structure]

    contact_sheet = ""
    if before and after:
        try:
            diff_metrics, diff_findings = pixel_diff(before, after, work)
            findings.extend(diff_findings)
            bbox = diff_metrics["bbox"]
            affected = _affected_selectors(snapshot_data.get("elements") or [], bbox)
            metrics.update(
                diff_ratio=diff_metrics["diff_ratio"],
                diff_pixels=diff_metrics["diff_pixels"],
                diff_bbox=json.dumps(bbox) if bbox else "",
                affected_selectors=json.dumps(affected),
                affected_count=len(affected),
            )
            artifacts.extend([diff_metrics["diff_png"], diff_metrics["contact_sheet"]])
            contact_sheet = diff_metrics["contact_sheet"]
            l2_path = work / "l2.json"
            l2 = {
                "diff_ratio": diff_metrics["diff_ratio"],
                "bbox": bbox,
                "affected_selectors": affected,
            }
            l2_path.write_text(json.dumps(l2, indent=2) + "\n", encoding="utf-8")
            artifacts.append(str(l2_path))
        except (OSError, ValueError, zlib.error) as exc:
            findings.append(finding("HG-UI-PIXEL-INVALID", "error", str(exc)[:200]))
    elif before or after:
        findings.append(finding("HG-UI-PIXEL-PAIR", "error", "both --before and --after required"))

    ratio = float(metrics.get("diff_ratio") or 0.0)
    if judge or ratio > threshold:
        request = build_visual_judge_request(
            contact_sheet, ratio, affected, failures, design=_extract_design(spec) if spec else {}
        )
        verdict = run_visual_judge(
            request, repo=repo, offline=offline, affected=affected, failures=failures
        )
        judge_path = work / "visual_judge.json"
        judge_path.write_text(json.dumps(verdict, indent=2) + "\n", encoding="utf-8")
        artifacts.append(str(judge_path))
        metrics["judge_status"] = verdict["status"]
        metrics["judge_confidence"] = verdict["confidence"]
        metrics["judge_triggered"] = True
        if verdict["status"] == "FAIL":
            findings.append(finding("HG-UI-VISUAL-JUDGE", "error", "visual judge rejected change"))
    else:
        metrics["judge_triggered"] = False

    verdict_status = "FAIL" if any(f["severity"] == "error" for f in findings) else "PASS"
    report = build_report(
        layer="ui",
        findings=findings,
        metrics=metrics,
        summary=(
            f"UI verify: findings={len(findings)} diff_ratio={ratio:.4f} "
            f"selectors={len(affected)} judge={metrics.get('judge_status', 'not-run')}"
        ),
        started=started,
        repo=repo,
        artifacts=artifacts,
        verdict=verdict_status,
        run_id=run_id,
    )
    validate_payload("verify_report.schema.json", report)
    return report


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="hkit UI verifier (verify/2)")
    parser.add_argument("--trace", type=Path)
    parser.add_argument("--snapshot", type=Path)
    parser.add_argument("--before", type=Path)
    parser.add_argument("--after", type=Path)
    parser.add_argument("--spec", type=Path)
    parser.add_argument("--threshold", type=float, default=0.01)
    parser.add_argument("--judge", action="store_true")
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--out-dir", type=Path)
    parser.add_argument("--repo", type=Path, default=Path("."))
    args = parser.parse_args(argv)
    report = verify_ui(
        repo=args.repo,
        trace=args.trace,
        snapshot=args.snapshot,
        before=args.before,
        after=args.after,
        spec=args.spec,
        threshold=args.threshold,
        judge=args.judge,
        offline=args.offline,
        out_dir=args.out_dir,
    )
    target = write_report(report, args.out, args.repo)
    print_verdict(report, target)
    return exit_code(report)


if __name__ == "__main__":
    raise SystemExit(main())
