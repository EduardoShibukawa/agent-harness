#!/usr/bin/env python3
"""Deterministic browser smoke + UX verification engine for the collector UI.

The implementation lives in sibling modules (`ui_smoke_measure.py`, `ui_smoke_scenarios.py`);
this file re-exports their public names so existing callers and tests keep working.
"""

from __future__ import annotations

from pathlib import Path

_HERE = Path(__file__).resolve().parent
_ns = globals()
exec(compile((_HERE / "ui_smoke_measure.py").read_text(encoding="utf-8"), "ui_smoke_measure.py", "exec"), _ns)
exec(compile((_HERE / "ui_smoke_scenarios.py").read_text(encoding="utf-8"), "ui_smoke_scenarios.py", "exec"), _ns)
