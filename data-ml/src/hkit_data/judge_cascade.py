"""Opt-in JEV-as-a-Judge -> System-2 validator cascade (E1-T02).

All network/process side effects live here at the CLI boundary; the deterministic
core in ``judge.py`` stays Sans-IO.  JEV is a cheap calibrated first pass and
System-2 (``ValidationVerdict`` / blind ``Choice``) is the fail-closed escalation.
"""

from __future__ import annotations

import fnmatch
import hashlib
import json
import os
import random
import subprocess
import urllib.parse
import urllib.request
from collections.abc import Callable
from pathlib import Path
from typing import Any

from jsonschema import ValidationError

from hkit_data.medallion import redact_text
from hkit_data.verify_common import validate_payload

# Transport/runner failures that mean "judge unavailable" (never programming errors).
_JUDGE_ERRORS = (OSError, ValueError, RuntimeError, subprocess.SubprocessError)

DEFAULT_RISK_PATHS: tuple[str, ...] = (
    "crates/hkit-core/**",
    "crates/hkit-cli/**",
    "schemas/**",
    "harness.yaml",
    "mise.toml",
    "data-ml/**",
    "adapters/**",
    ".hkit/**",
    "skills/**",
    "templates/**",
)
DEFAULT_CONFIDENCE_THRESHOLD = 0.85
DEFAULT_TIMEOUT_MS = 5000
MAX_STATE_CHARS = 8000
MAX_DIFF_CHARS = 4000
GIT_TIMEOUT = 10
ROUTE_TIMEOUT_SECS = 15
SYSTEM2_TIMEOUT_SECS = 120
VERDICT_SCHEMA = "validation_verdict.schema.json"
GATES = {"G0", "G1", "G2"}
VERDICTS = {"PASS", "FAIL", "NEEDS_CHANGES"}
CHOICES = {"A", "B", "TIE"}
LABEL_SCORE = {"PASS": 100.0, "NEEDS_CHANGES": 50.0, "FAIL": 0.0}

RISK_CLASSES = ("low", "medium", "high", "critical")
RISK_RANK = {name: rank for rank, name in enumerate(RISK_CLASSES)}
UNKNOWN_RISK_CLASS = "high"
UNKNOWN_POLICY_VERSION = "unknown"
FLOOR_TIMEOUT_SECS = 15
RISK_REASON_LIMIT = 10

PostFn = Callable[[str, dict[str, Any], dict[str, str], float], dict[str, Any]]
RunnerFn = Callable[[str, str, Path], dict[str, Any] | None]


def _run(args: list[str], **kw: Any) -> str:
    opts = {"capture_output": True, "text": True, "check": False, "timeout": GIT_TIMEOUT}
    opts.update(kw)
    try:
        done = subprocess.run(args, **opts)
        return done.stdout if done.returncode == 0 else ""
    except (OSError, subprocess.SubprocessError):
        return ""


def _git(repo: Path, *args: str) -> str:
    return _run(["git", "-C", str(repo), *args])


def changed_files(repo: Path, base: str | None = None) -> list[str]:
    """Union of tracked/unstaged/untracked changed paths, de-duplicated and sorted."""
    commands = (
        ("diff", "--name-only", base or "HEAD"),
        ("diff", "--name-only", "--cached"),
        ("ls-files", "--others", "--exclude-standard"),
    )
    groups = (_git(repo, *args).splitlines() for args in commands)
    return sorted({p.strip() for group in groups for p in group if p.strip()})


def merged_risk_paths(config: dict[str, Any]) -> list[str]:
    """Always merge the built-in risk paths with the configured ones."""
    extra = (config.get("system2") or {}).get("risk_paths") or []
    paths = list(DEFAULT_RISK_PATHS)
    for pattern in extra:
        if isinstance(pattern, str) and pattern and pattern not in paths:
            paths.append(pattern)
    return paths


def risk_hit(files: list[str], patterns: list[str]) -> bool:
    return any(fnmatch.fnmatch(path, pattern) for path in files for pattern in patterns)


def redacted_reasons(raw: list[str]) -> list[str]:
    """Bound and redact model-supplied reasons; empty entries are dropped."""
    out: list[str] = []
    for item in raw[:RISK_REASON_LIMIT]:
        text, _ = redact_text(str(item)[:200])
        if text.strip():
            out.append(text)
    return out


