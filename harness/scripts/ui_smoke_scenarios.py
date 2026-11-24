# ruff: noqa: F821

import argparse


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
