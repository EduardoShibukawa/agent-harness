#!/usr/bin/env python3
"""Deterministic browser smoke + UX verification engine for the collector UI.

Local mode (the default, `make ui-smoke` or `python harness/scripts/ui_smoke.py`):
    Runs its own local simulator on a dedicated port, seeds one conversation that exercises
    every block renderer, then checks the served app in Orca's embedded browser and stops
    its own server in `finally`.

Live mode (`--base-url https://preprod.example`):
    Targets an already-running deployment. It never runs `make run`, `make stop` or
    `seed_blocks()`; instead it sends a deterministic read question on a draft conversation
    so the real app renders chart/table/kpi/receipt blocks, then archives/searches it.

The engine measures all four required viewports (1440x900, 1280x800, 390x844, 375x812),
horizontal overflow / right-edge clipping, chrome height, fixed `#notice` overlap against
controls outside the toast itself, drawer vertical overflow, plus CSP / failed-fetch / runtime
error collectors. Every measured invariant is a hard gate in a normal run (a fixed toast over a
control, a drawer that overflows its viewport and any in-page error included); `--audit-only`
gathers the full structured baseline without failing.

Usage:
    python harness/scripts/ui_smoke.py [--base-url URL] [--feature NAME] [--screenshot-dir DIR]
                               [--audit-only] [--json-out FILE]
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.request
from pathlib import Path
from typing import Any, Callable, Iterable

ROOT = Path(__file__).resolve().parents[2]
ORCA = os.environ.get("ORCA_CLI_COMMAND") or shutil.which("orca") or "orca"
DEFAULT_PORT = int(os.environ.get("UI_SMOKE_PORT", "8198"))
CUSTOMER = "cus_iufrdrca"  # Brindlecove Dental: non-churned, valid email, 0 manual touches
# A fresh id each run keeps history assertions deterministic across persistent OLTP state.
SEEDED_CONVERSATION = f"smoke_ui_blocks_{int(time.time())}"
TOKEN = "ui-smoke"
LOG_FILE = ROOT / ".server.log"
DIAGNOSTICS_DIR = ROOT / ".storage" / "verify-diagnostics"

# All four required viewports (UX-26 was reported at 390 x 844 and 375 x 812).
DESKTOP_VIEWPORTS = ((1440, 900), (1280, 800))
MOBILE_VIEWPORTS = ((390, 844), (375, 812))
ALL_VIEWPORTS = [(w, h, False) for w, h in DESKTOP_VIEWPORTS] + [(w, h, True) for w, h in MOBILE_VIEWPORTS]

FEATURES = (
    "all",
    "overview",
    "tabs",
    "blocks",
    "approval",
    "draft-it",
    "chips",
    "invoice-chat",
    "history",
    "system",
    "console",
)
# `--feature` is a closed set: "all" plus every isolatable scenario, each exactly once.
FEATURE_CHOICES = tuple(dict.fromkeys((*FEATURES, "all")))

BASE = f"http://127.0.0.1:{DEFAULT_PORT}"
LIVE = False
AUDIT_ONLY = False
# Which collector UI the smoke verifies: "legacy" (src/copilot/ui) or "web" (web/dist). The smoke always
# forces its choice: local runs start the simulator with `UI_IMPL=<ui>` (default `legacy` is a smoke
# decision — the server's own default is now `web`); live runs first visit `/ui/switch?to=<ui>` for the
# `qb_ui` cookie, since a deployment's UI_IMPL is unknown from the outside.
UI_IMPL = "legacy"
SCREENSHOT_DIR: Path | None = None
LIVE_CONVERSATION_ID: str | None = None
LIVE_QUESTION = "Show the balance and aging breakdown."

# Content-parity probes (ADD only): visible text a collector needs to act on an account. The Overview
# tab is the shared surface — legacy renders all of it, while a web KPI-only stub drops it. The account
# header on that same tab carries the "Ask Copilot" entry into the copilot. Assertions are on rendered
# text (never source text or a DOM hook), so they read the same on legacy and on a correct web UI.
OVERVIEW_PARITY_TEXT = (
    "Net settled · 30d",  # web stub says only "Net settled" — the 30-day figure is the discriminator
    "Needs attention",
    "Recommended step",
    "Aging breakdown",
    "Recent activity",
    "Quick actions",
)
COPILOT_ENTRY_TEXT = "Ask Copilot"

MEASUREMENTS: list[dict[str, Any]] = []
FINDINGS: list[dict[str, str]] = []
SCREENSHOTS: list[str] = []
CONSOLE_ERRORS: list[dict[str, Any]] = []


class SmokeFailure(AssertionError):
    pass


def check(condition: bool, message: str) -> None:
    if not condition:
        raise SmokeFailure(message)


def add_finding(label: str, viewport: str, kind: str, detail: str, severity: str = "P2") -> None:
    FINDINGS.append({"page": label, "viewport": viewport, "kind": kind, "detail": detail, "severity": severity})


def switch_url(ui_impl: str, live: bool) -> str | None:
    """The safe switch a live run must visit before any scenario (it sets the `qb_ui` cookie for `ui_impl`).

    Local mode never needs it: the simulator is started with `UI_IMPL=<ui_impl>`, so the root route already
    serves the chosen UI — including `--ui legacy`, which forces the legacy workspace explicitly. Live
    deployments serve their own default (now `web`), so even `--ui legacy` must set the cookie first.
    Returns the same-origin path to navigate, or `None`.
    """
    if live:
        return f"/ui/switch?to={ui_impl}"
    return None


def ensure_web_build() -> None:
    """Local `--ui web` needs `web/dist`; build it once if missing (never rebuilt mid-smoke)."""
    index = ROOT / "web" / "dist" / "index.html"
    if index.is_file():
        return
    print("ui-smoke: web/dist missing; running `make web-build` first", file=sys.stderr)
    subprocess.run(["make", "web-build"], cwd=ROOT, check=True)


def orca(*args: str) -> dict[str, Any]:
    proc = subprocess.run([ORCA, *args, "--json"], cwd=ROOT, capture_output=True, text=True, timeout=120)
    try:
        payload = json.loads(proc.stdout)
    except json.JSONDecodeError as exc:
        raise SmokeFailure(
            f"orca {' '.join(args)}: bad JSON ({proc.returncode}): {proc.stdout[:400]} {proc.stderr[:400]}"
        ) from exc
    if not payload.get("ok", False):
        raise SmokeFailure(f"orca {' '.join(args)} failed: {payload.get('error')}")
    return payload.get("result", {})


def js(page: str, expression: str) -> Any:
    result = orca("eval", "--page", page, "--expression", expression)
    value = result.get("result") if isinstance(result, dict) and "result" in result else result
    if isinstance(value, str):
        try:
            return json.loads(value)
        except json.JSONDecodeError:
            return value  # a plain string expression is returned verbatim
    return value


def refs(page: str) -> dict[str, dict[str, str]]:
    return orca("snapshot", "--page", page, "--interactive").get("refs", {})


def ref_where(page: str, predicate: Callable[[str, dict[str, str]], bool], what: str) -> str:
    found = [key for key, value in refs(page).items() if predicate(key, value)]
    check(bool(found), f"No {what} in the snapshot")
    return found[0]


def screenshot(page: str, label: str, directory: Path | None = None) -> str | None:
    """`orca screenshot --page <id> --format png --json` then copy its path to <dir>/<label>.png."""
    if directory is None:
        return None
    result = orca("screenshot", "--page", page, "--format", "png")
    source = result.get("path")
    if not source or not Path(source).exists():
        add_finding(label, "screenshot", "missing-screenshot", f"orca returned no readable path: {result}", "P2")
        return None
    directory.mkdir(parents=True, exist_ok=True)
    target = directory / f"{label}.png"
    shutil.copy2(source, target)
    SCREENSHOTS.append(str(target))
    return str(target)


def set_viewport(page: str, width: int, height: int, mobile: bool) -> None:
    args = ["viewport", "--page", page, "--width", str(width), "--height", str(height), "--scale", "1"]
    if mobile:
        args.append("--mobile")  # NO --mobile on desktop viewports
    orca(*args)


_COLLECTORS_JS = """(() => {
  if (window.__smokeErrors) return true;
  window.__smokeErrors = [];
  const add = entry => window.__smokeErrors.push(entry);
  document.addEventListener('securitypolicyviolation', event => add({
    kind: 'csp', detail: `${event.violatedDirective || ''} ${event.blockedURI || ''}`.trim()
  }));
  window.addEventListener('error', event => add({kind: 'error', detail: String(event.message || event.type)}));
  window.addEventListener('unhandledrejection', event => add({kind: 'rejection', detail: String(event.reason)}));
  const realFetch = window.fetch;
  if (realFetch) {
    window.fetch = (...args) => realFetch(...args).then(response => {
      if (response.status >= 500) add({kind: 'fetch', detail: `${args[0]?.url || args[0]} -> ${response.status}`});
      return response;
    }, error => { add({kind: 'fetch', detail: String(error)}); throw error; });
  }
  return true;
})()"""

# Visible elements whose right edge passes the viewport, outside any scroll/clip container that itself fits
# (a horizontally scrolling tab strip or table is fine; a card wider than the screen is not, UX-26).
_CLIPPED_JS = """[...document.querySelectorAll('body *')].filter(e => {
  if (e.closest('.sr-only')) return false;
  const r = e.getBoundingClientRect();
  if (!r.width || r.right <= innerWidth + 0.5) return false;
  for (let p = e.parentElement; p && p !== document.body; p = p.parentElement) {
    const ox = getComputedStyle(p).overflowX;
    if (ox !== 'visible' && p.getBoundingClientRect().right <= innerWidth + 0.5) return false;
  }
  return true;
}).slice(0, 5).map(e => e.tagName + '.' + String(e.className || '').slice(0, 40))"""

_METRICS_JS = (
    """({
  width: innerWidth,
  documentWidth: document.documentElement.scrollWidth,
  clipped: %s,
  chrome: (document.querySelector('#topbar')?.getBoundingClientRect().height || 0) +
          (document.querySelector('#tabs')?.getBoundingClientRect().height || 0),
  chromeVisible: Boolean(document.querySelector('#topbar')),
  notice: (() => {
    const notice = document.querySelector('#notice');
    if (!notice || !notice.textContent.trim() || getComputedStyle(notice).display === 'none') return null;
    if (getComputedStyle(notice).position !== 'fixed') return null;
    const box = notice.getBoundingClientRect();
    const overlaps = [...document.querySelectorAll('.composer button, button')].filter(b => {
      if (b.closest('#notice')) return false;
      const r = b.getBoundingClientRect();
      if (!r.width || !r.height) return false;
      return !(r.right <= box.left || r.left >= box.right || r.bottom <= box.top || r.top >= box.bottom);
    }).map(b => (b.textContent || '').trim().slice(0, 40));
    return {text: notice.textContent.trim().slice(0, 120), overlaps: overlaps.slice(0, 5)};
  })(),
  drawerOverflow: (() => {
    const drawer = document.querySelector('dialog[open].drawer, [role=dialog][data-state=open].drawer');
    if (!drawer) return null;
    return {sel: drawer.className, scrollHeight: drawer.scrollHeight, clientHeight: drawer.clientHeight,
      overflow: drawer.scrollHeight > drawer.clientHeight};
  })(),
  inPageErrors: Array.isArray(window.__smokeErrors) ? window.__smokeErrors.slice(0, 20) : [],
  h1: document.querySelectorAll('h1').length
})"""
    % _CLIPPED_JS
)


def measure(page: str, label: str, width: int, height: int, mobile: bool, hard: bool) -> dict[str, Any]:
    """Measure one viewport and either hard-check the core invariants or record findings only."""
    viewport = f"{width}x{height}"
    try:
        set_viewport(page, width, height, mobile)  # a navigation resets the viewport
    except (SmokeFailure, subprocess.SubprocessError) as exc:
        add_finding(label, viewport, "viewport", str(exc), "P2")
        if hard:
            raise
        return {}
    time.sleep(0.3)
    metrics = js(page, _METRICS_JS)
    record = {"page": label, "viewport": viewport, "mobile": mobile, "metrics": metrics}
    MEASUREMENTS.append(record)

    problems: list[tuple[str, str, str]] = []
    if metrics["width"] != width:
        problems.append(("viewport-width", f"innerWidth {metrics['width']} != {width}", "P1"))
    if metrics["documentWidth"] > width:
        problems.append(("horizontal-overflow", f"scrollWidth {metrics['documentWidth']} > {width}", "P1"))
    if metrics["clipped"]:
        problems.append(("right-edge-clipping", f"elements cut at the right edge: {metrics['clipped']}", "P1"))
    if metrics["chromeVisible"] and metrics["chrome"] > 120:
        problems.append(("chrome-height", f"chrome {metrics['chrome']} px > 120 px", "P1"))
    if metrics["notice"] and metrics["notice"]["overlaps"]:
        problems.append(("notice-overlap", f"fixed #notice overlaps buttons: {metrics['notice']['overlaps']}", "P1"))
    if metrics["drawerOverflow"] and metrics["drawerOverflow"]["overflow"]:
        problems.append(
            (
                "drawer-overflow",
                f"dialog.drawer.{metrics['drawerOverflow']['sel'] or '(none)'} scrollHeight "
                f"{metrics['drawerOverflow']['scrollHeight']} > clientHeight {metrics['drawerOverflow']['clientHeight']}",
                "P2",
            )
        )
    for entry in metrics["inPageErrors"]:
        problems.append(("in-page-error", json.dumps(entry, ensure_ascii=False), "P1"))

    for kind, detail, severity in problems:
        add_finding(label, viewport, kind, detail, severity)
    if hard:
        # Act 3 promoted every measured UX invariant to a hard gate: a fixed toast that covers a
        # control, a drawer that overflows its viewport, or any in-page error now fails the run.
        core = [
            problem
            for problem in problems
            if problem[0]
            in {
                "viewport-width",
                "horizontal-overflow",
                "right-edge-clipping",
                "chrome-height",
                "notice-overlap",
                "drawer-overflow",
                "in-page-error",
            }
        ]
        if core:
            raise SmokeFailure(f"{label}@{viewport}: {core[0][1]}")
    return record


def audit_viewports(
    page: str, label: str, hard: bool, capture: bool = False, capture_desktop_only: bool = False
) -> None:
    for width, height, mobile in ALL_VIEWPORTS:
        measure(page, label, width, height, mobile, hard=hard and not AUDIT_ONLY)
        if capture and SCREENSHOT_DIR is not None and (not capture_desktop_only or width == 1440):
            screenshot(page, f"{label}-{width}x{height}", SCREENSHOT_DIR)


def install_collectors(page: str) -> None:
    try:
        js(page, _COLLECTORS_JS)
    except (SmokeFailure, subprocess.SubprocessError) as exc:
        add_finding("collectors", "page", "collector-install", str(exc), "P2")


def navigate(page: str, url: str) -> None:
    result = orca("goto", "--page", page, "--url", BASE + url)
    check(result.get("url", "").startswith(BASE), f"goto failed for {url}: {result}")
    install_collectors(page)


def send_message(page: str, text: str) -> None:
    navigate(page, f"/c/{CUSTOMER}/chat/new?draft=1")
    orca("wait", "--page", page, "--selector", "textarea")
    box = ref_where(page, lambda _key, value: value.get("name") == "Message Copilot", "message textbox")
    orca("fill", "--page", page, "--element", f"@{box}", "--value", text)
    # Submit by clicking the button by its ref, not `keypress Enter`: a synthetic keypress is not
    # reliably delivered to the focused textarea after earlier scenarios re-render the composer,
    # which left the message un-sent and made downstream waits for the answer time out.
    send = ref_where(page, lambda _key, value: value.get("name") == "Send message", "Send message button")
    orca("click", "--page", page, "--element", f"@{send}")


def conversation_id_from_url(page: str) -> str | None:
    match = re.search(r"/chat/(conv_[A-Za-z0-9]+)", js(page, "location.href") or "")
    return match.group(1) if match else None


def seed_blocks() -> None:
    """Local mode only: one assistant turn carrying text/table/kpi/chart/receipt blocks, via the internal API."""
    blocks = {
        "schema": "blocks/1",
        "blocks": [
            {"id": "t", "type": "text", "version": 1, "payload": {"text": "Smoke answer with **bold** text."}},
            {
                "id": "tb",
                "type": "table",
                "version": 1,
                "payload": {
                    "title": "Open invoices",
                    "columns": [
                        {"key": "n", "label": "Invoice", "kind": "text"},
                        {"key": "amt", "label": "Amount", "kind": "money"},
                    ],
                    "rows": [{"n": "QL-01702", "amt": 100, "amt_label": "$1.00 USD"}],
                },
            },
            {
                "id": "k",
                "type": "kpi",
                "version": 1,
                "payload": {"items": [{"label": "Outstanding", "value": "$1.00 USD"}]},
            },
            {
                "id": "c",
                "type": "chart",
                "version": 1,
                "payload": {
                    "kind": "horizontal_bars",
                    "title": "Aging",
                    "currency": "USD",
                    "total_cents": 100,
                    "total_label": "$1.00 USD",
                    "summary": "Aging summary",
                    "items": [
                        {
                            "label": "Current",
                            "value_cents": 100,
                            "value_label": "$1.00 USD",
                            "pct": 100,
                            "tone": "emerald",
                        }
                    ],
                },
            },
            {"id": "r", "type": "receipt", "version": 1, "payload": {"cost_cents": 0, "elapsed_ms": 0}},
        ],
    }
    # No HTTP route writes a turn (ARCH-10: only the agent does, in-process), so the smoke seeds the running
    # server's own copilot.db directly, through the store, the same way the agent appends a turn.
    sys.path.insert(0, str(ROOT))
    from src.config import settings  # noqa: PLC0415 - the checkout's config, as `make run` uses it
    from src.copilot.store import CopilotStore  # noqa: PLC0415

    store = CopilotStore(settings)
    store.append_turn(
        customer_id=CUSTOMER,
        conversation_id=SEEDED_CONVERSATION,
        role="assistant",
        content=f"Smoke answer {SEEDED_CONVERSATION}",
        blocks=blocks,
    )


def expected_settled_net_label() -> str:
    """The server-computed 'Net settled · 30d' figure for the fixture, rendered exactly as the UI does.

    Figures come only from computed data (the open customer-detail API), never a literal in this script;
    `fmt_money` is the one money formatter. Local and live runs both read the same open endpoint.
    """
    if str(ROOT) not in sys.path:
        sys.path.insert(0, str(ROOT))
    from common.money import fmt_money  # noqa: PLC0415 - shared leaf, as the app uses it

    with urllib.request.urlopen(f"{BASE}/api/customers/{CUSTOMER}", timeout=10) as response:
        detail = json.load(response)
    customer = detail["customer"]
    return fmt_money(customer["settled_net_last_30_days_cents"], customer["currency"])


def missing_visible_text(text: str, expected: Iterable[str]) -> list[str]:
    """Pure helper: which expected labels are absent from the page's normalized visible text.

    Collapsing whitespace lets a wrapped label still match, and case is ignored because CSS
    `text-transform` changes presentation only (legacy shows "NET SETTLED · 30D", web "Net settled").
    The assertion is on rendered text, never on source text or a DOM hook, so it holds for legacy and
    for a correct web implementation alike.
    """
    normalized = re.sub(r"\s+", " ", text or "").strip().casefold()
    return [item for item in expected if re.sub(r"\s+", " ", item).strip().casefold() not in normalized]


def report_content_parity(page: str, label: str, expected: Iterable[str]) -> list[str]:
    """Read the page's visible text, record a P1 finding per missing label, and return the missing ones."""
    text = js(page, "(() => (document.body.innerText || ''))()")
    missing = missing_visible_text(text, expected)
    for item in missing:
        add_finding(label, "content-parity", "content-parity", f"missing visible text: {item!r}", "P1")
    return missing


