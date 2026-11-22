"""L3 visual judge: request building, model resolution, offline/live verdicts."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
from pathlib import Path
from typing import Any

from hkit_data.verify_common import validate_payload

LIVE_TIMEOUT_SECS = 120
ROUTE_TIMEOUT_SECS = 15
VERDICT_SCHEMA = "visual_judge_verdict.schema.json"


def build_visual_judge_request(
    contact_sheet: str, diff_ratio: float, affected: list[str], failures: list[str]
) -> dict[str, Any]:
    return {
        "schema": VERDICT_SCHEMA,
        "images": [contact_sheet] if contact_sheet else [],
        "diff_ratio": diff_ratio,
        "affected_selectors": affected,
        "structure_failures": failures,
        "prompt": "Compare before/after/diff panes; PASS only when intentional and unclipped.",
    }


def _resolve_vision_model(repo: Path) -> str:
    """Ask the local CLI router for the vision-judge model (CLI boundary, never network)."""
    try:
        done = subprocess.run(
            ["hkit", "route", "--pool", "vision_judge", "--repo", str(repo)],
            capture_output=True,
            text=True,
            check=False,
            timeout=ROUTE_TIMEOUT_SECS,
        )
        if done.returncode == 0:
            return str(json.loads(done.stdout).get("primary") or "unresolved")
    except (OSError, ValueError, subprocess.SubprocessError):
        pass
    return "unresolved"


def _live_requested(model: str) -> bool:
    """Live only with the opt-in env, determinism off, a model, and opencode on PATH."""
    return (
        os.environ.get("HKIT_JUDGE_LIVE") == "1"
        and os.environ.get("HKIT_DETERMINISTIC") != "1"
        and model != "unresolved"
        and shutil.which("opencode") is not None
    )


def _live_prompt(request: dict[str, Any]) -> str:
    """Exact JSON-only instruction: schema fields the model cannot know are filled locally."""
    return (
        "You are a visual regression judge. Compare the attached before/after/diff contact "
        "sheet. diff_ratio="
        f"{float(request.get('diff_ratio') or 0.0):.6f}; "
        f"affected_selectors={json.dumps(request.get('affected_selectors') or [])}; "
        f"structure_failures={json.dumps(request.get('structure_failures') or [])}. "
        "Reply with ONLY a JSON object matching visual_judge_verdict.schema.json: "
        "status (PASS|FAIL), confidence (0..1), failure_modes, corrective_feedback. "
        "Do not include affected_selectors or model_used. No prose."
    )


def _last_json_object(text: str) -> dict[str, Any] | None:
    """Take the last {...} JSON object found in concatenated event text; never raise."""
    decoder = json.JSONDecoder()
    found: dict[str, Any] | None = None
    for index, char in enumerate(text):
        if char != "{":
            continue
        try:
            value, _ = decoder.raw_decode(text[index:])
        except (ValueError, RecursionError):
            continue
        if isinstance(value, dict):
            found = value
    return found


def _event_text(raw: str) -> str:
    """Collect text parts from an opencode `--format json` event stream robustly."""
    parts: list[str] = []
    for line in raw.splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            event = json.loads(line)
        except (ValueError, RecursionError):
            parts.append(line)
            continue
        if isinstance(event, dict):
            text = event.get("text") or event.get("content")
            if isinstance(text, str):
                parts.append(text)
            elif isinstance(text, list):
                parts.extend(
                    item.get("text", "")
                    for item in text
                    if isinstance(item, dict) and isinstance(item.get("text"), str)
                )
        elif isinstance(event, str):
            parts.append(event)
    return "\n".join(parts)


def _parse_live_verdict(raw: str, model: str, request: dict[str, Any]) -> dict[str, Any]:
    """Parse a live response into a schema-valid verdict; failure -> confident-zero FAIL."""
    candidate = _last_json_object(_event_text(raw))
    status = str(candidate.get("status") or "") if candidate else ""
    if candidate and status in {"PASS", "FAIL"}:
        try:
            confidence = max(0.0, min(1.0, float(candidate.get("confidence") or 0.0)))
        except (TypeError, ValueError):
            confidence = 0.0
        failure_modes = candidate.get("failure_modes") or []
        feedback = str(candidate.get("corrective_feedback") or "")
        if not isinstance(failure_modes, list):
            failure_modes = []
        verdict: dict[str, Any] = {
            "status": status,
            "confidence": confidence,
            "failure_modes": [str(f)[:256] for f in failure_modes[:10] if str(f)],
            "affected_selectors": [
                str(s)[:512] for s in (request.get("affected_selectors") or [])[:20] if str(s)
            ],
            "corrective_feedback": feedback[:2048],
            "model_used": model[:256],
        }
        try:
            validate_payload(VERDICT_SCHEMA, verdict)
            return verdict
        except Exception:
            pass  # fail closed on any schema violation
    return _fail_verdict(model, request, "unparseable or schema-invalid live output")


def _fail_verdict(model: str, request: dict[str, Any], reason: str) -> dict[str, Any]:
    verdict = {
        "status": "FAIL",
        "confidence": 0.0,
        "failure_modes": [f"HG-UI-JUDGE-LIVE: {reason}"[:256]],
        "affected_selectors": [
            str(s)[:512] for s in (request.get("affected_selectors") or [])[:20] if str(s)
        ],
        "corrective_feedback": f"live judge failed closed: {reason}"[:2048],
        "model_used": model[:256],
    }
    validate_payload(VERDICT_SCHEMA, verdict)
    return verdict


def _run_live(request: dict[str, Any], model: str, contact_sheet: str) -> dict[str, Any]:
    """Invoke opencode at the CLI boundary; any failure is a confident-zero FAIL."""
    args = ["opencode", "run", "-m", model, "-f", contact_sheet, "--format", "json"]
    args.append(_live_prompt(request))
    try:
        done = subprocess.run(
            args,
            capture_output=True,
            text=True,
            check=False,
            timeout=LIVE_TIMEOUT_SECS,
        )
    except (OSError, subprocess.SubprocessError):
        return _fail_verdict(model, request, "subprocess error")
    if done.returncode != 0:
        return _fail_verdict(model, request, "non-zero exit")
    return _parse_live_verdict(done.stdout, model, request)


def run_visual_judge(
    request: dict[str, Any],
    *,
    repo: Path,
    offline: bool,
    affected: list[str],
    failures: list[str],
) -> dict[str, Any]:
    """L3: offline skip by default; live judge only under explicit opt-in env."""
    ratio = float(request.get("diff_ratio") or 0.0)
    model = "offline:model" if offline else _resolve_vision_model(repo)

    if not offline and _live_requested(model):
        contact_sheet = str((request.get("images") or [""])[0])
        return _run_live(request, model, contact_sheet)

    reason = "offline" if offline else "live not enabled"
    verdict = {
        "status": "SKIPPED_OFFLINE",
        "confidence": 0.0,
        "failure_modes": [f[:256] for f in failures[:10]],
        "affected_selectors": [s[:512] for s in affected[:20]],
        "corrective_feedback": (
            f"diff_ratio={ratio:.4f}; visual judge skipped ({reason}); L2 artifacts preserved"
        ),
        "model_used": model,
    }
    validate_payload(VERDICT_SCHEMA, verdict)
    return verdict