def jev_risk(body: dict[str, Any]) -> tuple[str | None, list[str]]:
    """Highest valid risk class a JEV reply declares, with short redacted reasons."""
    nodes: list[dict[str, Any]] = [body]
    answers = body.get("answers") or body.get("questions")
    if isinstance(answers, list):
        nodes += [item for item in answers if isinstance(item, dict)]
    classes = [str(node["risk_class"]) for node in nodes if node.get("risk_class") in RISK_CLASSES]
    if not classes:
        return None, []
    declared: list[str] = []
    for node in nodes:
        raw = node.get("risk_reasons")
        if isinstance(raw, list):
            declared += [str(item) for item in raw]
    return max(classes, key=RISK_RANK.__getitem__), redacted_reasons(declared)


def risk_result(floor: dict[str, Any], raised: str | None, reasons: list[str]) -> dict[str, Any]:
    """Raise-only merge: effective = max(floor, JEV); a lower JEV class is recorded."""
    floor_class = str(floor["class"])
    effective, source, disagreement = floor_class, "floor", False
    if raised in RISK_CLASSES:
        if RISK_RANK[raised] < RISK_RANK[floor_class]:
            disagreement = True
        else:
            effective, source = raised, "jev"
    return {
        "risk_class": effective,
        "risk_floor": floor_class,
        "risk_reasons": reasons if source == "jev" else [],
        "risk_source": source,
        "risk_disagreement": disagreement,
        "risk_policy_version": str(floor["policy_version"]),
    }


def parse_floor(stdout: str) -> dict[str, Any]:
    """Parse ``hkit risk --json``; a missing or unknown class fails closed to high."""
    unknown = {"class": UNKNOWN_RISK_CLASS, "policy_version": UNKNOWN_POLICY_VERSION}
    try:
        data = json.loads(stdout or "")
    except ValueError:
        return unknown
    if not isinstance(data, dict) or data.get("class") not in RISK_CLASSES:
        return unknown
    version = data.get("policy_version")
    return {
        "class": str(data["class"]),
        "policy_version": str(version) if version else UNKNOWN_POLICY_VERSION,
    }


def risk_floor(
    repo: Path, base: str | None = None, runner: Callable[[list[str]], str] | None = None
) -> dict[str, Any]:
    """Deterministic floor from the advisory ``hkit risk --diff --json`` CLI."""
    args = ["hkit", "risk", "--diff", "--json", "--repo", str(repo)]
    if base:
        args += ["--base", base]
    try:
        stdout = runner(args) if runner is not None else _run(args, timeout=FLOOR_TIMEOUT_SECS)
    except _JUDGE_ERRORS:
        return {"class": UNKNOWN_RISK_CLASS, "policy_version": UNKNOWN_POLICY_VERSION}
    return parse_floor(stdout)


def anti_slop_risk(payload: dict[str, Any]) -> float:
    for key in ("anti_slop_risk", "slop_risk", "risk"):
        value = payload.get(key)
        if isinstance(value, (int, float)) and not isinstance(value, bool):
            return float(value)
    return 0.0


def _clamp(value: Any) -> float:
    try:
        number = float(value)
    except (TypeError, ValueError):
        return 0.0
    return max(0.0, min(1.0, number)) if number == number else 0.0


def confidences(payload: dict[str, Any]) -> list[float]:
    """Extract calibrated probabilities/confidences from a JEV response."""
    answers = payload.get("answers") or payload.get("questions") or []
    out: list[float] = []
    if isinstance(answers, list):
        for item in answers:
            if isinstance(item, dict):
                for key in ("confidence", "probability", "calibrated_probability", "score"):
                    if key in item:
                        out.append(_clamp(item[key]))
                        break
            elif isinstance(item, (int, float)) and not isinstance(item, bool):
                out.append(_clamp(item))
    if not out and isinstance(payload.get("confidence"), (int, float)):
        out.append(_clamp(payload["confidence"]))
    return out


def min_confidence(values: list[float]) -> float:
    return min(values) if values else 0.0


def build_state(repo: Path, brief: str, receipt_summary: str, base: str | None = None) -> str:
    diff = _git(repo, "diff", base or "HEAD")
    raw = "\n".join(
        (
            f"BRIEF: {str(brief)[:2000]}",
            f"RECEIPT: {str(receipt_summary)[:1000]}",
            f"DIFF: {diff[:MAX_DIFF_CHARS]}",
        )
    )
    redacted, _ = redact_text(raw)
    return redacted[:MAX_STATE_CHARS]