def check_overview_content_parity(page: str) -> None:
    """Overview must render the same decision content on web as on legacy (content-parity probes).

    Every missing item is recorded as a P1 finding first so one pass reports all regressions, then a
    single hard check fails the run so the regression cannot recur silently. In `--audit-only` the
    harness catches this SmokeFailure and records it as a non-blocking finding instead.
    """
    expected = list(OVERVIEW_PARITY_TEXT)
    try:
        expected.append(expected_settled_net_label())
    except (OSError, ValueError, KeyError, TypeError) as exc:
        # A transient read failure should not fail the run, but is still recorded; the "Net settled ·
        # 30d" label (kept above) remains a hard discriminator even without the derived figure.
        add_finding("content-parity", "overview", "figure-unavailable", str(exc), "P2")
    expected.append(COPILOT_ENTRY_TEXT)
    missing = report_content_parity(page, "content-parity", expected)
    check(not missing, f"overview content parity — missing visible text: {missing}")


def scenario_overview(page: str) -> None:
    navigate(page, f"/c/{CUSTOMER}/overview")
    orca("wait", "--page", page, "--text", "Overview")
    data = js(
        page,
        """({
      h1: document.querySelectorAll('h1').length,
      kpis: document.querySelectorAll('.kpis .kpi').length,
      name: document.querySelector('h1')?.textContent
    })""",
    )
    check(data["h1"] == 1, f"overview: expected one h1, got {data['h1']}")
    check(data["kpis"] >= 3, f"overview: KPI panel missing ({data['kpis']} KPIs)")
    check("Brindlecove" in (data["name"] or ""), f"overview: wrong account {data['name']}")
    audit_viewports(page, "overview", hard=True, capture=True)
    # Content parity runs after the viewport audit so a regression here never removes the existing
    # measurement baseline (in normal or audit-only mode).
    check_overview_content_parity(page)


