"""Contract tests for the W8.3 worker/validation schemas and roles registry."""

from __future__ import annotations

import json
from pathlib import Path

import jsonschema
import pytest

from hkit_data.verify_common import load_schema, validate_payload

REPO_ROOT = Path(__file__).resolve().parents[2]

VALID_WORKER_RESULT = {
    "schema_version": "worker_result/1",
    "task_id": "W8.3",
    "role": "implementer",
    "pool": "bulk_coder",
    "model_slug": "provider/model-1",
    "status": "DONE",
    "branch": "w8-s3",
    "commit_sha": "abc1234",
    "files_changed": [{"path": "crates/hkit-cli/src/skills.rs", "lines_after": 150}],
    "tests_added": 3,
    "commands": [{"cmd": "cargo test", "exit_code": 0}],
    "summary": "Added universal skills and schema contracts.",
    "blockers": [],
}

VALID_VERDICT = {
    "schema_version": "validation_verdict/1",
    "task_id": "W8.3",
    "gate": "G0",
    "validator_model": "provider/model-2",
    "verdict": "PASS",
    "findings": [
        {
            "code": "OK",
            "severity": "info",
            "path": "crates/hkit-cli/src/skills.rs",
            "line": 1,
            "message": "Within budget.",
        }
    ],
    "scope_ok": True,
    "slop_budget_ok": True,
    "evidence_refs": ["cargo test: exit 0", "wc -l skills.rs: 150"],
}


def test_valid_worker_result_and_verdict_pass_closed() -> None:
    validate_payload("worker_result.schema.json", VALID_WORKER_RESULT)
    validate_payload("validation_verdict.schema.json", VALID_VERDICT)


def test_worker_result_rejects_extra_property_and_bad_enum() -> None:
    schema = load_schema("worker_result.schema.json")
    extra = {**VALID_WORKER_RESULT, "surprise": True}
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.Draft202012Validator(schema).validate(extra)
    bad_enum = {**VALID_WORKER_RESULT, "status": "MAYBE"}
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.Draft202012Validator(schema).validate(bad_enum)


def test_verdict_rejects_extra_property_and_bad_enum() -> None:
    schema = load_schema("validation_verdict.schema.json")
    extra = {**VALID_VERDICT, "surprise": True}
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.Draft202012Validator(schema).validate(extra)
    bad_enum = {**VALID_VERDICT, "verdict": "UNKNOWN"}
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.Draft202012Validator(schema).validate(bad_enum)


def test_roles_keys_equal_worker_result_role_enum() -> None:
    roles = json.loads((REPO_ROOT / "roles.json").read_text(encoding="utf-8"))
    role_enum = load_schema("worker_result.schema.json")["properties"]["role"]["enum"]
    assert set(roles["roles"]) == set(role_enum)


def test_roles_contain_expected_pools() -> None:
    roles = json.loads((REPO_ROOT / "roles.json").read_text(encoding="utf-8"))
    pools = {entry["pool"] for entry in roles["roles"].values()}
    expected = {
        "bulk_coder",
        "arch_reviewer",
        "vision_judge",
        "orchestrator",
        "dreamer",
        "lucid",
        "architect",
    }
    assert expected <= pools