def _loopback(endpoint: str) -> bool:
    host = (urllib.parse.urlparse(endpoint).hostname or "").lower()
    return host in {"127.0.0.1", "localhost", "::1", "0.0.0.0", ""}


def _headers(jev: dict[str, Any], endpoint: str) -> dict[str, str]:
    headers = {"Content-Type": "application/json"}
    env_name = jev.get("api_key_env")
    key = os.environ.get(str(env_name), "") if isinstance(env_name, str) and env_name else ""
    if key and not _loopback(endpoint):
        headers["Authorization"] = f"Bearer {key}"
    return headers


def post_jev(
    endpoint: str, payload: dict[str, Any], headers: dict[str, str], timeout: float
) -> dict[str, Any]:
    request = urllib.request.Request(
        endpoint,
        data=json.dumps(payload).encode(),
        headers=headers,
        method="POST",
    )
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return json.loads(response.read())


def run_jev_pr(
    repo: Path,
    config: dict[str, Any],
    *,
    brief: str = "",
    receipt_summary: str = "",
    base: str | None = None,
    post: PostFn | None = None,
    floor: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Calibrated first pass.  Offline/error escalates or skips per ``on_offline``."""
    jev = config.get("jev") or {}
    result: dict[str, Any] = {
        "executed": False,
        "confidences": [],
        "min_confidence": 0.0,
        "anti_slop_risk": 0.0,
        "changed_files": [],
        "risk_hit": False,
        "escalate": False,
        "offline": False,
        "reason": "jev disabled",
        "judge_path": None,
    }
    if not config.get("enabled") or not jev.get("enabled"):
        return result
    result["executed"] = True
    if floor is None:
        floor = risk_floor(repo, base)
    files = changed_files(repo, base)
    result["changed_files"] = files
    result["risk_hit"] = risk_hit(files, merged_risk_paths(config))
    threshold = _clamp(jev.get("confidence_threshold", DEFAULT_CONFIDENCE_THRESHOLD))
    on_offline = str(jev.get("on_offline", "escalate"))
    endpoint = str(jev.get("endpoint") or "")
    timeout_ms = float(jev.get("timeout_ms", DEFAULT_TIMEOUT_MS))
    timeout = max(0.001, timeout_ms / 1000.0) if timeout_ms > 0 else 0.001
    payload = {
        "model": str(jev.get("model") or "jev"),
        "state": build_state(repo, brief, receipt_summary, base),
        "questions": jev.get("questions") or [],
    }
    headers = _headers(jev, endpoint)
    body: dict[str, Any] | None = None
    reason = ""
    try:
        body = (post or post_jev)(endpoint, payload, headers, timeout)
    except _JUDGE_ERRORS as exc:  # any transport failure is a clean escalate/skip
        reason = f"jev unreachable: {type(exc).__name__}"
    if reason or not isinstance(body, dict):
        result.update(offline=True, reason=reason or "jev response not an object")
        result.update(risk_result(floor, None, []))
        result["escalate"] = on_offline == "escalate"
        if on_offline != "escalate":
            result["judge_path"] = "skipped_offline"
        return result
    values = confidences(body)
    result["confidences"] = values
    result["min_confidence"] = min_confidence(values)
    result["anti_slop_risk"] = anti_slop_risk(body)
    raised, raised_reasons = jev_risk(body)
    result.update(risk_result(floor, raised, raised_reasons))
    too_many = int(((config.get("system2") or {}).get("diff_files_escalate_gt")) or 0)
    reasons: list[str] = []
    if not values:
        reasons.append("no calibrated confidence")
    elif result["min_confidence"] < threshold:
        reasons.append(f"confidence {result['min_confidence']:.2f} < {threshold:.2f}")
    if result["anti_slop_risk"] > 0:
        reasons.append(f"anti_slop_risk={result['anti_slop_risk']}")
    if result["risk_hit"]:
        reasons.append("risk path touched")
    if too_many and len(files) > too_many:
        reasons.append(f"{len(files)} changed files > {too_many}")
    result["escalate"] = bool(reasons)
    result["reason"] = "; ".join(reasons) if reasons else "jev confident"
    if not result["escalate"]:
        result["judge_path"] = "jev_confident"
    return result


def _last_object(text: str) -> dict[str, Any] | None:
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


def _rubric_prompt(repo: Path, task_id: str, state: str) -> str:
    path = repo / "templates" / "validator_rubric.md"
    try:
        rubric = path.read_text(encoding="utf-8")
    except OSError:
        rubric = "G0 subtraction/integrity; G1 scope/budget/depth; G2 behavioral test value."
    return (
        "You are a clean-context System-2 validator. Apply this rubric:\n"
        f"{rubric[:2500]}\n"
        f"task_id={task_id}\nstate={state[:MAX_STATE_CHARS]}\n"
        "Reply with ONLY a JSON object: schema_version='validation_verdict/1', task_id, "
        "gate (G0|G1|G2), validator_model, verdict (PASS|FAIL|NEEDS_CHANGES), findings[], "
        "scope_ok, slop_budget_ok, evidence_refs (>=1). No prose."
    )


def select_reviewer(
    repo: Path,
    pool: str,
    implementer_family: str | None = None,
    *,
    runner: Callable[[list[str]], str] | None = None,
) -> str | None:
    """Resolve the reviewer model; omit ``--exclude-family`` for an empty family."""
    args = ["hkit", "route", "--pool", pool]
    if isinstance(implementer_family, str) and implementer_family.strip():
        args += ["--exclude-family", implementer_family.strip()]
    args += ["--format", "json", "--repo", str(repo)]
    try:
        stdout = runner(args) if runner is not None else _run(args, timeout=ROUTE_TIMEOUT_SECS)
        model = (json.loads(stdout) or {}).get("primary") if stdout else None
    except (ValueError, TypeError):
        return None
    return str(model) if isinstance(model, str) and model.strip() else None


def default_system2_runner(prompt: str, model: str, repo: Path) -> dict[str, Any] | None:
    """Invoke ``opencode run --format json`` with ``HKIT_NO_WRAP=1`` at the CLI boundary."""
    env = os.environ.copy()
    env["HKIT_NO_WRAP"] = "1"
    args = ["opencode", "--standalone", "run", "-m", model, "--format", "json", prompt]
    stdout = _run(args, cwd=str(repo), timeout=SYSTEM2_TIMEOUT_SECS, env=env)
    return _last_object(stdout) if stdout else None


def normalize_verdict(
    candidate: dict[str, Any] | None, model: str, task_id: str
) -> dict[str, Any] | None:
    """Fill local-only fields, validate against the canonical schema; invalid -> None."""
    if not isinstance(candidate, dict) or candidate.get("verdict") not in VERDICTS:
        return None
    gate = candidate.get("gate")
    findings = candidate.get("findings")
    findings = findings if isinstance(findings, list) else []
    refs = candidate.get("evidence_refs")
    refs = refs if isinstance(refs, list) else []
    verdict: dict[str, Any] = {
        "schema_version": "validation_verdict/1",
        "task_id": str(candidate.get("task_id") or task_id)[:256],
        "gate": gate if gate in GATES else "G2",
        "validator_model": str(candidate.get("validator_model") or model or "unresolved")[:256],
        "verdict": str(candidate["verdict"]),
        "findings": [f for f in findings if isinstance(f, dict)],
        "scope_ok": bool(candidate.get("scope_ok", False)),
        "slop_budget_ok": bool(candidate.get("slop_budget_ok", False)),
        "evidence_refs": [str(r) for r in refs if str(r)],
    }
    if not verdict["evidence_refs"]:
        verdict["evidence_refs"] = ["pr-scorecard"]
    try:
        validate_payload(VERDICT_SCHEMA, verdict)
    except ValidationError:  # fail closed on any schema violation
        return None
    return verdict


def run_system2_pr(
    repo: Path,
    config: dict[str, Any],
    *,
    escalated: bool = False,
    risk_hit_flag: bool = False,
    implementer_family: str | None = None,
    task_id: str = "pr",
    state: str = "",
    system2_runner: RunnerFn | None = None,
    route_runner: Callable[[list[str]], str] | None = None,
) -> dict[str, Any] | None:
    """Run the distinct-family validator only when the trigger policy allows it."""
    s2 = config.get("system2") or {}
    if not config.get("enabled") or not s2.get("enabled"):
        return None
    trigger = str(s2.get("trigger", "manual"))
    allowed = (
        trigger == "always"
        or (risk_hit_flag and bool(s2.get("risk_paths")))
        or (trigger == "escalated_only" and escalated)
    )
    if not allowed:
        return None
    model = select_reviewer(
        repo, str(s2.get("pool") or "arch_reviewer"), implementer_family, runner=route_runner
    )
    if not model:
        return None
    prompt = _rubric_prompt(repo, task_id, state)
    runner = system2_runner or default_system2_runner
    try:
        candidate = runner(prompt, model, repo)
    except _JUDGE_ERRORS:  # a throwing runner yields no verdict
        return None
    return normalize_verdict(candidate, model, task_id)


def verdict_score(verdict: dict[str, Any]) -> tuple[float, str]:
    label = str(verdict.get("verdict"))
    status = {"PASS": "PASS", "FAIL": "FAIL", "NEEDS_CHANGES": "WARN"}.get(label, "UNKNOWN")
    return LABEL_SCORE.get(label, 0.0), status


def _anonymized(task_id: str, seed: str) -> dict[str, str]:
    digest = hashlib.sha1(f"{task_id}|{seed}".encode()).hexdigest()
    labels = ["A", "B"]
    random.Random(int(digest, 16)).shuffle(labels)
    return {"candidate_a": labels[0], "candidate_b": labels[1]}


def _choice(payload: dict[str, Any] | None) -> tuple[str, float]:
    if not isinstance(payload, dict):
        return "TIE", 0.0
    raw = payload.get("choice") or payload.get("answer") or payload.get("winner") or "tie"
    label = str(raw).strip().upper()[:3]
    return (label if label in CHOICES else "TIE"), min_confidence(confidences(payload))


def run_compare(
    repo: Path,
    config: dict[str, Any] | None,
    *,
    task_id: str,
    candidate_a: str,
    candidate_b: str,
    seed: str = "",
    post: PostFn | None = None,
    system2_runner: RunnerFn | None = None,
    route_runner: Callable[[list[str]], str] | None = None,
) -> dict[str, Any]:
    """Anonymize A/B via seeded shuffle, choose via JEV then escalate on low confidence."""
    labels = _anonymized(task_id, seed)
    jev = (config or {}).get("jev") or {}
    s2 = (config or {}).get("system2") or {}
    threshold = _clamp(jev.get("confidence_threshold", DEFAULT_CONFIDENCE_THRESHOLD))
    raw = {
        labels["candidate_a"]: redact_text(str(candidate_a)[:MAX_DIFF_CHARS])[0],
        labels["candidate_b"]: redact_text(str(candidate_b)[:MAX_DIFF_CHARS])[0],
    }
    answer: dict[str, Any] = {"winner": "tie", "labels": labels}
    choice, confidence = "", 0.0
    if config and config.get("enabled") and jev.get("enabled"):
        payload = {
            "model": str(jev.get("model") or "jev"),
            "state": json.dumps(raw, sort_keys=True)[:MAX_STATE_CHARS],
            "questions": [{"id": "compare", "kind": "choice"}],
        }
        timeout = max(0.001, float(jev.get("timeout_ms", DEFAULT_TIMEOUT_MS)) / 1000.0)
        try:
            choice, confidence = _choice(
                (post or post_jev)(str(jev.get("endpoint") or ""), payload, {}, timeout)
            )
        except _JUDGE_ERRORS:  # offline means escalate to System-2
            choice, confidence = "TIE", 0.0
    if (not choice or confidence < threshold) and s2.get("enabled"):
        model = select_reviewer(repo, str(s2.get("pool") or "arch_reviewer"), runner=route_runner)
        prompt = (
            f"Blind A/B choice for task {task_id}: A={raw['A'][:2000]}\nB={raw['B'][:2000]}\n"
            'Reply JSON: {"choice": "A"|"B"|"TIE", "confidence": 0..1}. No prose.'
        )
        runner = system2_runner or default_system2_runner
        try:
            candidate = runner(prompt, model or "unresolved", repo)
        except _JUDGE_ERRORS:
            candidate = None
        choice, confidence = _choice(candidate)
        answer["judge_path"] = "escalated_system2"
    else:
        answer["judge_path"] = "jev_confident"
    answer["confidence"] = confidence
    # The chosen label hides whichever candidate it maps back to.
    answer["winner"] = {v: k for k, v in labels.items()}.get(choice, "tie")
    return answer