def scenario_blocks(page: str) -> None:
    global LIVE_CONVERSATION_ID
    if LIVE:
        send_message(page, LIVE_QUESTION)
        orca("wait", "--page", page, "--selector", "[data-block-type]")
        LIVE_CONVERSATION_ID = conversation_id_from_url(page)
        check(
            bool(LIVE_CONVERSATION_ID), f"live conversation was not assigned by the server: {js(page, 'location.href')}"
        )
    else:
        navigate(page, f"/c/{CUSTOMER}/chat/{SEEDED_CONVERSATION}")
        orca("wait", "--page", page, "--selector", '[data-block-type="chart"]')
    data = js(
        page,
        """({
      types: [...document.querySelectorAll('[data-block-type]')].map(n => n.dataset.blockType),
      text: document.querySelector('.transcript .markdown')?.textContent || '',
      live: document.querySelector('.transcript')?.getAttribute('aria-live'),
      role: document.querySelector('.transcript')?.getAttribute('role'),
      h1: document.querySelectorAll('h1').length
    })""",
    )
    if LIVE:
        check(
            any(kind in data["types"] for kind in ("chart", "table", "kpi", "receipt")),
            f"live conversation: no data block rendered in {data['types']}",
        )
    else:
        for kind in ("chart", "table", "kpi", "receipt"):
            check(kind in data["types"], f"conversation: missing {kind} block in {data['types']}")
        check("Smoke answer" in data["text"], f"conversation: text block missing: {data['text']!r}")
    check(data["live"] == "polite" and data["role"] == "log", f"transcript a11y: {data}")
    check(data["h1"] == 1, f"conversation: expected one h1, got {data['h1']}")
    audit_viewports(page, "conversation", hard=True, capture=True)


