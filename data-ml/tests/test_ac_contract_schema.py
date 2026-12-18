"""Contract tests for the AC contract schema (SPEC-H66:AC-1)."""

from __future__ import annotations

import json
from pathlib import Path

import jsonschema
import pytest

from hkit_data.verify_common import validate_payload

REPO_ROOT = Path(__file__).resolve().parents[2]
FIXTURE_DIR = REPO_ROOT / "data-ml" / "tests" / "fixtures" / "ac_contract"


# SPEC-H66:AC-1
def test_valid_fixture_passes() -> None:
    valid = json.loads((FIXTURE_DIR / "valid.json").read_text(encoding="utf-8"))
    validate_payload("ac_contract.schema.json", valid)


# SPEC-H66:AC-1
@pytest.mark.parametrize(
    "mutation",
    [
        {"drop_oracle": True},  # drop required field
        {"recipe": ""},  # empty minLength string
        {"kind": "not_a_kind"},  # bad enum
        {"id": "AC-X"},  # bad pattern
        {"extra": "not allowed"},  # additionalProperties false
    ],
    ids=["drop-oracle", "empty-recipe", "bad-kind", "bad-id-pattern", "extra-key"],
)
def test_invalid_mutations_fail(mutation: dict) -> None:
    valid = json.loads((FIXTURE_DIR / "valid.json").read_text(encoding="utf-8"))
    if mutation.get("drop_oracle"):
        invalid = {k: v for k, v in valid.items() if k != "oracle"}
    else:
        invalid = {**valid, **mutation}
    with pytest.raises(jsonschema.ValidationError):
        validate_payload("ac_contract.schema.json", invalid)


# SPEC-H66:AC-1
def test_invalid_vague_fixture_fails() -> None:
    invalid = json.loads((FIXTURE_DIR / "invalid_vague.json").read_text(encoding="utf-8"))
    with pytest.raises(jsonschema.ValidationError):
        validate_payload("ac_contract.schema.json", invalid)
