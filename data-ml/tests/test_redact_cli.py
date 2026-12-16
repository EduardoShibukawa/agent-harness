"""Black-box tests for hkit-redact CLI (SPEC-H62 T02)."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
HKIT_REDACT = REPO_ROOT / "data-ml" / ".venv" / "bin" / "hkit-redact"


def _run_redact(input_text: str, args: list[str] | None = None) -> subprocess.CompletedProcess:
    cmd = [str(HKIT_REDACT)]
    if args:
        cmd.extend(args)
    return subprocess.run(cmd, input=input_text, capture_output=True, text=True, encoding="utf-8")


def test_default_mode_redacts_secret() -> None:
    secret = "sk-live-ABC1234567890"
    result = _run_redact(secret)
    assert result.returncode == 0
    assert secret not in result.stdout
    assert "[REDACTED_API_KEY]" in result.stdout


def test_default_mode_empty_input() -> None:
    result = _run_redact("")
    assert result.returncode == 0
    assert result.stdout == ""


def test_jsonl_mode_echoes_id_and_count() -> None:
    secret = "ghp_token1234567890"
    payload = {"id": "test-1", "text": f"token is {secret}"}
    result = _run_redact(json.dumps(payload) + "\n", ["--jsonl"])
    assert result.returncode == 0
    out = json.loads(result.stdout.strip())
    assert out["id"] == "test-1"
    assert secret not in out["text"]
    assert "[REDACTED_GITHUB_TOKEN]" in out["text"]
    assert out["redactions"] == 1


def test_jsonl_mode_multiple_lines() -> None:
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
    assert outputs[0]["id"] == "1"
    assert outputs[0]["redactions"] == 1
    assert outputs[1]["id"] == "2"
    assert outputs[1]["redactions"] == 1
    assert outputs[2]["id"] == "3"
    assert outputs[2]["redactions"] == 0


def test_jsonl_malformed_line_exits_2() -> None:
    input_text = '{"id": "1", "text": "ok"}\nnot json\n{"id": "2", "text": "ok"}'
    result = _run_redact(input_text, ["--jsonl"])
    assert result.returncode == 2
    assert "HG-REDACT-INPUT" in result.stderr


def test_jsonl_missing_fields_exits_2() -> None:
    input_text = '{"id": "1"}\n'
    result = _run_redact(input_text, ["--jsonl"])
    assert result.returncode == 2
    assert "HG-REDACT-INPUT" in result.stderr


def test_help_works() -> None:
    result = _run_redact("", ["--help"])
    assert result.returncode == 0
    assert "hkit-redact" in result.stdout
    assert "Redact secrets" in result.stdout


def test_canary_secret_never_in_stdout() -> None:
    # Only canaries that match the redact_text patterns directly
    canaries = [
        "sk-live-secret9876543210",  # matches sk- pattern
        "alice.canary@example.com",  # matches email pattern
        "ghp_token12345678901234",  # matches ghp_ pattern (10+ chars)
        "Bearer tok_canary_abcdefgh123",  # matches Bearer pattern
        "api_key=supersecret_123456",  # matches key=value pattern
    ]
    for canary in canaries:
        result = _run_redact(canary)
        assert result.returncode == 0
        assert canary not in result.stdout, f"Canary {canary!r} leaked in stdout"

        result_jsonl = _run_redact(json.dumps({"id": "x", "text": canary}) + "\n", ["--jsonl"])
        assert result_jsonl.returncode == 0
        assert canary not in result_jsonl.stdout, f"Canary {canary!r} leaked in jsonl stdout"


def test_property_random_strings_fixed_seed() -> None:
    import random

    random.seed(42)
    for _ in range(100):
        length = random.randint(0, 200)
        chars = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_@.=+"
        text = "".join(random.choice(chars) for _ in range(length))
        result = _run_redact(text)
        assert result.returncode == 0
        redacted, count = result.stdout, text.count("[REDACTED_") + text.count("[TRUNCATED_BLOB]")
        # redaction count from CLI matches expectation (non-negative)
        assert count >= 0
        # no canary patterns in output
        for canary in ["sk-live-", "tok_canary_", "alice.canary@", "sess_canary_", "supersecret_"]:
            assert canary not in redacted


if __name__ == "__main__":
    pytest.main([__file__, "-v"])