def scenario_approval(page: str) -> None:
    send_message(page, "Send a reminder for the oldest overdue invoice")
    orca("wait", "--page", page, "--selector", "[data-approval-state]")
    data = js(
        page,
        """({
      state: document.querySelector('[data-approval-state]')?.dataset.approvalState,
      approve: [...document.querySelectorAll('button')].some(b => b.textContent.includes('Approve & execute')),
      reject: [...document.querySelectorAll('button')].some(b => b.textContent.trim() === 'Reject'),
      url: location.href
    })""",
    )
    check(data["state"] == "open", f"approval card state: {data['state']}")
    check(data["approve"] and data["reject"], f"approval actions missing: {data}")
    check("/chat/conv_" in data["url"], f"chat URL not assigned by the server: {data['url']}")
    audit_viewports(page, "chat-approval", hard=True, capture=True, capture_desktop_only=True)


def scenario_draft_it(page: str) -> None:
    """Round 11b (A4): a proposal is previewed with a "Draft it" button; the button sends the canonical request,
    which drafts it (approval card), and the previewed answer loses its button."""
    send_message(page, "Can we send them a reminder?")
    orca("wait", "--page", page, "--selector", "button[data-suggestion]")
    data = js(
        page,
        """({
      labels: [...document.querySelectorAll('button[data-suggestion]')].map(b => b.textContent.trim()),
      message: document.querySelector('button[data-suggestion]')?.dataset.suggestion || '',
      card: Boolean(document.querySelector('[data-approval-state]'))
    })""",
    )
    check(data["labels"] == ["Draft it"], f"preview buttons: {data}")
    check("QL-01702" in data["message"] and not data["card"], f"preview must not draft: {data}")
    audit_viewports(page, "preview-draft-it", hard=True, capture_desktop_only=True)
    button = ref_where(page, lambda _key, value: value.get("name") == "Draft it", "Draft it button")
    orca("click", "--page", page, "--element", f"@{button}")
    orca("wait", "--page", page, "--selector", "[data-approval-state]")
    after = js(
        page,
        """({
      state: document.querySelector('[data-approval-state]')?.dataset.approvalState,
      buttons: document.querySelectorAll('button[data-suggestion]').length
    })""",
    )
    check(after["state"] == "open" and after["buttons"] == 0, f"Draft it did not draft: {after}")
    # Reject the draft this automated run created: repeated smoke runs must not accumulate open drafts
    # (the approvals inbox now warns when two open drafts target the same invoice).
    reject = ref_where(page, lambda _key, value: (value.get("name") or "").strip() == "Reject", "Reject button")
    orca("click", "--page", page, "--element", f"@{reject}")
    orca("wait", "--page", page, "--fn", "!document.querySelector('[data-approval-state=\"open\"]')")


