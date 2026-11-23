"""Versioned assistant-turn block contract (``blocks/1``).

One document is simultaneously the API payload, the stored transcript format and the renderer
input. The server builds and validates it from Gold/OLTP-grounded tool results plus the model's
prose; the browser never decides what a number means and never receives execution authority.

Legacy turns (``chart_snapshot`` / ``pending_approval`` inside ``actions_json``) are projected
here *at read time*. Nothing rewrites an old transcript.
"""

from __future__ import annotations

import json
import numbers
import re
from collections.abc import Mapping, Sequence
from typing import Any

from common.money import fmt_money

BLOCK_SCHEMA = "blocks/1"
BLOCK_VERSIONS: dict[str, int] = {
    "text": 1,
    "table": 1,
    "chart": 1,
    "kpi": 1,
    "receipt": 1,
    "approval": 1,
    "suggestions": 1,
}
MAX_SUGGESTIONS = 6
KNOWN_CHART_KINDS = frozenset({"horizontal_bars", "settlement_split"})
MAX_BLOCKS = 12
MAX_ID_CHARS = 128
MAX_TEXT_CHARS = 12_000
MAX_PAYLOAD_CHARS = 16_000
MAX_DOC_CHARS = 64_000
MAX_COLUMNS = 30
MAX_ROWS = 100
MAX_ITEMS = 40

# A real HTML tag or comment: `<b>`, `</b>`, `<a href="…">`, `<img onerror="a@b">`, `<x@y onmouseover=…>`, `<br/>`,
# `<!-- … -->`. Not prose that merely has angle brackets: an e-mail address is recognised by its whole shape
# (`<nerys@brindlecove.example>`: no whitespace, one `@`, ARCH-42), and "< USD 500 >" opens with a space, so
# both stay as written (ARCH-36). The browser renderer builds text nodes only (no innerHTML), so it is the
# XSS boundary; this is defence in depth.
_TAG = re.compile(r"(?:</|<(?![^\s<>@/]+@[^\s<>]+>))[A-Za-z][^\s<>/]*(?:[\s/][^<>]*)?>")
_COMMENT = re.compile(r"<!--.*?-->", re.DOTALL)
_HTML_TAG = re.compile(f"{_COMMENT.pattern}|{_TAG.pattern}", re.DOTALL)
_CONTROL = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]")
_INTERNAL_TOOLS = frozenset({"pending_approval", "chart_snapshot", "turn_receipt"})


class BlockValidationError(ValueError):
    """A candidate block document violates the contract; refuse the turn, never drop fields."""


_LINE_BREAK_TAG = re.compile(r"<\s*br\s*/?\s*>", re.IGNORECASE)
_OPENER = re.compile(r"<(?=\s*[A-Za-z/!])")  # any `<` that could still open a tag, a comment or a line break
_MAX_SANITIZE_PASSES = 8
_RAW_PROSE_FACTOR = 4
TRUNCATION_NOTE = "\n\n_… answer shortened to fit one turn; the full figures are in the table and the account tabs._"


