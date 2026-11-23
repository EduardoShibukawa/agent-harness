"""Miner and verifier for Dream Loop eval cases."""

import argparse
import json
from pathlib import Path
from typing import Any


def mine_eval_cases(bot_slug: str, repo_path: str) -> list[dict[str, Any]]:
    """Mine eval cases from Gold telemetry (session_signals.parquet).

    Returns a list of {case_id, input, expected_output, pain_score, source}
    for sessions with pain_score >= 0.3 (the pain threshold from bot.yaml).
    """
    repo = Path(repo_path)
    gold = repo / ".storage" / "medallion" / "gold" / "session_signals.parquet"
    if not gold.exists():
        raise FileNotFoundError(f"gold dir missing: {gold}")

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

    ak_content = ak_path.read_text(encoding="utf-8")
    expected = [
        line.strip().removeprefix("expected:").strip()
        for line in ak_content.splitlines()
        if line.strip().startswith("expected:")
    ]
    expected = [e for e in expected if e]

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

    out = repo / ".hkit" / "bots" / bot_slug / "verdict.json"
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
            print(json.dumps({"cases_mined": len(cases), "cases": cases}))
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
