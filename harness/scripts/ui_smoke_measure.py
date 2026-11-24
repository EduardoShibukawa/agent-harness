#!/usr/bin/env python3
# ruff: noqa: F821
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