def sanitize_prose(text: Any, limit: int = MAX_TEXT_CHARS) -> str:
    """Runtime defence for prose before it enters a block (ARCH-31): never a reason to refuse a turn.

    `<br>` becomes a line break, any other real HTML tag is neutralised (`<b>` -> `‹b›`, shown as text,
    never markup), control characters are dropped, and an over-long answer is cut at a line boundary
    with a note. The strict validator still refuses all of these in a document built by hand."""
    # Bounded first (ARCH-42): the answer is cut to `limit` below anyway, and each pass is linear in the input.
    out = _CONTROL.sub("", str(text or "")[: _RAW_PROSE_FACTOR * limit])
    # To a fixed point (ARCH-37): removing `<!---->` from `<scr<!---->ipt>` assembles a tag, and
    # neutralising `</b>` in `<b x </b> y>` frees a wider one. Prose needs one or two passes; input nested on
    # purpose could need one per `<`, so after a few passes every `<` that could still open a tag, a comment
    # or a line break is neutralised in one linear step. The result has nothing left for the validator to find.
    for _ in range(_MAX_SANITIZE_PASSES):
        step = _COMMENT.sub("", out)
        step = _LINE_BREAK_TAG.sub("\n", step)
        step = _TAG.sub(lambda m: "‹" + m.group(0)[1:-1] + "›", step)
        if step == out:
            break
        out = step
    else:
        out = _OPENER.sub("‹", _LINE_BREAK_TAG.sub("\n", _COMMENT.sub("", out)))
    if len(out) > limit:
        room = limit - len(TRUNCATION_NOTE)
        cut = out.rfind("\n", 0, room)
        out = out[: cut if cut > room // 2 else room].rstrip() + TRUNCATION_NOTE
    return out if out.strip() else "(no answer text)"


def _as_int(value: Any, field: str, *, minimum: int = 0) -> int:
    # Gold/DuckDB values may arrive as numpy integral scalars or exact floats; normalize once here
    # so the stored payload always contains plain Python integer cents.
    if isinstance(value, bool):
        raise BlockValidationError(f"{field} must be an integer >= {minimum}.")
    if isinstance(value, numbers.Integral):
        value = int(value)
    elif isinstance(value, float) and value.is_integer():
        value = int(value)
    if not isinstance(value, int) or value < minimum:
        raise BlockValidationError(f"{field} must be an integer >= {minimum}.")
    return value


def _as_text(value: Any, field: str, *, required: bool = False, limit: int = MAX_TEXT_CHARS) -> str:
    if not isinstance(value, str) or (required and not value.strip()) or len(value) > limit:
        raise BlockValidationError(f"{field} must be text of at most {limit} characters.")
    if _CONTROL.search(value):
        raise BlockValidationError(f"{field} contains a control character.")
    if _HTML_TAG.search(value):
        raise BlockValidationError(f"{field} contains HTML; only markdown is allowed.")
    return value


def _payload_chars(payload: Mapping[str, Any]) -> int:
    return len(json.dumps(payload, ensure_ascii=False, sort_keys=True, separators=(",", ":")))


def chart_payload(spec: Mapping[str, Any]) -> dict[str, Any]:
    """Project a Gold/OLTP-grounded chart spec into a ``chart/1`` payload.

    Every number is also formatted on the server (``*_label`` / ``summary``) so the UI never
    has to recompute money and a chart is readable without colour.
    """
    kind = str(spec.get("type") or spec.get("kind") or "")
    if kind not in KNOWN_CHART_KINDS:
        raise BlockValidationError(f"Unknown chart kind: {kind!r}.")
    currency = str(spec.get("currency") or "USD")
    title = _as_text(spec.get("title"), "chart title", required=True)
    # The settlement chart historically carries gross_cents instead of total_cents.
    total = _as_int(spec.get("total_cents", spec.get("gross_cents")), "chart total_cents")
    payload: dict[str, Any] = {
        "kind": kind,
        "title": title,
        "currency": currency,
        "total_cents": total,
        "total_label": fmt_money(total, currency),
        "items": [],
    }
    if kind == "horizontal_bars":
        items = []
        for item in spec.get("items") or []:
            cents = _as_int(item.get("value_cents"), "item value_cents")
            items.append(
                {
                    "label": str(item.get("label") or ""),
                    "value_cents": cents,
                    "value_label": fmt_money(cents, currency),
                    "pct": item.get("pct", 0),
                    "tone": item.get("tone", ""),
                }
            )
        payload["items"] = items
        summary = f"{title}. {payload['total_label']} total. " + "; ".join(
            f"{item['label']}: {item['value_label']}" for item in items
        )
        payload["summary"] = summary + "."
        if spec.get("footer_label") or spec.get("footer_value"):
            payload["footer"] = {
                "label": str(spec.get("footer_label") or ""),
                "value": str(spec.get("footer_value") or ""),
            }
    else:
        fields = {
            "gross_cents": spec.get("gross_cents"),
            "net_cents": spec.get("net_cents"),
            "pending_cents": spec.get("pending_cents"),
            "deductions_cents": spec.get("deductions_cents"),
            "refunds_cents": spec.get("refunds_cents"),
            "chargebacks_cents": spec.get("chargebacks_cents"),
        }
        for field, value in fields.items():
            cents = _as_int(value, field)
            payload[field] = cents
            payload[field.replace("_cents", "_label")] = fmt_money(cents, currency)
        payload["efficiency_pct"] = spec.get("efficiency_pct", 0)
        payload["items"] = [
            {
                "label": label,
                "value_cents": payload[field],
                "value_label": payload[field.replace("_cents", "_label")],
                "pct": (payload[field] * 100 / total) if total else 0,
                "tone": tone,
            }
            for label, field, tone in (
                ("Net settled", "net_cents", "emerald"),
                ("Pending", "pending_cents", "amber"),
                ("Deductions", "deductions_cents", "red"),
            )
        ]
        parts = [
            f"{title}.",
            f"Gross {payload['gross_label']}; net settled {payload['net_label']};",
            f"pending {payload['pending_label']}; deductions {payload['deductions_label']};",
            f"refunds {payload['refunds_label']}; chargebacks {payload['chargebacks_label']}.",
        ]
        if spec.get("footer_label") or spec.get("footer_value"):
            payload["footer"] = {
                "label": str(spec.get("footer_label") or ""),
                "value": str(spec.get("footer_value") or ""),
            }
            parts.append(f"{payload['footer']['label']}: {payload['footer']['value']}.")
        payload["summary"] = " ".join(parts)
    return payload


def chart_expected(spec: Mapping[str, Any]) -> dict[str, int]:
    """The tool-grounded numbers a chart block must reconcile with."""
    if spec.get("type") == "horizontal_bars" or spec.get("kind") == "horizontal_bars":
        return {"total_cents": _as_int(spec.get("total_cents"), "total_cents")}
    return {
        field: _as_int(spec.get(field, spec.get("gross_cents") if field == "total_cents" else None), field)
        for field in (
            "total_cents",
            "gross_cents",
            "net_cents",
            "pending_cents",
            "deductions_cents",
            "refunds_cents",
            "chargebacks_cents",
        )
    }


def _validate_chart(payload: dict[str, Any], expected: dict[str, int] | None) -> None:
    kind = payload.get("kind")
    if kind not in KNOWN_CHART_KINDS:
        raise BlockValidationError(f"Unsupported chart kind: {kind!r}.")
    _as_text(payload.get("title"), "chart title", required=True)
    _as_text(payload.get("summary"), "chart summary", required=True)
    if not re.fullmatch(r"[A-Z]{3}", str(payload.get("currency") or "")):
        raise BlockValidationError("chart currency must be an ISO currency code.")
    total = _as_int(payload.get("total_cents"), "chart total_cents")
    items = payload.get("items")
    if not isinstance(items, list) or not 1 <= len(items) <= MAX_ITEMS:
        raise BlockValidationError("chart items must contain 1-40 rows.")
    for item in items:
        if not isinstance(item, dict):
            raise BlockValidationError("chart item must be an object.")
        _as_text(item.get("label"), "chart item label", required=True)
        _as_int(item.get("value_cents"), "chart item value_cents")
    bar_sum = sum(int(item["value_cents"]) for item in items)
    if kind == "horizontal_bars":
        if bar_sum != total:
            raise BlockValidationError("chart items do not reconcile with total_cents.")
    else:
        fields = ("gross_cents", "net_cents", "pending_cents", "deductions_cents", "refunds_cents", "chargebacks_cents")
        values = {field: _as_int(payload.get(field), field) for field in fields}
        if values["gross_cents"] != total:
            raise BlockValidationError("settlement gross_cents does not reconcile with total_cents.")
        if values["gross_cents"] != sum(values[f] for f in ("net_cents", "pending_cents", "deductions_cents")):
            raise BlockValidationError("settlement split does not reconcile with gross_cents.")
        if bar_sum != total:
            raise BlockValidationError("chart items do not reconcile with gross_cents.")
    if not isinstance(payload.get("footer", {}), dict):
        raise BlockValidationError("chart footer must be an object.")
    _reconcile(payload, expected)


def _reconcile(payload: Mapping[str, Any], expected: Mapping[str, Any] | None) -> None:
    """Money fields must match the originating tool result exactly, or the turn is refused."""
    if not expected:
        return
    for field, wanted in expected.items():
        actual = payload.get(field)
        if isinstance(wanted, int) and not isinstance(wanted, bool):
            actual = _as_int(actual, field)
        if actual != wanted:
            raise BlockValidationError(f"Block field {field} does not reconcile with the tool result.")


def _validate_table(payload: dict[str, Any], expected: Mapping[str, Any] | None) -> None:
    _as_text(payload.get("title"), "table title", required=True)
    columns = payload.get("columns")
    rows = payload.get("rows")
    if not isinstance(columns, list) or not 1 <= len(columns) <= MAX_COLUMNS:
        raise BlockValidationError("table columns must contain 1-30 definitions.")
    if not isinstance(rows, list) or len(rows) > MAX_ROWS:
        raise BlockValidationError("table rows must be a list of at most 100 rows.")
    keys = set()
    for column in columns:
        if not isinstance(column, dict):
            raise BlockValidationError("table column must be an object.")
        key = _as_text(column.get("key"), "column key", required=True, limit=MAX_ID_CHARS)
        if key in keys:
            raise BlockValidationError(f"Duplicate table column: {key}.")
        keys.add(key)
        _as_text(column.get("label"), "column label", required=True)
        if column.get("align") not in {"left", "right", "center"}:
            raise BlockValidationError("column align must be left, right or center.")
        if column.get("kind") not in {"money", "text", "date"}:
            raise BlockValidationError("column kind must be money, text or date.")
    for row in rows:
        if not isinstance(row, dict) or not keys.issubset(row):
            raise BlockValidationError("table row is missing a declared column.")
        for key in keys:
            if not isinstance(row[key], (str, int, float)) or isinstance(row[key], bool):
                raise BlockValidationError(f"table cell {key} must be a scalar.")
    if payload.get("total") is not None and not isinstance(payload["total"], dict):
        raise BlockValidationError("table total must be an object.")
    _reconcile(payload, expected)


def _validate_kpi(payload: dict[str, Any], expected: Mapping[str, Any] | None) -> None:
    items = payload.get("items")
    if not isinstance(items, list) or not 1 <= len(items) <= MAX_ITEMS:
        raise BlockValidationError("kpi items must contain 1-40 entries.")
    for item in items:
        if not isinstance(item, dict):
            raise BlockValidationError("kpi item must be an object.")
        _as_text(item.get("label"), "kpi label", required=True)
        _as_text(item.get("value"), "kpi value", required=True)
        if item.get("kind") not in {"money", "text", "date"}:
            raise BlockValidationError("kpi kind must be money, text or date.")
    _reconcile(payload, expected)


def _validate_receipt(payload: dict[str, Any], expected: Mapping[str, Any] | None) -> None:
    _as_int(payload.get("cost_cents"), "receipt cost_cents")
    _as_int(payload.get("elapsed_ms"), "receipt elapsed_ms")
    tools = payload.get("tools")
    if not isinstance(tools, list) or any(not isinstance(t, str) for t in tools):
        raise BlockValidationError("receipt tools must be a list of strings.")
    _reconcile(payload, expected)


def _validate_approval(payload: dict[str, Any], expected: Mapping[str, Any] | None) -> None:
    # A block is a *view* of a frozen draft. Execution fields never enter a block, so rendering
    # one can never widen permissions or call an approval endpoint.
    forbidden = {"params", "customer_id", "conversation_id", "approve", "execute", "endpoint", "actions"}
    found = forbidden.intersection(payload)
    if found:
        raise BlockValidationError(f"approval block carries authority fields: {sorted(found)}.")
    _as_text(payload.get("approval_id"), "approval id", required=True, limit=MAX_ID_CHARS)
    _as_text(payload.get("title"), "approval title", required=True)
    _as_text(payload.get("summary"), "approval summary", required=True)
    _as_int(payload.get("cost_cents"), "approval cost_cents")
    if payload.get("state") not in {"open", "failed", "executing", "consumed", "rejected", "superseded"}:
        raise BlockValidationError("approval state is not a known draft state.")
    _reconcile(payload, expected)


def _validate_suggestions(payload: dict[str, Any], expected: Mapping[str, Any] | None) -> None:
    # Buttons that put a canonical phrase in the collector's next message: text only, never
    # an endpoint or an approval, so a click is exactly as safe as typing the phrase.
    forbidden = {"approval_id", "endpoint", "execute", "approve", "params", "actions", "url", "href"}
    items = payload.get("items")
    if not isinstance(items, list) or not 1 <= len(items) <= MAX_SUGGESTIONS:
        raise BlockValidationError(f"suggestions must contain 1-{MAX_SUGGESTIONS} items.")
    for item in items:
        if not isinstance(item, dict) or set(item) - {"label", "message"} or forbidden.intersection(item):
            raise BlockValidationError("a suggestion is exactly {label, message}.")
        _as_text(item.get("label"), "suggestion label", required=True, limit=60)
        _as_text(item.get("message"), "suggestion message", required=True, limit=300)
    _reconcile(payload, expected)


_VALIDATORS = {
    "chart": _validate_chart,
    "table": _validate_table,
    "kpi": _validate_kpi,
    "receipt": _validate_receipt,
    "approval": _validate_approval,
    "suggestions": _validate_suggestions,
}


def validate_blocks(document: Any, *, expected: Mapping[str, Mapping[str, Any]] | None = None) -> dict[str, Any]:
    """Validate a candidate document. Unknown versions are kept and flagged; everything else refuses.

    ``expected`` maps a block id to tool-grounded numeric fields. A mismatch is a hard failure:
    no money field is silently dropped, replaced or rounded away.
    """
    if not isinstance(document, dict) or document.get("schema") != BLOCK_SCHEMA:
        raise BlockValidationError(f"Block document must declare schema {BLOCK_SCHEMA!r}.")
    blocks = document.get("blocks")
    if not isinstance(blocks, list) or len(blocks) > MAX_BLOCKS:
        raise BlockValidationError(f"A turn may contain at most {MAX_BLOCKS} blocks.")
    seen: set[str] = set()
    total_chars = 0
    for block in blocks:
        if not isinstance(block, dict):
            raise BlockValidationError("Block must be an object.")
        block_id = _as_text(block.get("id"), "block id", required=True, limit=MAX_ID_CHARS)
        if block_id in seen:
            raise BlockValidationError(f"Duplicate block id: {block_id}.")
        seen.add(block_id)
        kind = block.get("type")
        if kind not in BLOCK_VERSIONS:
            raise BlockValidationError(f"Unknown block type: {kind!r}.")
        version = block.get("version")
        if isinstance(version, bool) or not isinstance(version, int) or version < 1:
            raise BlockValidationError("block version must be a positive integer.")
        payload = block.get("payload")
        if not isinstance(payload, dict):
            raise BlockValidationError("block payload must be an object.")
        size = _payload_chars(payload)
        if size > MAX_PAYLOAD_CHARS:
            raise BlockValidationError(f"Block {block_id} payload is oversized ({size} chars).")
        total_chars += size
        if kind == "text":
            _as_text(payload.get("text"), "text", required=True)
        else:
            _VALIDATORS[kind](payload, (expected or {}).get(block_id))
        flags = list(block.get("flags") or [])
        if version != BLOCK_VERSIONS[kind] and "unknown_version" not in flags:
            flags.append("unknown_version")
        block["flags"] = flags
    if total_chars > MAX_DOC_CHARS:
        raise BlockValidationError("Turn block payloads are oversized.")
    return document


def build_turn_blocks(
    *,
    answer: str,
    charts: Sequence[Mapping[str, Any]] | None = None,
    tables: Sequence[Mapping[str, Any]] | None = None,
    actions: Sequence[Mapping[str, Any]] | None = None,
    draft: Mapping[str, Any] | None = None,
    model_cost_cents: int = 0,
    elapsed_ms: int = 0,
    suggestions: Sequence[Mapping[str, str]] | None = None,
) -> dict[str, Any]:
    """Build and validate the one block document for an assistant turn.

    The prose goes through `sanitize_prose` first (escaped tags, bounded length), so a legitimate answer
    always fits; the validation that follows is the same strict contract the tests pin."""
    blocks: list[dict[str, Any]] = [
        {"id": "text-1", "type": "text", "version": 1, "payload": {"text": sanitize_prose(answer)}}
    ]
    expected: dict[str, Any] = {}
    used: set[str] = {"text-1"}
    for spec in charts or []:
        block_id = str(spec.get("id") or f"chart-{len(blocks)}")
        if block_id in used:
            block_id = f"{block_id}-{len(blocks)}"
        used.add(block_id)
        blocks.append({"id": block_id, "type": "chart", "version": 1, "payload": chart_payload(spec)})
        expected[block_id] = chart_expected(spec)
    for index, table in enumerate(tables or [], start=1):
        blocks.append({"id": f"table-{index}", "type": "table", "version": 1, "payload": dict(table)})
    if draft is not None:
        blocks.append(
            {
                "id": "approval-1",
                "type": "approval",
                "version": 1,
                "payload": {
                    "approval_id": str(draft.get("approval_id") or ""),
                    "title": str(draft.get("title") or ""),
                    "summary": str(draft.get("summary") or ""),
                    "cost_cents": int(draft.get("cost_cents") or 0),
                    "state": str(draft.get("state") or "open"),
                    "requires_typed_confirmation": bool(draft.get("requires_typed_confirmation")),
                },
            }
        )
    if suggestions:
        items = [{"label": str(i.get("label") or ""), "message": str(i.get("message") or "")} for i in suggestions]
        blocks.append(
            {"id": "suggestions-1", "type": "suggestions", "version": 1, "payload": {"items": items[:MAX_SUGGESTIONS]}}
        )
    blocks.append(
        {
            "id": "receipt-1",
            "type": "receipt",
            "version": 1,
            "payload": {
                "cost_cents": _as_int(model_cost_cents, "model_cost_cents"),
                "elapsed_ms": _as_int(elapsed_ms, "elapsed_ms"),
                "tools": sorted(
                    {str(a.get("tool") or "") for a in actions or [] if a.get("tool") not in _INTERNAL_TOOLS}
                ),
            },
        }
    )
    return validate_blocks({"schema": BLOCK_SCHEMA, "blocks": blocks}, expected=expected)


def stored_actions(row: Mapping[str, Any]) -> list[dict[str, Any]]:
    """Parse an assistant turn's stored actions (legacy or current) without changing them."""
    try:
        data = json.loads(row.get("actions_json") or "[]")
    except (json.JSONDecodeError, TypeError):
        return []
    return [a for a in data if isinstance(a, dict)]


def project_turn_blocks(row: Mapping[str, Any]) -> dict[str, Any]:
    """Project a stored turn into ``blocks/1``. Stored v1 blocks are returned byte-for-byte."""
    raw = row.get("blocks_json")
    if raw:
        try:
            document = json.loads(raw)
            if isinstance(document, dict) and document.get("schema") == BLOCK_SCHEMA:
                return document
        except (json.JSONDecodeError, TypeError):
            pass  # a corrupt derived column must never make an old transcript unreadable
    actions = stored_actions(row)
    draft = next((a.get("pending_approval") for a in actions if a.get("tool") == "pending_approval"), None)
    charts = next((a.get("charts") or [] for a in actions if a.get("tool") == "chart_snapshot"), [])
    return build_turn_blocks(
        answer=str(row.get("content") or ""),
        charts=[c for c in charts if isinstance(c, dict)],
        draft=draft if isinstance(draft, dict) else None,
        model_cost_cents=int(row.get("model_cost_cents") or 0),
        elapsed_ms=int(row.get("elapsed_ms") or 0),
        actions=actions,
    )


def with_blocks(row: Mapping[str, Any]) -> dict[str, Any]:
    """A read-model copy of a transcript row with the versioned projection attached."""
    result = dict(row)
    document = project_turn_blocks(row)
    result["schema"] = document["schema"]
    result["blocks"] = document["blocks"]
    return result


def chart_specs_from_blocks(document: Mapping[str, Any]) -> list[dict[str, Any]]:
    """Compatibility projection: ``charts`` is derived from blocks, never a second source."""
    specs = []
    for block in document.get("blocks", []):
        if block.get("type") != "chart":
            continue
        p = block.get("payload") or {}
        spec = {
            "id": block["id"],
            "type": p.get("kind"),
            "title": p.get("title"),
            "currency": p.get("currency"),
            "total_cents": p.get("total_cents"),
            "items": p.get("items") or [],
            "footer_label": (p.get("footer") or {}).get("label"),
            "footer_value": (p.get("footer") or {}).get("value"),
        }
        if p.get("kind") == "settlement_split":
            spec.update(
                {
                    field: p.get(field)
                    for field in (
                        "gross_cents",
                        "net_cents",
                        "pending_cents",
                        "deductions_cents",
                        "refunds_cents",
                        "chargebacks_cents",
                        "efficiency_pct",
                    )
                    if field in p
                }
            )
        specs.append(spec)
    return specs


def fallback_turn_blocks(
    *,
    answer: str,
    draft: Mapping[str, Any] | None = None,
    model_cost_cents: int = 0,
    elapsed_ms: int = 0,
) -> dict[str, Any]:
    """The safe document when a full one does not validate (ARCH-31): the prose (sanitised, bounded), the
    draft card when it validates, and the receipt. Used after side effects, so a turn that already acted
    is always stored and answered, never refused with a 4xx."""
    for card in ((draft,) if draft is not None else ()) + (None,):
        try:
            return build_turn_blocks(
                answer=answer, draft=card, model_cost_cents=model_cost_cents, elapsed_ms=elapsed_ms
            )
        except BlockValidationError:
            continue
    # Last resort, and it cannot fail: no validation, every `<` shown as `‹`, numbers coerced (ARCH-37).
    return last_resort_turn_blocks(answer=answer, model_cost_cents=model_cost_cents, elapsed_ms=elapsed_ms)


def _safe_count(value: Any) -> int:
    try:
        return max(0, int(value or 0))
    except (TypeError, ValueError, OverflowError):
        return 0


def last_resort_turn_blocks(*, answer: Any, model_cost_cents: Any = 0, elapsed_ms: Any = 0) -> dict[str, Any]:
    """A `blocks/1` document built without any check that could raise: text with no `<` and no control
    characters, bounded, plus the receipt. Valid by construction (the property tests prove it)."""
    try:
        text = sanitize_prose(answer)
    except Exception:  # noqa: BLE001 - the last resort must never raise
        text = "(no answer text)"
    text = _CONTROL.sub("", text.replace("<", "‹"))[:MAX_TEXT_CHARS] or "(no answer text)"
    return {
        "schema": BLOCK_SCHEMA,
        "blocks": [
            {"id": "text-1", "type": "text", "version": 1, "payload": {"text": text}},
            {
                "id": "receipt-1",
                "type": "receipt",
                "version": 1,
                "payload": {
                    "cost_cents": _safe_count(model_cost_cents),
                    "elapsed_ms": _safe_count(elapsed_ms),
                    "tools": [],
                },
            },
        ],
    }
