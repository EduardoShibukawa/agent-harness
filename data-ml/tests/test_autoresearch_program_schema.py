"""Schema tests for the autoresearch contract front matter (AH-I011-S01:AC-8, AH-I011-S02)."""

from __future__ import annotations

from pathlib import Path

import jsonschema
import pytest
import yaml

from hkit_data.verify_common import validate_payload

FIXTURE = Path(__file__).resolve().parents[2] / "tests" / "fixtures" / "autoresearch"
SCHEMA = "autoresearch_program.schema.json"


def front_matter(path: Path) -> dict:
    text = path.read_text(encoding="utf-8")
    assert text.startswith("---\n"), path
    return yaml.safe_load(text.split("\n---\n", 1)[0].removeprefix("---\n"))


# AH-I011-S01:AC-8
def test_fixture_contract_is_accepted() -> None:
    validate_payload(SCHEMA, front_matter(FIXTURE / "repo" / "program.md"))


# AH-I011-S01:AC-8
@pytest.mark.parametrize("name", ["bad-unknown-key.md", "bad-target-frozen.md"])
def test_invalid_contracts_are_rejected(name: str) -> None:
    with pytest.raises(jsonschema.ValidationError):
        validate_payload(SCHEMA, front_matter(FIXTURE / name))


# AH-I011-S02:AC-1 (the context cap depends on the prompt, so only `check` can reject it)
@pytest.mark.parametrize("name", ["program-llm.md", "bad-context-cap.md"])
def test_proposer_contract_is_accepted(name: str) -> None:
    validate_payload(SCHEMA, front_matter(FIXTURE / "proposer" / name))


# AH-I011-S02:AC-1
def test_remote_proposer_is_rejected() -> None:
    with pytest.raises(jsonschema.ValidationError, match="base_url|api.example.com"):
        validate_payload(SCHEMA, front_matter(FIXTURE / "proposer" / "bad-remote-host.md"))


# AH-I011-S02:AC-1
@pytest.mark.parametrize(
    "proposer", [{"kind": "openai_compatible"}, {"base_url": "http://localhost:1/v1"}]
)
def test_proposer_fields_go_with_their_kind(proposer: dict) -> None:
    contract = front_matter(FIXTURE / "repo" / "program.md")
    validate_payload(SCHEMA, contract | {"proposer": {"kind": "patches"}})
    with pytest.raises(jsonschema.ValidationError):
        validate_payload(SCHEMA, contract | {"proposer": proposer})
