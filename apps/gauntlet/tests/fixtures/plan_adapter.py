"""Test double for plan adapter interface."""

from __future__ import annotations

import json
import os
from pathlib import Path


def main() -> int:
    package = json.loads(Path(os.environ["GAUNTLET_PLAN_INPUT"]).read_text(encoding="utf-8"))
    task = str(package.get("task") or "").strip().splitlines()[0]
    print(
        json.dumps(
            {
                "schema_version": 1,
                "status": "OK",
                "proposals": [
                    {"title": "minimal", "summary": "smallest safe change"},
                    {"title": "defensive", "summary": "add guards"},
                ],
                "selected": {"title": "minimal", "summary": "smallest safe change"},
                "synthesis": f"plan for: {task}",
            },
            ensure_ascii=False,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
