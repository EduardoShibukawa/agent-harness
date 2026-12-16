# SPEC-H62:AC-2
"""Black-box tests for hkit-redact CLI (SPEC-H62 T02)."""

from __future__ import annotations

import json
import subprocess
import sys

import pytest

from hkit_data.medallion import redact_text


def _run_redact(input_text: str, args: list[str] | None = None) -> subprocess.CompletedProcess:
    cmd = [sys.executable, "-m", "hkit_data.redact_cli"]
    if args:
        cmd.extend(args)
    return subprocess.run(cmd, input=input_text, capture_output=True, text=True, encoding="utf-8")


@pytest.mark.parametrize(
    "canary",
    [
        "sk-live-secret9876543210",  # matches sk- pattern
        "alice.canary@example.com",  # matches email pattern
        "ghp_token12345678901234",  # matches ghp_ pattern (10+ chars)
        "Bearer tok_canary_abcdefgh123",  # matches Bearer pattern
        "api_key=supersecret_123456",  # matches key=value pattern
    ],
)
def test_canary_secrets_absent_in_both_modes(canary: str) -> None:
    result = _run_redact(canary)
    assert result.returncode == 0
    assert canary not in result.stdout

    result_jsonl = _run_redact(json.dumps({"id": "x", "text": canary}) + "\n", ["--jsonl"])
    assert result_jsonl.returncode == 0
    assert canary not in result_jsonl.stdout


def test_jsonl_multi_line_ids_and_counts() -> None:
    lines = [
        json.dumps({"id": "1", "text": "sk-live-ABC1234567890"}),
        json.dumps({"id": "2", "text": "ghp_token1234567890"}),
        json.dumps({"id": "3", "text": "no secret here"}),
    ]
    input_text = "\n".join(lines) + "\n"
    result = _run_redact(input_text, ["--jsonl"])
    assert result.returncode == 0
    outputs = [json.loads(line) for line in result.stdout.strip().split("\n")]
    assert len(outputs) == 3
    assert [o["id"] for o in outputs] == ["1", "2", "3"]
    assert [o["redactions"] for o in outputs] == [1, 1, 0]


@pytest.mark.parametrize(
    "bad_input",
    [
        '{"id": "1", "text": "ok"}\nnot json\n',
        '{"id": "1"}\n',
        '"just-a-string"\n',
        "[1, 2, 3]\n",
    ],
)
def test_bad_jsonl_exits_2(bad_input: str) -> None:
    result = _run_redact(bad_input, ["--jsonl"])
    assert result.returncode == 2
    assert "HG-REDACT-INPUT" in result.stderr


def test_property_conformance_fixed_seed() -> None:
    import random

    random.seed(42)
    lines = []
    expected = []
    for i in range(20):
        length = random.randint(0, 200)
        chars = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_@.=+"
        text = "".join(random.choice(chars) for _ in range(length))
        lines.append(json.dumps({"id": str(i), "text": text}))
        expected.append(redact_text(text))
    input_text = "\n".join(lines) + "\n"

    result = _run_redact(input_text, ["--jsonl"])
    assert result.returncode == 0
    outputs = [json.loads(line) for line in result.stdout.strip().split("\n")]
    assert len(outputs) == 20
    for out, exp in zip(outputs, expected, strict=False):
        assert out["text"] == exp[0]
        assert out["redactions"] == exp[1]