def scenario_chips(page: str) -> None:
    """A low-confidence turn asks "X or Y?" with two chips; a chip sends its canonical message. The phrase is one the
    committed model is unsure about (plan vs payment link); `tests/ui/test_ui_js.py` covers the rendering itself."""
    send_message(page, "Can we sort out the payment thing?")
    orca("wait", "--page", page, "--selector", "button[data-suggestion]")
    labels = js(page, "[...document.querySelectorAll('button[data-suggestion]')].map(b => b.textContent.trim())")
    check(labels == ["Payment plan", "Payment link"], f"clarify chips: {labels}")
    audit_viewports(page, "clarify-chips", hard=True, capture_desktop_only=True)
    chip = ref_where(page, lambda _key, value: value.get("name") == "Payment plan", "Payment plan chip")
    orca("click", "--page", page, "--element", f"@{chip}")
    orca("wait", "--page", page, "--text", "Draft it")
    labels = js(page, "[...document.querySelectorAll('button[data-suggestion]')].map(b => b.textContent.trim())")
    check(labels == ["Draft it"], f"the chip must preview the payment plan: {labels}")


def scenario_invoice_chat(page: str) -> None:
    """A conversation opened from an invoice keeps the focused invoice chip and its Clear control in the
    composer meta row at every required viewport (ARQ-003 focused conversation)."""
    navigate(page, f"/c/{CUSTOMER}/chat/new?draft=1&invoice=QL-01702")
    orca(
        "wait",
        "--page",
        page,
        "--fn",
        "(() => { const m = document.querySelector('[data-ui=\"composer-meta\"]');"
        " return Boolean(m) && m.textContent.includes('QL-01702')"
        " && Boolean(m.querySelector('a')); })()",
    )
    data = js(
        page,
        """({
      meta: document.querySelector('[data-ui="composer-meta"]')?.textContent || '',
      clear: [...document.querySelectorAll('[data-ui="composer-meta"] a')]
        .some(a => a.textContent.trim() === 'Clear'),
      h1: document.querySelectorAll('h1').length
    })""",
    )
    check("QL-01702" in data["meta"] and data["clear"], f"invoice chat context missing: {data}")
    check(data["h1"] == 1, f"invoice chat: expected one h1, got {data['h1']}")
    audit_viewports(page, "invoice-chat", hard=not AUDIT_ONLY, capture=True)


