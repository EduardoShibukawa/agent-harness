"""Miner and verifier for Dream Loop eval cases."""

import argparse
import json
from pathlib import Path
from typing import Any


def mine_eval_cases(bot_slug: str, repo_path: str) -> list[dict[str, Any]]:
    """Mine eval cases from Gold telemetry (stub: returns empty list)."""
    repo = Path(repo_path)
    gold = repo / ".storage" / "medallion" / "gold" / "projects" / "agent-harness"
    if not gold.exists():
        raise FileNotFoundError(f"gold dir missing: {gold}")
    # Stub: no DuckDB dependency required; return empty list.
    return []


def verify_eval(bot_slug: str, repo_path: str, answer_key: str) -> dict[str, Any]:
    """Run dreamer on answer-key inputs and emit verdict."""
    repo = Path(repo_path)
    ak_path = Path(answer_key)
    if not ak_path.is_absolute():
        ak_path = repo / ak_path
    if not ak_path.exists():
        raise FileNotFoundError(f"answer-key missing: {ak_path}")
    verdict = {"bot": bot_slug, "cases": [], "pass_rate": 0.0}
    # Write verdict.json next to bot dir.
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
