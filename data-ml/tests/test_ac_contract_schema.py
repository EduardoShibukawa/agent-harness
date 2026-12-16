"""Contract tests for the AC contract schema (SPEC-H66 AC-1)."""

from __future__ import annotations

import json
from pathlib import Path

import jsonschema
import pytest

from hkit_data.verify_common import validate_payload

REPO_ROOT = Path(__file__).resolve().parents[2]
FIXTURE_DIR = REPO_ROOT / "data-ml" / "tests" / "fixtures" / "ac_contract"


def test_valid_ac_passes() -> None:
    valid = json.loads((FIXTURE_DIR / "valid.json").read_text(encoding="utf-8"))
    validate_payload("ac_contract.schema.json", valid)


def test_missing_oracle_fails() -> None:
    valid = json.loads((FIXTURE_DIR / "valid.json").read_text(encoding="utf-8"))
    invalid = {k: v for k, v in valid.items() if k != "oracle"}
    with pytest.raises(jsonschema.ValidationError):
        validate_payload("ac_contract.schema.json", invalid)


def test_unknown_key_fails() -> None:
    invalid = json.loads((FIXTURE_DIR / "invalid_vague.json").read_text(encoding="utf-8"))
    with pytest.raises(jsonschema.ValidationError):
        validate_payload("ac_contract.schema.json", invalid)


def test_bad_kind_enum_fails() -> None:
    valid = json.loads((FIXTURE_DIR / "valid.json").read_text(encoding="utf-8"))
    invalid = {**valid, "kind": "not_a_kind"}
    with pytest.raises(jsonschema.ValidationError):
        validate_payload("ac_contract.schema.json", invalid)


def test_empty_recipe_fails() -> None:
    valid = json.loads((FIXTURE_DIR / "valid.json").read_text(encoding="utf-8"))
    invalid = {**valid, "recipe": ""}
    with pytest.raises(jsonschema.ValidationError):
        validate_payload("ac_contract.schema.json", invalid)


def test_id_pattern_rejects_non_numeric() -> None:
    valid = json.loads((FIXTURE_DIR / "valid.json").read_text(encoding="utf-8"))
    invalid = {**valid, "id": "AC-X"}
    with pytest.raises(jsonschema.ValidationError):
        validate_payload("ac_contract.schema.json", invalid)


def test_id_pattern_rejects_empty() -> None:
    valid = json.loads((FIXTURE_DIR / "valid.json").read_text(encoding="utf-8"))
    invalid = {**valid, "id": ""}
    with pytest.raises(jsonschema.ValidationError):
        validate_payload("ac_contract.schema.json", invalid)


def test_missing_required_field_fails() -> None:
    valid = json.loads((FIXTURE_DIR / "valid.json").read_text(encoding="utf-8"))
    for field in [
        "id",
        "statement",
        "kind",
        "given",
        "when",
        "then",
        "recipe",
        "oracle",
        "evidence",
        "risk_class",
        "milestone",
        "independent_verifier",
    ]:
        invalid = {k: v for k, v in valid.items() if k != field}
        with pytest.raises(jsonschema.ValidationError):
            validate_payload("ac_contract.schema.json", invalid)


def test_risk_class_enum_only_accepted_values() -> None:
    valid = json.loads((FIXTURE_DIR / "valid.json").read_text(encoding="utf-8"))
    for bad in ["criticality", "severe", ""]:
        invalid = {**valid, "risk_class": bad}
        with pytest.raises(jsonschema.ValidationError):
            validate_payload("ac_contract.schema.json", invalid)


def test_milestone_enum_only_accepted_values() -> None:
    valid = json.loads((FIXTURE_DIR / "valid.json").read_text(encoding="utf-8"))
    for bad in ["MVP-0", "V3", ""]:
        invalid = {**valid, "milestone": bad}
        with pytest.raises(jsonschema.ValidationError):
            validate_payload("ac_contract.schema.json", invalid)


def test_kind_enum_all_accepted_values() -> None:
    valid = json.loads((FIXTURE_DIR / "valid.json").read_text(encoding="utf-8"))
    for kind in [
        "api_contract",
        "cli",
        "ux",
        "judge",
        "schema",
        "docs",
        "trace",
        "sandbox",
        "ci",
        "perf",
    ]:
        candidate = {**valid, "kind": kind}
        validate_payload("ac_contract.schema.json", candidate)


def test_additional_properties_false() -> None:
    valid = json.loads((FIXTURE_DIR / "valid.json").read_text(encoding="utf-8"))
    invalid = {**valid, "extra": "not allowed"}
    with pytest.raises(jsonschema.ValidationError):
        validate_payload("ac_contract.schema.json", invalid)