def ensure_live_conversation(page: str) -> None:
    """A live history run needs one real conversation; create it through the draft chat if none exists yet."""
    if not LIVE or LIVE_CONVERSATION_ID:
        return
    scenario_blocks(page)


def history_count(page: str) -> int | None:
    shown = js(page, "document.querySelector('main .history-status')?.textContent || ''")
    match = re.search(r"(\d+) conversations? shown", shown)
    return int(match.group(1)) if match else None


def wait_for_history_count(page: str, expected: int, timeout: float = 15.0) -> int | None:
    """Archive/search updates are async: poll the status line instead of asserting on one read."""
    deadline = time.monotonic() + timeout
    count = history_count(page)
    while count != expected and time.monotonic() < deadline:
        time.sleep(0.4)
        count = history_count(page)
    return count


def scenario_history(page: str) -> None:
    global LIVE_CONVERSATION_ID
    ensure_live_conversation(page)
    navigate(page, f"/conversations?customer={CUSTOMER}")
    # The sidebar repeats the history list with identical accessible names and is display:none below its
    # breakpoint; Orca resolves a ref by role + name to the first match, so in a narrow Orca pane (~881 px)
    # "Options for ..." landed on the hidden copy and the click was a no-op. Pin a desktop viewport after the
    # navigation (which resets it) so the scenario does not depend on the pane width.
    set_viewport(page, *DESKTOP_VIEWPORTS[1], False)
    orca("wait", "--page", page, "--text", "Conversation history")
    search = ref_where(page, lambda _key, value: value.get("name") == "Search conversations", "history search")
    term = LIVE_QUESTION if LIVE else SEEDED_CONVERSATION
    orca("fill", "--page", page, "--element", f"@{search}", "--value", term)
    deadline = time.monotonic() + 15.0
    count = history_count(page)
    while (count is None or count < 1) and time.monotonic() < deadline:
        time.sleep(0.4)
        count = history_count(page)
    check(count is not None and count >= 1, f"history search did not filter: {count}")
    if not LIVE:
        check(count == 1, f"history search did not isolate the seeded thread: {count}")

    options = ref_where(
        page,
        lambda _key, value: (
            value.get("name", "").startswith("Options for") and (not LIVE or term in value.get("name", ""))
        ),
        "conversation options",
    )
    before = history_count(page) or 1
    orca("click", "--page", page, "--element", f"@{options}")
    archive = ref_where(page, lambda _key, value: value.get("name") == "Archive", "archive button")
    orca("click", "--page", page, "--element", f"@{archive}")
    # The archived thread must leave the default list: exactly one fewer row (live runs may already
    # hold several conversations that match the same question text).
    expected = max(before - 1, 0)
    count = wait_for_history_count(page, expected)
    check(count == expected, f"archive did not hide the thread: {count} shown, expected {expected}")

    archived = ref_where(page, lambda _key, value: value.get("name") == "Include archived", "archived filter")
    orca("check", "--page", page, "--element", f"@{archived}")
    data = js(
        page,
        """({
      status: document.querySelector('main .history-status')?.textContent || '',
      labels: [...document.querySelectorAll('.chip')].filter(n => /Archived/.test(n.textContent)).length
    })""",
    )
    # The filter re-includes the thread just archived (plus any older archived threads).
    deadline = time.monotonic() + 15.0
    while time.monotonic() < deadline:
        count = re.search(r"(\d+) conversations? shown", data["status"])
        labels = js(page, "[...document.querySelectorAll('.chip')].filter(n => /Archived/.test(n.textContent)).length")
        if count is not None and int(count.group(1)) >= 1 and labels >= 1:
            break
        time.sleep(0.4)
        data = js(
            page,
            """({
          status: document.querySelector('main .history-status')?.textContent || '',
          labels: [...document.querySelectorAll('.chip')].filter(n => /Archived/.test(n.textContent)).length
        })""",
        )
    check(count is not None and int(count.group(1)) >= 1 and labels >= 1, f"archived filter: {data}")
    audit_viewports(page, "history", hard=True, capture=True, capture_desktop_only=True)


def _open_invoice_drawer(page: str) -> None:
    number = js(page, "document.querySelector('.invoice-link')?.textContent?.trim() || ''")
    check(bool(number), "invoices: no invoice link to inspect")
    link = ref_where(page, lambda _key, value: (value.get("name") or "").strip() == number, f"invoice link {number}")
    orca("click", "--page", page, "--element", f"@{link}")
    orca("wait", "--page", page, "--selector", "dialog[open].drawer, [role=dialog][data-state=open].drawer")


def _open_contact_drawer(page: str) -> None:
    review = ref_where(page, lambda _key, value: value.get("name") == "Review contact", "review contact button")
    orca("click", "--page", page, "--element", f"@{review}")
    orca("wait", "--page", page, "--selector", "dialog[open].drawer, [role=dialog][data-state=open].drawer")
    js(
        page,
        "document.querySelector('dialog[open].drawer, [role=dialog][data-state=open].drawer')?.scrollIntoView({block: 'start'})",
    )


