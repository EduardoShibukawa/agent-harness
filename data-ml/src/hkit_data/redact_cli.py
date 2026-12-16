# SPEC-H62:AC-2
"""CLI for text redaction using hkit_data.medallion.redact_text."""

from __future__ import annotations

import argparse
import json
import sys

from hkit_data.medallion import redact_text


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="hkit-redact", description="Redact secrets from text")
    parser.add_argument(
        "--jsonl",
        action="store_true",
        help="Process JSONL input: one object per line with 'id' and 'text' fields",
    )
    args = parser.parse_args(argv)

    if args.jsonl:
        return _jsonl_mode()
    return _default_mode()


def _default_mode() -> int:
    text = sys.stdin.read()
    redacted, _ = redact_text(text)
    sys.stdout.write(redacted)
    return 0


def _jsonl_mode() -> int:
    for line_num, line in enumerate(sys.stdin, 1):
        line = line.rstrip("\n")
        if not line:
            continue
        try:
            obj = json.loads(line)
        except json.JSONDecodeError:
            sys.stderr.write(f"HG-REDACT-INPUT: malformed JSON at line {line_num}\n")
            return 2

        if not isinstance(obj, dict):
            sys.stderr.write(f"HG-REDACT-INPUT: not an object at line {line_num}\n")
            return 2

        if "id" not in obj or "text" not in obj:
            sys.stderr.write(f"HG-REDACT-INPUT: missing 'id' or 'text' at line {line_num}\n")
            return 2

        redacted, count = redact_text(obj["text"])
        out_obj = {"id": obj["id"], "text": redacted, "redactions": count}
        sys.stdout.write(json.dumps(out_obj, ensure_ascii=False) + "\n")
        sys.stdout.flush()
    return 0


if __name__ == "__main__":
    sys.exit(main())
