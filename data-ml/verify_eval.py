"""Miner and verifier for Dream Loop eval cases."""

import argparse
import json
import re
from pathlib import Path
from typing import Any

FALLBACK_GOLD = Path(".storage/medallion/gold/session_signals.parquet")
PROJECT_GOLD_GLOB = ".storage/medallion/projects/*/gold/session_signals.parquet"


def project_name(repo: Path) -> str:
    """Read `project_name:` from harness.yaml with a minimal line scan."""
    harness = repo / "harness.yaml"
    if not harness.exists():
        return ""
    for line in harness.read_text(encoding="utf-8").splitlines():
        stripped = line.strip()
        if not stripped.startswith("project_name:"):
            continue
        value = stripped.split(":", 1)[1].split("#", 1)[0].strip().strip("\"'")
        return value
    return ""


def resolve_gold_path(repo: Path) -> Path | None:
    """Resolve session_signals.parquet: project path, scan, legacy fallback."""
    project = project_name(repo)
    if project:
        safe = re.sub(r"[^A-Za-z0-9._-]", "-", project)
        candidate = repo / ".storage/medallion/projects" / safe / "gold" / "session_signals.parquet"
        if candidate.exists():
            return candidate
    matches = sorted(repo.glob(PROJECT_GOLD_GLOB))
    if matches:
        return matches[0]
    fallback = repo / FALLBACK_GOLD
    if fallback.exists():
        return fallback
    return None


def expected_markers(content: str) -> list[str]:
    """Extract non-empty `expected:` markers from answer-key text."""
    markers = []
    for line in content.splitlines():
        stripped = line.strip()
        if stripped.startswith("expected:"):
            marker = stripped.removeprefix("expected:").strip()
            if marker:
                markers.append(marker)
    return markers


def mine_eval_cases(bot_slug: str, repo_path: str) -> list[dict[str, Any]]:
    """Mine eval cases from Gold telemetry (session_signals.parquet).

    Returns a list of {case_id, input, expected_output, pain_score, source}
    for sessions with pain_score >= 0.3 (the pain threshold from bot.yaml).
    """
    repo = Path(repo_path)
    gold = resolve_gold_path(repo)
    if gold is None:
        raise FileNotFoundError(f"gold session_signals.parquet missing under: {repo}")

    import duckdb

    con = duckdb.connect()
    rows = con.execute(
        f"SELECT record_id, title, content_redacted, pain_score, agent, model "
        f'FROM "{gold}" WHERE pain_score >= 0.3 ORDER BY pain_score DESC LIMIT 50'
    ).fetchall()

    cases: list[dict[str, Any]] = []
    for record_id, title, content, pain_score, agent, model in rows:
        cases.append(
            {
                "case_id": f"{bot_slug}:{record_id}",
                "input": title or "",
                "expected_output": content or "",
                "pain_score": float(pain_score) if pain_score is not None else 0.0,
                "source": "session_signals.parquet",
                "agent": agent or "",
                "model": model or "",
            }
        )
    return cases


def append_expected_cases(bot_slug: str, repo_path: str, cases: list[dict[str, Any]]) -> int:
    """Append `expected:` markers for mined cases to answer-key.md, deduped.

    Returns the number of markers actually appended.
    """
    repo = Path(repo_path)
    ak_path = repo / ".hkit" / "bots" / bot_slug / "answer-key.md"
    ak_path.parent.mkdir(parents=True, exist_ok=True)
    existing = ak_path.read_text(encoding="utf-8") if ak_path.exists() else ""
    seen = set(expected_markers(existing))

    additions: list[str] = []
    for case in cases:
        marker = str(case.get("case_id") or "").strip()
        if not marker or marker in seen:
            continue
        seen.add(marker)
        additions.append(f"expected: {marker}")

    if additions:
        separator = "" if not existing or existing.endswith("\n") else "\n"
        with ak_path.open("a", encoding="utf-8") as handle:
            handle.write(separator + "\n".join(additions) + "\n")
    return len(additions)


def verify_eval(bot_slug: str, repo_path: str, answer_key: str) -> dict[str, Any]:
    """Run dreamer on answer-key inputs and emit verdict.

    Reads answer-key.md, extracts `expected:` markers, and checks whether the
    dreamer output (outputs/output.md) contains each marker. Emits a verdict
    with real pass_rate.
    """
    repo = Path(repo_path)
    ak_path = Path(answer_key)
    if not ak_path.is_absolute():
        ak_path = repo / ak_path
    if not ak_path.exists():
        raise FileNotFoundError(f"answer-key missing: {ak_path}")

    expected = expected_markers(ak_path.read_text(encoding="utf-8"))

    bot_dir = repo / ".hkit" / "bots" / bot_slug
    output_path = bot_dir / "outputs" / "output.md"
    output_content = output_path.read_text(encoding="utf-8") if output_path.exists() else ""

    cases: list[dict[str, Any]] = []
    matched = 0
    for i, marker in enumerate(expected):
        hit = marker in output_content
        if hit:
            matched += 1
        cases.append(
            {
                "case_id": f"{bot_slug}:case-{i}",
                "expected": marker,
                "matched": hit,
            }
        )

    pass_rate = (matched / len(expected)) if expected else 0.0
    verdict = {
        "bot": bot_slug,
        "cases": cases,
        "pass_rate": pass_rate,
        "expected_count": len(expected),
        "matched_count": matched,
    }

    out = bot_dir / "verdict.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(verdict, indent=2))
    return verdict


def main() -> int:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_mine = sub.add_parser("mine")
    p_mine.add_argument("--bot", required=True)
    p_mine.add_argument("--repo", required=True)

    p_verify = sub.add_parser("verify")
    p_verify.add_argument("--bot", required=True)
    p_verify.add_argument("--repo", required=True)
    p_verify.add_argument("--answer-key", required=True)

    args = parser.parse_args()
    if args.cmd == "mine":
        try:
            cases = mine_eval_cases(args.bot, args.repo)
            appended = append_expected_cases(args.bot, args.repo, cases)
            print(
                json.dumps({"cases_mined": len(cases), "cases_appended": appended, "cases": cases})
            )
            return 0
        except FileNotFoundError as e:
            print(str(e), flush=True)
            return 1
    if args.cmd == "verify":
        try:
            v = verify_eval(args.bot, args.repo, args.answer_key)
            print(json.dumps(v))
            return 0
        except FileNotFoundError as e:
            print(str(e), flush=True)
            return 1
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
