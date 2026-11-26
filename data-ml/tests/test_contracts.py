"""Contract tests for the W8.3 worker/validation schemas and roles registry."""

from __future__ import annotations

import json
from datetime import datetime
from pathlib import Path
from typing import Any

import jsonschema
import pytest
import yaml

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


CONTRACT_SCHEMA_PATH = REPO_ROOT / "schemas" / "spec_contract.schema.json"
SPEC_PATH = REPO_ROOT / "docs" / "specs" / "SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md"
SAMPLE_TASK = {
    "spec": "SPEC-H06",
    "task": "T02",
    "acs": ["AC-5"],
    "touch": ["schemas/spec_contract.schema.json"],
    "tests_frozen": [],
    "done_when": "cd data-ml && uv run pytest -q tests/test_contracts.py",
}


def _frontmatter(path: Path) -> dict[str, Any]:
    lines = path.read_text(encoding="utf-8").splitlines()
    start = lines.index("---")
    end = lines.index("---", start + 1)
    payload = yaml.safe_load("\n".join(lines[start + 1 : end]))
    # `safe_load` resolves ISO timestamps to datetime objects; the contract sees the
    # original scalar text, so restore the canonical string form before validating.
    if isinstance(payload.get("updated"), datetime):
        payload["updated"] = payload["updated"].isoformat().replace("+00:00", "Z")
    return payload


def _contract_validator(def_name: str) -> jsonschema.Draft202012Validator:
    assert CONTRACT_SCHEMA_PATH.is_file(), f"missing {CONTRACT_SCHEMA_PATH}"
    schema = load_schema("spec_contract.schema.json")
    assert def_name in schema.get("$defs", {}), f"missing $defs.{def_name}"
    return jsonschema.Draft202012Validator(schema["$defs"][def_name], schema)


def test_spec_frontmatter_validates_against_contract_def() -> None:
    errors = list(_contract_validator("spec").iter_errors(_frontmatter(SPEC_PATH)))
    assert not errors, [error.message for error in errors]


def test_sample_task_validates_against_contract_def() -> None:
    errors = list(_contract_validator("task").iter_errors(SAMPLE_TASK))
    assert not errors, [error.message for error in errors]


@pytest.mark.parametrize(
    ("def_name", "payload"),
    [
        ("task", {k: v for k, v in SAMPLE_TASK.items() if k != "touch"}),
        ("spec", {**_frontmatter(SPEC_PATH), "acs": {"AC-x": "bad id"}}),
    ],
    ids=["task-missing-touch", "spec-bad-ac-key"],
)
def test_contract_defs_reject_invalid_payloads(def_name: str, payload: dict[str, Any]) -> None:
    assert list(_contract_validator(def_name).iter_errors(payload)), "invalid payload accepted"


def test_harness_config_accepts_contract_legacy() -> None:
    payload = {
        "version": 1,
        "project_name": "agent-harness",
        "contract": {"legacy": ["SPEC-H01"]},
    }
    validator = jsonschema.Draft202012Validator(load_schema("harness_config.schema.json"))
    errors = list(validator.iter_errors(payload))
    assert not errors, [error.message for error in errors]
