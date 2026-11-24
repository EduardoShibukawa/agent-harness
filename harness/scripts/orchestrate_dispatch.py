# ruff: noqa: F821

# --------------------------------------------------------------------------------------
# check-quotas
# --------------------------------------------------------------------------------------
def _read_quota_payload(args: argparse.Namespace) -> dict[str, Any]:
    if args.live:
        proc = subprocess.run(
            ["orca", "account", "list", "--json"],
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode != 0:
            raise SystemExit(f"error: `orca account list --json` failed: {proc.stderr.strip()}")
        raw = proc.stdout
    elif args.input:
        raw = sys.stdin.read() if args.input == "-" else Path(args.input).read_text(encoding="utf-8")
    else:
        raise SystemExit("error: check-quotas needs --input <json-path|-> or --live")
    try:
        payload = json.loads(raw)
    except json.JSONDecodeError as exc:
        raise SystemExit(f"error: invalid quota JSON: {exc}") from exc
    if not isinstance(payload, dict):
        raise SystemExit("error: quota payload must be a JSON object")
    return payload


def _rate_limits(payload: dict[str, Any]) -> dict[str, Any]:
    result = payload.get("result", payload)
    if isinstance(result, dict) and isinstance(result.get("rateLimits"), dict):
        return result["rateLimits"]
    if isinstance(payload.get("rateLimits"), dict):
        return payload["rateLimits"]
    raise SystemExit("error: quota payload has no `result.rateLimits` object")


def _used_percent(entry: Any) -> float | None:
    if isinstance(entry, dict):
        value = entry.get("usedPercent")
        if isinstance(value, (int, float)):
            return float(value)
    return None


def _bucket_used(bucket: dict[str, Any]) -> float | None:
    value = bucket.get("usedPercent")
    return float(value) if isinstance(value, (int, float)) else None


def analyse_quotas(payload: dict[str, Any], threshold: float) -> dict[str, Any]:
    rate_limits = _rate_limits(payload)
    warnings: list[str] = []
    providers: dict[str, dict[str, Any]] = {}

    for provider in sorted(rate_limits):
        data = rate_limits[provider]
        if not isinstance(data, dict) or "provider" not in data:
            continue
        status = str(data.get("status") or "unknown")
        windows: dict[str, float] = {}
        for window_name in ("session", "weekly", "monthly", "fableWeekly"):
            used = _used_percent(data.get(window_name))
            if used is not None:
                windows[window_name] = used
        buckets: list[dict[str, Any]] = []
        for raw_bucket in data.get("buckets") or []:
            if not isinstance(raw_bucket, dict):
                continue
            used = _bucket_used(raw_bucket)
            if used is None:
                continue
            bucket = {
                "name": raw_bucket.get("name"),
                "group": raw_bucket.get("group") or raw_bucket.get("name"),
                "usedPercent": used,
                "windowMinutes": raw_bucket.get("windowMinutes"),
                "blocked": used >= threshold,
            }
            buckets.append(bucket)
            if bucket["blocked"]:
                warnings.append(
                    f"{provider} bucket {bucket['name']!r} at {used:g}% >= threshold {threshold:g}% — blocked"
                )

        # Bucket groups share one upstream quota window: a provider whose 5-hour window is
        # exhausted must not be recommended on the strength of a lower-usage weekly window.
        blocked_groups = {bucket["group"] for bucket in buckets if bucket["blocked"]}
        for bucket in buckets:
            if bucket["group"] in blocked_groups:
                bucket["blocked"] = True
                bucket["group_blocked"] = True
        for group in sorted(str(group) for group in blocked_groups):
            warnings.append(
                f"{provider} bucket group {group!r} blocked: at least one window is at/above threshold {threshold:g}%"
            )
        if status != "ok":
            warnings.append(f"{provider} status is {status!r} (not ok) — blocked")
        if not buckets:
            for window_name, used in windows.items():
                if used >= threshold:
                    warnings.append(f"{provider} {window_name} at {used:g}% >= threshold {threshold:g}% — blocked")

        providers[provider] = {
            "provider": provider,
            "status": status,
            "windows": windows,
            "buckets": buckets,
            "blocked": status != "ok" or any(used >= threshold for used in windows.values()),
        }

    candidates: list[dict[str, Any]] = []

    for provider in VALIDATOR_PREFERENCE:
        data = rate_limits.get(provider)
        if not isinstance(data, dict):
            candidates.append(
                {
                    "provider": provider,
                    "family": None,
                    "available": False,
                    "reasons": ["provider missing from quota snapshot"],
                    "buckets": [],
                }
            )
            continue
        status = str(data.get("status") or "unknown")
        provider_report = providers.get(provider, {})
        reasons: list[str] = []
        if status != "ok":
            reasons.append(f"status {status!r} != 'ok'")

        if provider == "antigravity":
            gemini_buckets = [
                bucket
                for bucket in provider_report.get("buckets", [])
                if "gemini models" in str(bucket.get("group", "")).lower()
            ]
            if gemini_buckets:
                usable = [
                    bucket for bucket in gemini_buckets if not bucket["blocked"] and not bucket.get("group_blocked")
                ]
                if usable:
                    best = min(usable, key=lambda bucket: bucket["usedPercent"])
                    candidates.append(
                        {
                            "provider": "antigravity",
                            "family": "gemini",
                            "available": status == "ok",
                            "reasons": reasons or [f"{best['name']} at {best['usedPercent']:g}%"],
                            "bucket": best["name"],
                            "buckets": provider_report.get("buckets", []),
                        }
                    )
                    continue
                reasons.append("all Gemini Models buckets are at/above threshold")
            else:
                windows = provider_report.get("windows", {})
                if windows and all(used < threshold for used in windows.values()):
                    candidates.append(
                        {
                            "provider": "antigravity",
                            "family": "gemini",
                            "available": status == "ok",
                            "reasons": reasons or ["provider session/weekly below threshold"],
                            "bucket": None,
                            "buckets": provider_report.get("buckets", []),
                        }
                    )
                    continue
                reasons.append("no usable Gemini bucket")
            candidates.append(
                {
                    "provider": "antigravity",
                    "family": "gemini",
                    "available": False,
                    "reasons": reasons,
                    "bucket": None,
                    "buckets": provider_report.get("buckets", []),
                }
            )
            continue

        family = "claude" if provider == "claude" else "codex"
        windows = provider_report.get("windows", {})
        if status == "ok" and windows and all(used < threshold for used in windows.values()):
            candidates.append(
                {
                    "provider": provider,
                    "family": family,
                    "available": True,
                    "reasons": [f"status ok; max window {max(windows.values()):g}% < {threshold:g}%"],
                    "bucket": None,
                    "buckets": provider_report.get("buckets", []),
                }
            )
        else:
            if windows and any(used >= threshold for used in windows.values()):
                reasons.append(
                    f"window {max(windows, key=lambda name: windows[name])} at "
                    f"{max(windows.values()):g}% >= {threshold:g}%"
                )
            if not windows and status == "ok":
                reasons.append("no usage windows reported")
            candidates.append(
                {
                    "provider": provider,
                    "family": family,
                    "available": False,
                    "reasons": reasons or ["blocked"],
                    "bucket": None,
                    "buckets": provider_report.get("buckets", []),
                }
            )

    chosen = next((candidate for candidate in candidates if candidate["available"]), None)
    if chosen is None:
        warnings.append("no cross-model validator provider is available below the quota threshold")

    recommendation = {
        "ok": True,
        "threshold": threshold,
        "primary": {
            "agent": PRIMARY_AGENT,
            "model": PRIMARY_MODEL,
            "cost": PRIMARY_COST,
            "recommended_for": ["implementation", "verify-and-merge"],
            "invariants": list(PRIMARY_INVARIANTS),
        },
        "validator": chosen,
        "candidates": candidates,
        "providers": providers,
        "warnings": warnings,
    }
    return recommendation


def _print_quota_text(recommendation: dict[str, Any]) -> None:
    primary = recommendation["primary"]
    print(f"PRIMARY (implementation + verify-and-merge): {primary['agent']} — {primary['model']} ({primary['cost']})")
    for invariant in primary["invariants"]:
        print(f"  invariant: {invariant}")
    print()
    print(f"CROSS-MODEL VALIDATOR (threshold {recommendation['threshold']:g}%):")
    for candidate in recommendation["candidates"]:
        state = "AVAILABLE" if candidate["available"] else "BLOCKED"
        family = candidate.get("family") or "-"
        detail = "; ".join(candidate.get("reasons", []))
        print(f"  {candidate['provider']} [{family}] -> {state}: {detail}")
    if recommendation["validator"]:
        chosen = recommendation["validator"]
        print(
            f"\nRecommended validator: {chosen['provider']} ({chosen['family']}) — {chosen.get('bucket') or 'session'}"
        )
    else:
        print("\nRecommended validator: NONE — all cross-model families are at/above threshold")
    for warning in recommendation["warnings"]:
        print(f"warning: {warning}")


def cmd_check_quotas(args: argparse.Namespace) -> int:
    payload = _read_quota_payload(args)
    recommendation = analyse_quotas(payload, float(args.threshold))
    if args.json:
        print(json.dumps(recommendation, indent=2, sort_keys=True))
    else:
        _print_quota_text(recommendation)
    return 0 if recommendation["validator"] else 1


# --------------------------------------------------------------------------------------
# render-brief
# --------------------------------------------------------------------------------------
def _bullets(items: list[Any], empty: str = "_(none)_") -> str:
    if not items:
        return empty
    return "\n".join(f"- `{item}`" for item in items)


def render_brief(plan: dict[str, Any], worker: dict[str, Any], wave_id: str) -> str:
    worker_id = worker.get("id")
    role = worker.get("role")
    agent = worker.get("agent")
    model = worker.get("model") or "(agent default)"
    owns = worker.get("owns") or []
    forbids = worker.get("forbids") or []
    oracle = worker.get("oracle") or []
    name = plan.get("name")
    base_ref = plan.get("base_ref", "main")
    forbidden_line = (
        "`data/` is **read-only** for every worker (`ATR-D01`): never create, edit, or delete anything "
        "under `data/`. Derived artifacts belong in `.storage/`."
    )

    lines: list[str] = [
        f"# Worker Brief — {worker_id}",
        "",
        f"- **Plan:** `{name}`",
        f"- **Task / Worker ID:** `{worker_id}`",
        f"- **Wave ID:** `{wave_id}`",
        f"- **Role:** `{role}`",
        f"- **Agent:** `{agent}`",
        f"- **Model:** `{model}`",
        f"- **Base ref:** `{base_ref}`",
        "",
        "## Ownership — `owns` (only these paths may change)",
        "",
        _bullets(owns, "_(read-only worker: change no files)_"),
        "",
        "## Forbidden — `forbids`",
        "",
        _bullets(forbids),
        "",
        forbidden_line,
        "",
        "## Verification Oracle (must pass, in this order)",
        "",
        "```bash",
        *oracle,
        "```",
        "",
        "## Commit Rule",
        "",
        f"- Commit cleanly on this worktree branch (base `{base_ref}`) with a Conventional Commit message.",
        "- **NEVER** pass `--no-verify` (and never `-n`): hooks and pre-merge gates must run and pass.",
        "- `git status` must show only your owned files changed after the commit.",
        "",
        "## Completion — mandatory `worker_done`",
        "",
        "Send exactly one completion message with `--outcome succeeded` only when the oracle above passed:",
        "",
        "```bash",
        "orca orchestration send --from orca_session_id:<your-session-id> --type worker_done \\",
        '  --subject "<short status>" --body "<what you did; what you found; what is left>" \\',
        "  --task-id <task-id> --dispatch-id <dispatch-id> --outcome succeeded",
        "```",
        "",
        "Include the exact oracle command outputs and the commit SHA in the body. If blocked, escalate instead.",
        "",
    ]

    if role == "validator":
        lines += [
            "## Independent Evaluator Obligations — `harness/skills/review/SKILL.md`",
            "",
            "You are a fresh, independent, cross-model validator. You did not write this code.",
            "",
            "1. **Zero source-grep** — never approve or reject based on source-text `grep`.",
            "2. **Behavioral evidence** — run the oracle plus `harness/scripts/verify.py --fast` / `--browser`,",
            "   `harness/scripts/statechart.py`, invariant tests, and inspect real exit codes, DOM events,",
            "   HTTP responses and SQLite ledger triggers.",
            "3. **`cross_phase_contract_mismatch` check** — explicitly verify that an earlier phase's",
            "   contract (schema, API shape, CSS tokens, ledger columns, routing Frame) still matches",
            "   the later phase that consumes it; report any mismatch as a blocking finding.",
            "4. **Trust-loop ledger** — confirm `harness/scripts/reflect.py check` passes and any new defect",
            "   class is promoted to a deterministic test/lint rule in",
            "   `harness/governance/feedback_ledger.jsonl`.",
            "5. **Non-negotiables** — `data/` unmodified (`ATR-D01`), zero hardcoded secrets, strict",
            "   `X-Customer-Id` tenant isolation, append-only SQLite WAL ledgers, mandatory HITL approval.",
            "",
            "Report a verdict (`APPROVE` / `REQUEST_CHANGES`) with the evidence you executed, then `worker_done`.",
            "",
        ]

    lines += [
        "## First Step",
        "",
        "If `.venv/bin/python` does not exist, run `make sync` before anything else.",
        "",
    ]
    return "\n".join(lines)


def cmd_render_brief(args: argparse.Namespace) -> int:
    plan = load_plan(args.plan)
    found: tuple[str, dict[str, Any]] | None = None
    for wave_id, _wave, worker in _iter_workers(plan):
        if worker.get("id") == args.worker:
            found = (wave_id, worker)
            break
    if found is None:
        raise SystemExit(f"error: worker {args.worker!r} not found in plan {plan.get('name')!r}")
    wave_id, worker = found
    print(render_brief(plan, worker, wave_id))
    return 0


# --------------------------------------------------------------------------------------
# CLI
# --------------------------------------------------------------------------------------
def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="orchestrate",
        description="Official Wave Orchestration protocol: disjoint ownership, quota-aware routing, "
        "cross-model validation, and worker briefs.",
    )
    subparsers = parser.add_subparsers(dest="command", required=True)

    validate = subparsers.add_parser("validate-plan", help="validate a Wave Plan JSON")
    validate.add_argument("plan", help="path to the Wave Plan JSON")
    validate.add_argument("--json", action="store_true", help="emit machine-readable JSON")
    validate.set_defaults(func=cmd_validate_plan)

    diff = subparsers.add_parser("check-diff", help="check a worker's changed files against `owns`")
    diff.add_argument("--plan", required=True, help="path to the Wave Plan JSON")
    diff.add_argument("--worker", required=True, help="worker id to check")
    diff.add_argument("--base", default=None, help="git base ref (defaults to the plan's base_ref)")
    diff.add_argument(
        "--files",
        nargs="+",
        default=None,
        help="explicit changed files (deterministic mode; bypasses git)",
    )
    diff.add_argument("--json", action="store_true", help="emit machine-readable JSON")
    diff.set_defaults(func=cmd_check_diff)

    quotas = subparsers.add_parser("check-quotas", help="quota-aware routing recommendation")
    source = quotas.add_mutually_exclusive_group(required=True)
    source.add_argument("--input", default=None, help="quota JSON path, or - for stdin")
    source.add_argument("--live", action="store_true", help="invoke `orca account list --json`")
    quotas.add_argument("--threshold", type=float, default=90.0, help="blocking usedPercent threshold (default 90)")
    quotas.add_argument("--json", action="store_true", help="emit machine-readable JSON")
    quotas.set_defaults(func=cmd_check_quotas)

    brief = subparsers.add_parser("render-brief", help="render a worker/validator Markdown brief")
    brief.add_argument("--plan", required=True, help="path to the Wave Plan JSON")
    brief.add_argument("--worker", required=True, help="worker id")
    brief.set_defaults(func=cmd_render_brief)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    return int(args.func(args))


if __name__ == "__main__":
    sys.exit(main())