def scenario_tabs(page: str) -> None:
    """Account tabs and their side drawers, across every required viewport."""
    for tab, title in (
        ("invoices", "Invoices"),
        ("contacts", "Contacts"),
        ("payouts", "Payouts"),
        ("activity", "Activity"),
        ("approvals", "Approvals"),
    ):
        navigate(page, f"/c/{CUSTOMER}/{tab}")
        orca(
            "wait",
            "--page",
            page,
            "--fn",
            f"document.querySelector('h2.page-title')?.textContent === {json.dumps(title)}",
        )
        if tab == "invoices":
            _open_invoice_drawer(page)
        if tab == "contacts":
            _open_contact_drawer(page)
        audit_viewports(
            page, tab, hard=not AUDIT_ONLY, capture=True, capture_desktop_only=tab not in {"invoices", "contacts"}
        )
    # The drawer itself is measured at the mobile widths, where it becomes an overlay.
    for width, height, mobile in ALL_VIEWPORTS:
        if not mobile:
            continue
        navigate(page, f"/c/{CUSTOMER}/invoices")
        _open_invoice_drawer(page)
        measure(page, "invoices-drawer", width, height, mobile, hard=not AUDIT_ONLY)
        navigate(page, f"/c/{CUSTOMER}/contacts")
        _open_contact_drawer(page)
        measure(page, "contacts-drawer", width, height, mobile, hard=not AUDIT_ONLY)


def scenario_system(page: str) -> None:
    navigate(page, f"/c/{CUSTOMER}/overview")
    orca("wait", "--page", page, "--text", "Overview")
    # The account rail (with its System footer button) lives in a drawer opened from the header.
    opener = ref_where(
        page, lambda _key, value: value.get("name") == "Open accounts and conversations", "sidebar opener"
    )
    orca("click", "--page", page, "--element", f"@{opener}")
    orca("wait", "--page", page, "--selector", "dialog[open].drawer, [role=dialog][data-state=open].drawer")
    system = ref_where(page, lambda _key, value: value.get("name") == "System", "System button")
    orca("click", "--page", page, "--element", f"@{system}")
    orca("wait", "--page", page, "--text", "Weekly limit")
    audit_viewports(page, "system", hard=not AUDIT_ONLY, capture=True, capture_desktop_only=True)
    orca("keypress", "--page", page, "--key", "Escape")


def console_entries(page: str) -> list[dict[str, Any]]:
    return orca("console", "--page", page, "--limit", "100").get("entries", [])


def scenario_console(page: str) -> None:
    entries = console_entries(page)
    CONSOLE_ERRORS.extend(
        entry for entry in entries if str(entry.get("level", entry.get("type", ""))).lower() in {"error", "pageerror"}
    )
    check(not CONSOLE_ERRORS, f"console errors: {CONSOLE_ERRORS}")


SCENARIOS: dict[str, Callable[[str], None]] = {
    "overview": scenario_overview,
    "tabs": scenario_tabs,
    "blocks": scenario_blocks,
    "approval": scenario_approval,
    "draft-it": scenario_draft_it,
    "chips": scenario_chips,
    "invoice-chat": scenario_invoice_chat,
    "history": scenario_history,
    "system": scenario_system,
}


def run_feature(page: str, feature: str) -> None:
    if feature == "console":
        return
    if feature == "all":
        for name in (
            "overview",
            "blocks",
            "approval",
            "draft-it",
            "chips",
            "invoice-chat",
            "history",
            "tabs",
            "system",
        ):
            SCENARIOS[name](page)
        return
    SCENARIOS[feature](page)


def wait_for_server() -> None:
    for _ in range(80):
        try:
            with urllib.request.urlopen(BASE + "/health", timeout=2) as response:
                if response.status == 200:
                    return
        except OSError:
            pass
        time.sleep(0.5)
    raise SmokeFailure("server did not become healthy within 40s")


def capture_failure_diagnostics(page: str, started: bool) -> None:
    """Capture the diagnostic pack while the tab is still open (before `finally` closes it)."""
    DIAGNOSTICS_DIR.mkdir(parents=True, exist_ok=True)
    captured: list[str] = []
    try:
        snapshot = orca("snapshot", "--page", page, "--interactive")
        (DIAGNOSTICS_DIR / "snapshot.json").write_text(json.dumps(snapshot, indent=2), encoding="utf-8")
        captured.append("snapshot.json")
    except (SmokeFailure, subprocess.SubprocessError, OSError) as exc:
        print(f"ui-smoke: diagnostics snapshot unavailable: {exc}", file=sys.stderr)
    try:
        shot = orca("screenshot", "--page", page, "--format", "png")
        source = shot.get("path")
        if source and Path(source).exists():
            shutil.copy2(source, DIAGNOSTICS_DIR / "failure.png")
            captured.append("failure.png")
    except (SmokeFailure, subprocess.SubprocessError, OSError) as exc:
        print(f"ui-smoke: diagnostics screenshot unavailable: {exc}", file=sys.stderr)
    try:
        entries = orca("console", "--page", page, "--limit", "50").get("entries", [])
        (DIAGNOSTICS_DIR / "console.json").write_text(json.dumps(entries, indent=2), encoding="utf-8")
        captured.append("console.json")
    except (SmokeFailure, subprocess.SubprocessError, OSError) as exc:
        print(f"ui-smoke: diagnostics console unavailable: {exc}", file=sys.stderr)
    if started and LOG_FILE.exists():
        lines = LOG_FILE.read_text(encoding="utf-8", errors="replace").splitlines()[-30:]
        (DIAGNOSTICS_DIR / "server.log").write_text("\n".join(lines) + "\n", encoding="utf-8")
        captured.append("server.log")
    print(
        f"ui-smoke: failure diagnostics captured in {DIAGNOSTICS_DIR.relative_to(ROOT)}: "
        + (", ".join(captured) or "nothing available"),
        file=sys.stderr,
    )
    for finding in FINDINGS[-5:]:
        print(
            f"ui-smoke: finding {finding['severity']} {finding['page']}@{finding['viewport']}: "
            f"{finding['kind']} — {finding['detail']}",
            file=sys.stderr,
        )


