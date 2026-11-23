#!/usr/bin/env python3
"""Two-speed developer verification CLI — GOV-004 ("verify with developer tools, not grep").

Fast speed  (--fast)
    Runs the legacy Node DOM behavioural harness (tests/ui/test_ui_js.py) and the web vitest gate
    (`make web-check`: tsc + biome + vitest for the React UI) with no browser, reporting both. The DOM
    harness mounts the real ES modules with an interactive DOM_SHIM (click / input / disabled /
    requestSubmit) and proves behaviour — e.g. that a direct email is *bypassed* at 2/2 manual touches
    and that a real HITL approval enables the submit button. This is what the source-grep tests
    (tests/integration/test_ui_plain_language.py) and the manual checklist in tests/WORKSPACE-SMOKE.md were
    replaced by.

Browser speed (--browser [--feature <node>] [--base-url URL])
    Drives the real app in Orca's embedded browser through harness/scripts/ui_smoke.py. Local mode
    (default) starts and stops its own deterministic simulator on `UI_SMOKE_PORT` (8198). Live
    mode (`--base-url`) targets an already-running deployment and never starts/stops a server.
    Feature isolation, the four required viewports (1440x900, 1280x800, 390x844, 375x812),
    screenshots (`--screenshot-dir`), and the structured `--json-out` report are all implemented
    by the engine. On failure it prints a diagnostic pack captured while the tab was still open
    (`.storage/verify-diagnostics/`: snapshot, console, screenshot, server log).

Non-blocking audit items (e.g. `#notice` overlap, drawer overflow, low non-text contrast) are
recorded as structured P1/P2 findings, never as default failures; run with `--audit-only` to
collect the full baseline without failing.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LOG_FILE = ROOT / ".server.log"
DIAGNOSTICS_DIR = ROOT / ".storage" / "verify-diagnostics"
# The interactive Node DOM behavioural harness. This is the "fast speed" — the source-grep tests
# that asserted on UI markup were deleted in favour of asserting on real DOM behaviour here.
DOM_TESTS = ["tests/ui/test_ui_js.py"]


def _venv_python() -> str:
    candidate = ROOT / ".venv" / "bin" / "python"
    return str(candidate) if candidate.exists() else sys.executable


def run_fast() -> int:
    """Fast speed: the legacy Node DOM behavioural harness + the web vitest gate — no browser.

    Both gates report independently; the exit code is non-zero if either fails.
    """
    python = _venv_python()
    dom_cmd = [python, "-m", "pytest", *DOM_TESTS, "-q", "-p", "no:cacheprovider"]
    web_cmd = ["make", "web-check"]
    print("verify --fast (legacy DOM): " + " ".join(dom_cmd))
    dom_rc = subprocess.run(dom_cmd, cwd=ROOT).returncode
    print("verify --fast (web vitest): " + " ".join(web_cmd))
    web_rc = subprocess.run(web_cmd, cwd=ROOT).returncode
    print(f"verify --fast results: legacy DOM={dom_rc}, web vitest={web_rc}")
    return dom_rc or web_rc


def _dump_diagnostics() -> None:
    """Print the diagnostic pack ui_smoke captured before it closed the tab, plus a log tail."""
    print("\nverify --browser: diagnostic pack on failure")
    captured = sorted(DIAGNOSTICS_DIR.glob("*")) if DIAGNOSTICS_DIR.exists() else []
    if captured:
        print(f"--- captured in {DIAGNOSTICS_DIR.relative_to(ROOT)} ---")
        for path in captured:
            print(f"  {path.name} ({path.stat().st_size} bytes)")
        findings_file = DIAGNOSTICS_DIR / "console.json"
        if findings_file.exists():
            print("--- orca browser console (captured) ---")
            try:
                entries = json.loads(findings_file.read_text(encoding="utf-8"))
            except (OSError, json.JSONDecodeError):
                entries = []
            print(json.dumps(entries[:20], indent=2, ensure_ascii=False))
    else:
        print("--- no diagnostics captured by the browser engine ---")
    if LOG_FILE.exists():
        lines = LOG_FILE.read_text(encoding="utf-8", errors="replace").splitlines()[-30:]
        print(f"--- last {len(lines)} lines of .server.log ---")
        print("\n".join(lines))
    else:
        print("--- no .server.log found in this checkout ---")
    orca = os.environ.get("ORCA_CLI_COMMAND") or shutil.which("orca")
    if orca:
        proc = subprocess.run([orca, "console", "--limit", "50"], capture_output=True, text=True)
        print("--- orca browser console (last 50 entries) ---")
        print(proc.stdout or proc.stderr or "(no console output)")
    else:
        print("--- Orca CLI not on PATH; skipping the browser console ---")


def run_browser(args: argparse.Namespace) -> int:
    """Browser speed: the real app in Orca's embedded browser, with an automatic diagnostic dump."""
    cmd = [_venv_python(), "harness/scripts/ui_smoke.py", "--ui", args.ui]
    if args.feature:
        cmd += ["--feature", args.feature]
    if args.base_url:
        cmd += ["--base-url", args.base_url]
    if args.screenshot_dir:
        cmd += ["--screenshot-dir", args.screenshot_dir]
    if args.audit_only:
        cmd.append("--audit-only")
    if args.json_out:
        cmd += ["--json-out", args.json_out]
    print("verify --browser: " + " ".join(cmd))
    rc = subprocess.run(cmd, cwd=ROOT).returncode
    if rc != 0:
        _dump_diagnostics()
    return rc


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Two-speed developer verification (GOV-004).")
    parser.add_argument("--fast", action="store_true", help="Node DOM behavioural harness, no browser, under 2 s")
    parser.add_argument(
        "--browser", action="store_true", help="real app in Orca's embedded browser, with a failure diagnostic dump"
    )
    parser.add_argument(
        "--feature",
        default=None,
        help="browser scenario to isolate (overview, tabs, blocks, approval, draft-it, "
        "chips, history, system, console)",
    )
    parser.add_argument("--base-url", default=None, help="live server to verify against; skips `make run`/`make stop`")
    parser.add_argument("--screenshot-dir", default=None, help="directory for labeled viewport screenshots")
    parser.add_argument(
        "--audit-only",
        action="store_true",
        help="record structured audit findings without failing on non-blocking items",
    )
    parser.add_argument(
        "--ui",
        default="legacy",
        choices=("legacy", "web"),
        help="collector UI implementation to verify in --browser mode (default legacy); local --ui web serves "
        "UI_IMPL=web and live --ui web sets the qb_ui cookie via /ui/switch",
    )
    parser.add_argument("--json-out", default=None, help="write the structured JSON summary to this path")
    return parser


def main() -> int:
    parser = build_parser()
    args = parser.parse_args()

    if not (args.fast or args.browser):
        parser.error("choose --fast and/or --browser")

    rc = 0
    if args.fast:
        rc = run_fast() | rc
    if args.browser:
        rc = run_browser(args) | rc
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
