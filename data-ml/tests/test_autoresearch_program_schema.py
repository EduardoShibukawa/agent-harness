"""Schema tests for the autoresearch contract front matter (AH-I011-S01:AC-8)."""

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