def write_json(path: Path, feature: str, tab_id: str | None) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(
            {
                "base_url": BASE,
                "live": LIVE,
                "ui": UI_IMPL,
                "feature": feature,
                "tab": tab_id,
                "viewports": [f"{width}x{height}" for width, height, _mobile in ALL_VIEWPORTS],
                "measurements": MEASUREMENTS,
                "findings": FINDINGS,
                "screenshots": SCREENSHOTS,
                "console_errors": CONSOLE_ERRORS,
            },
            indent=2,
        ),
        encoding="utf-8",
    )
    print(f"ui-smoke: wrote structured summary to {path}")


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Collector UI browser smoke + UX verification engine.")
    parser.add_argument(
        "--base-url", default=None, help="Live server URL; skips `make run`/`make stop` and seed_blocks()"
    )
    parser.add_argument(
        "--feature",
        default="all",
        choices=FEATURE_CHOICES,
        help=f"scenario to isolate: {', '.join(FEATURES)} (default: all)",
    )
    parser.add_argument(
        "--screenshot-dir", default=None, help="Directory for labeled viewport screenshots (overview-1440x900.png, ...)"
    )
    parser.add_argument(
        "--audit-only",
        action="store_true",
        help="Gather structured P1/P2 findings without failing on non-blocking audit items",
    )
    parser.add_argument(
        "--ui",
        default="legacy",
        choices=("legacy", "web"),
        help="collector UI to verify: legacy (src/copilot/ui) or web (web/dist); local mode forces "
        "UI_IMPL=<ui> on the simulator and live mode first visits /ui/switch?to=<ui> to set the qb_ui "
        "cookie (the server default is now web; the smoke still defaults to legacy unless --ui says otherwise)",
    )
    parser.add_argument("--json-out", default=None, help="Write the structured JSON summary to this path")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    global BASE, LIVE, AUDIT_ONLY, UI_IMPL, SCREENSHOT_DIR, LIVE_CONVERSATION_ID, CONSOLE_ERRORS
    args = parse_args(argv)
    feature = args.feature
    LIVE = bool(args.base_url)
    UI_IMPL = args.ui
    if LIVE:
        BASE = args.base_url.rstrip("/")
    else:
        BASE = f"http://127.0.0.1:{DEFAULT_PORT}"
    AUDIT_ONLY = bool(args.audit_only)
    LIVE_CONVERSATION_ID = None
    SCREENSHOT_DIR = None
    if args.screenshot_dir:
        SCREENSHOT_DIR = Path(args.screenshot_dir)
        if not SCREENSHOT_DIR.is_absolute():
            SCREENSHOT_DIR = ROOT / SCREENSHOT_DIR
    json_out = Path(args.json_out) if args.json_out else None
    if json_out is not None and not json_out.is_absolute():
        json_out = ROOT / json_out

    tab_id: str | None = None
    started = False
    failed = False
    try:
        if LIVE:
            wait_for_server()
        else:
            if (ROOT / ".server.pid").exists():
                with (ROOT / ".server.pid").open() as handle:
                    pid = handle.read().strip()
                proc = subprocess.run(["ps", "-o", "command=", "-p", pid], capture_output=True, text=True)
                if "src.main:app" in proc.stdout:
                    raise SmokeFailure(
                        f"this checkout already has a server (PID {pid}); run 'make stop' before 'make ui-smoke'"
                    )
            env = {
                **os.environ,
                "LLM_MODE": "deterministic",
                "JEV_MODE": "off",
                "ALTPAY_INTERNAL_TOKEN": TOKEN,
                "UI_IMPL": UI_IMPL,
            }
            if UI_IMPL == "web":
                ensure_web_build()
            subprocess.run(["make", "run", f"PORT={DEFAULT_PORT}"], cwd=ROOT, env=env, check=True)
            started = True
            wait_for_server()
            seed_blocks()

        tab = orca("tab", "create", "--url", BASE + "/")
        tab_id = tab.get("browserPageId")
        check(bool(tab_id), f"Orca did not return a browserPageId: {tab}")
        switch = switch_url(UI_IMPL, LIVE)
        if switch:
            orca("goto", "--page", tab_id, "--url", BASE + switch)
        install_collectors(tab_id)

        if AUDIT_ONLY:
            for name in (
                "overview",
                "blocks",
                "approval",
                "draft-it",
                "chips",
                "invoice-chat",
                "history",
                "tabs",
                "system",
            ):
                try:
                    SCENARIOS[name](tab_id)
                except (SmokeFailure, subprocess.SubprocessError) as exc:
                    add_finding(name, "audit", "scenario-failure", str(exc), "P1")
        else:
            run_feature(tab_id, feature)
            scenario_console(tab_id)

        summary = (
            f"{len(MEASUREMENTS)} measurement(s) across {len(ALL_VIEWPORTS)} viewport(s), "
            f"{len(FINDINGS)} finding(s), {len(SCREENSHOTS)} screenshot(s)"
        )
        if AUDIT_ONLY:
            print(f"ui-smoke: AUDIT PASS — {summary} (non-blocking P1/P2 findings recorded)")
            return 0
        print(f"ui-smoke: PASS ({feature}; {summary})")
        return 0
    except (SmokeFailure, subprocess.CalledProcessError, OSError) as exc:
        failed = True
        print(f"ui-smoke: FAIL — {exc}", file=sys.stderr)
        if tab_id:
            capture_failure_diagnostics(tab_id, started)
        return 1
    finally:
        if tab_id:
            try:
                orca("tab", "close", "--page", tab_id)
            except (SmokeFailure, subprocess.SubprocessError) as exc:
                if failed:
                    print(f"ui-smoke: could not close tab {tab_id}: {exc}", file=sys.stderr)
        if started:
            subprocess.run(["make", "stop", f"PORT={DEFAULT_PORT}"], cwd=ROOT, capture_output=True, text=True)
        if json_out is not None:
            try:
                write_json(json_out, feature, tab_id)
            except OSError as exc:
                print(f"ui-smoke: could not write {json_out}: {exc}", file=sys.stderr)


if __name__ == "__main__":
    raise SystemExit(main())
