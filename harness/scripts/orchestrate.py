#!/usr/bin/env python3
"""Official Wave Orchestration protocol CLI (`GOV-004 §3`, `GOV-003 §5`).

Deterministic, stdlib-only helper for supervised Orca wave orchestration. The implementation
lives in sibling modules (`orchestrate_parse.py`, `orchestrate_dispatch.py`); this file
re-exports their public names so existing callers and tests keep working.
"""

from __future__ import annotations

from pathlib import Path

_HERE = Path(__file__).resolve().parent
_ns = globals()
exec(compile((_HERE / "orchestrate_parse.py").read_text(encoding="utf-8"), "orchestrate_parse.py", "exec"), _ns)
exec(compile((_HERE / "orchestrate_dispatch.py").read_text(encoding="utf-8"), "orchestrate_dispatch.py", "exec"), _ns)
