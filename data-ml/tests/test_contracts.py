"""Contract tests for the W8.3 worker/validation schemas and roles registry."""

from __future__ import annotations

import json
import os
import subprocess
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
SPEC_PATH = (
    REPO_ROOT
    / "docs"
    / "apps"
    / "hkit"
    / "specs"
    / "SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md"
)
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


# SPEC-H66:AC-2 — schema/migration compatibility recipe: frontmatter and contracts.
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


BASE_SPEC = _frontmatter(SPEC_PATH)
SPEC_ATRS_ONLY = {k: v for k, v in BASE_SPEC.items() if k != "acs"} | {"atrs": ["ATR-005"]}
SPEC_ACS_ONLY = {k: v for k, v in BASE_SPEC.items() if k != "atrs"}
SPEC_NO_ACCEPTANCE = {k: v for k, v in BASE_SPEC.items() if k not in ("acs", "atrs")}
SPEC_EMPTY_ATRS = {k: v for k, v in BASE_SPEC.items() if k != "acs"} | {"atrs": []}
REAL_SPECS = [
    "SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md",
    "SPEC-H07-product-repo-portability-for-contracts.md",
    "SPEC-H08-hooks-gate-deliverables-not-thinking.md",
]


@pytest.mark.parametrize(
    ("def_name", "payload"),
    [
        # A non-empty atrs list is a valid acceptance source without acs.
        ("spec", SPEC_ATRS_ONLY),
        # draft and active are the only valid status values.
        ("spec", {**BASE_SPEC, "status": "draft"}),
        ("spec", {**BASE_SPEC, "status": "active"}),
        # Task acs accept ATR gate IDs alongside AC-n IDs.
        ("task", {**SAMPLE_TASK, "acs": ["ATR-T01", "AC-2"]}),
    ],
    ids=["spec-atrs-only", "spec-status-draft", "spec-status-active", "task-atr-gate-id"],
)
# SPEC-H07:AC-3 SPEC-H07:AC-9
def test_spec_h07_valid_payloads(def_name: str, payload: dict[str, Any]) -> None:
    errors = list(_contract_validator(def_name).iter_errors(payload))
    assert not errors, [error.message for error in errors]


@pytest.mark.parametrize(
    ("def_name", "payload"),
    [
        # Any status other than draft/active is rejected.
        ("spec", {**BASE_SPEC, "status": "wip"}),
        # An ATR document ID (digits only) is not a task gate ID.
        ("task", {**SAMPLE_TASK, "acs": ["ATR-005"]}),
    ],
    ids=["spec-status-wip", "task-atr-doc-id"],
)
# SPEC-H07:AC-3 SPEC-H07:AC-9
def test_spec_h07_invalid_payloads(def_name: str, payload: dict[str, Any]) -> None:
    assert list(_contract_validator(def_name).iter_errors(payload)), "invalid payload accepted"


@pytest.mark.parametrize(
    "payload",
    [SPEC_NO_ACCEPTANCE, SPEC_EMPTY_ATRS],
    ids=["no-acceptance-source", "empty-atrs"],
)
# SPEC-H08:AC-10
def test_spec_requires_nonempty_acceptance_source(payload: dict[str, Any]) -> None:
    assert list(_contract_validator("spec").iter_errors(payload)), "invalid payload accepted"


@pytest.mark.parametrize(
    "payload",
    [SPEC_ACS_ONLY, SPEC_ATRS_ONLY],
    ids=["acs-only", "atrs-only"],
)
# SPEC-H08:AC-10
def test_spec_accepts_either_acceptance_source(payload: dict[str, Any]) -> None:
    errors = list(_contract_validator("spec").iter_errors(payload))
    assert not errors, [error.message for error in errors]


@pytest.mark.parametrize("filename", REAL_SPECS)
# SPEC-H08:AC-10
def test_real_spec_frontmatters_validate(filename: str) -> None:
    path = REPO_ROOT / "docs" / "apps" / "hkit" / "specs" / filename
    errors = list(_contract_validator("spec").iter_errors(_frontmatter(path)))
    assert not errors, [error.message for error in errors]


# SPEC-H07:AC-4 SPEC-H07:AC-5
def test_harness_config_accepts_vision_and_scan_roots() -> None:
    # contract.vision names the horizon file.
    # slop_budget.scan_roots replaces the built-in slop roots.
    payload = {
        "version": 1,
        "project_name": "agent-harness",
        "contract": {"legacy": ["SPEC-H01"], "vision": "docs/VISION.md"},
        "slop_budget": {"scan_roots": ["altpay", "common", "etl", "src", "scripts", "web/src"]},
    }
    validator = jsonschema.Draft202012Validator(load_schema("harness_config.schema.json"))
    errors = list(validator.iter_errors(payload))
    assert not errors, [error.message for error in errors]


# SPEC-H07:AC-6
def test_typescript_red_markers_match_vitest_output() -> None:
    # Lines captured from a real vitest run in the alti dogfood worktree (failed expect, todo stub).
    markers = json.loads((REPO_ROOT / "packs" / "typescript.json").read_text())[
        "red_assertion_markers"
    ]
    assertion = "AssertionError: expected 1 to be 2 // Object.is equality"
    todo_stub = "Error: todo"
    assert any(marker in assertion for marker in markers)
    assert any(marker in todo_stub for marker in markers)


BASE_HARNESS_CONFIG = {"version": 1, "project_name": "agent-harness"}


@pytest.mark.parametrize(
    ("payload", "accepted"),
    [
        (
            {**BASE_HARNESS_CONFIG, "context_budget": {"tokens": 300000, "warn_at": [0.6, 0.8]}},
            True,
        ),
        ({**BASE_HARNESS_CONFIG, "context_budget": {"tokens": 1000, "warn_at": [1]}}, True),
        (BASE_HARNESS_CONFIG, True),
        ({**BASE_HARNESS_CONFIG, "context_budget": {"tokens": 999, "warn_at": [0.6]}}, False),
        ({**BASE_HARNESS_CONFIG, "context_budget": {"tokens": 10000001, "warn_at": [0.6]}}, False),
        ({**BASE_HARNESS_CONFIG, "context_budget": {"tokens": 1.5, "warn_at": [0.6]}}, False),
        ({**BASE_HARNESS_CONFIG, "context_budget": {"tokens": 300000, "warn_at": []}}, False),
        (
            {
                **BASE_HARNESS_CONFIG,
                "context_budget": {"tokens": 300000, "warn_at": [0.1, 0.2, 0.3, 0.4, 0.5, 0.6]},
            },
            False,
        ),
        ({**BASE_HARNESS_CONFIG, "context_budget": {"tokens": 300000, "warn_at": [0]}}, False),
        ({**BASE_HARNESS_CONFIG, "context_budget": {"tokens": 300000, "warn_at": [1.5]}}, False),
        (
            {**BASE_HARNESS_CONFIG, "context_budget": {"tokens": 300000, "warn_at": [0.6, 0.6]}},
            False,
        ),
        ({**BASE_HARNESS_CONFIG, "context_budget": {"tokens": 300000}}, False),
        ({**BASE_HARNESS_CONFIG, "context_budget": {"warn_at": [0.6]}}, False),
        (
            {
                **BASE_HARNESS_CONFIG,
                "context_budget": {"tokens": 300000, "warn_at": [0.6], "extra": 1},
            },
            False,
        ),
    ],
    ids=[
        "default",
        "boundary",
        "absent",
        "tokens-below-min",
        "tokens-above-max",
        "tokens-not-integer",
        "warn-empty",
        "warn-six",
        "warn-zero",
        "warn-above-one",
        "warn-duplicate",
        "missing-warn-at",
        "missing-tokens",
        "extra-key",
    ],
)
# SPEC-H14:AC-1
def test_harness_config_context_budget(payload: dict[str, Any], accepted: bool) -> None:
    validator = jsonschema.Draft202012Validator(load_schema("harness_config.schema.json"))
    errors = list(validator.iter_errors(payload))
    assert (not errors) is accepted, [error.message for error in errors]


# SPEC-H19:AC-2
def test_harness_config_context_budget_windows() -> None:
    validator = jsonschema.Draft202012Validator(load_schema("harness_config.schema.json"))

    def budget_doc(windows: dict[str, Any]) -> dict[str, Any]:
        return {
            **BASE_HARNESS_CONFIG,
            "context_budget": {"tokens": 300000, "warn_at": [0.5], "windows": windows},
        }

    accepted = [
        budget_doc({"claude-opus-5-5": 1000000, "deepseek-v4.1-flash": 100000}),
        budget_doc({f"k{i}": 1000 for i in range(64)}),
        budget_doc({"a" * 128: 10000000}),
    ]
    rejected = [
        budget_doc({"": 1000}),
        budget_doc({"a" * 129: 1000}),
        budget_doc({"claude-opus-5-5": 999}),
        budget_doc({"claude-opus-5-5": 10000001}),
        budget_doc({f"k{i}": 1000 for i in range(65)}),
    ]
    for payload in accepted:
        errors = list(validator.iter_errors(payload))
        assert not errors, [error.message for error in errors]
    for payload in rejected:
        assert list(validator.iter_errors(payload)), payload


# SPEC-H31:AC-4
def test_harness_config_context_map_schema() -> None:
    schema = load_schema("harness_config.schema.json")
    validator = jsonschema.Draft202012Validator(schema)
    prop = schema["properties"]["context_map"]
    assert prop["additionalProperties"] is False

    def doc(context_map: dict[str, Any]) -> dict[str, Any]:
        return {**BASE_HARNESS_CONFIG, "context_map": context_map}

    accepted = [
        doc({}),
        doc({"enabled": False}),
        doc(
            {
                "enabled": True,
                "max_files": 12,
                "max_chars": 4000,
                "instruction_path": ".storage/h30_map.md",
            }
        ),
    ]
    rejected = [
        doc({"max_files": 0}),
        doc({"max_chars": 199}),
        doc({"instruction_path": "   "}),
        doc({"enabled": "yes"}),
        doc({"unexpected": True}),
    ]
    for payload in accepted:
        assert not list(validator.iter_errors(payload)), payload
    for payload in rejected:
        assert list(validator.iter_errors(payload)), payload


# SPEC-H15:AC-1
def test_evidence_receipt_contract_and_live_hkit_hooks(tmp_path: Path) -> None:
    repo_root = Path(__file__).resolve().parents[2]
    schema = json.loads((repo_root / "schemas/evidence_receipt.schema.json").read_text("utf-8"))
    validator = jsonschema.Draft202012Validator(schema)

    receipt_path = repo_root / ".storage/receipts/latest.json"
    if receipt_path.exists():
        receipt = json.loads(receipt_path.read_text("utf-8"))
        validator.validate(receipt)
        bad_extra = {**receipt, "unexpected_field": True}
        with pytest.raises(jsonschema.ValidationError):
            validator.validate(bad_extra)
        bad_hash = {**receipt, "working_tree_hash": "sha256:1234"}
        with pytest.raises(jsonschema.ValidationError):
            validator.validate(bad_hash)

    repo_events = repo_root / ".storage/harness/hook_events.jsonl"
    size_before = repo_events.stat().st_size if repo_events.exists() else 0

    hkit_bin = repo_root / "target/release/hkit"
    if hkit_bin.exists():
        clean_env = {
            key: value
            for key, value in os.environ.items()
            if key not in ("HKIT_OTEL_JSONL", "TRACEPARENT", "TRACESTATE")
        }
        allow = subprocess.run(
            [
                str(hkit_bin),
                "hook",
                "pre",
                "--repo",
                str(tmp_path),
                "--tool",
                "Bash",
                "--cmd",
                "git log -n 3",
            ],
            capture_output=True,
            text=True,
            check=False,
            cwd=tmp_path,
            env=clean_env,
        )
        assert allow.returncode == 0
        deny = subprocess.run(
            [
                str(hkit_bin),
                "hook",
                "pre",
                "--repo",
                str(tmp_path),
                "--tool",
                "Bash",
                "--cmd",
                "git commit -n -m x",
            ],
            capture_output=True,
            text=True,
            check=False,
            cwd=tmp_path,
            env=clean_env,
        )
        assert deny.returncode == 2
        events_file = tmp_path / ".storage/harness/hook_events.jsonl"
        assert "HG-NO-VERIFY-BYPASS" in events_file.read_text("utf-8")
        size_after = repo_events.stat().st_size if repo_events.exists() else 0
        assert size_after == size_before


# SPEC-H44:AC-3 — mirrors the accepted/rejected names in the Rust parser test.
def test_h44_stack_names_match_the_parser_pattern() -> None:
    config_schema = load_schema("harness_config.schema.json")
    config = jsonschema.Draft202012Validator(config_schema)
    accepted = ["go", "golang", "c_sharp", "elixir"]
    rejected = ["Go", "../go", "go/go", "", "a-b"]
    for name in accepted:
        doc = {
            "version": 1,
            "project_name": "n",
            "stacks": [name],
            "verify_commands": {name: ["echo ok"]},
        }
        assert not list(config.iter_errors(doc)), name
    for name in rejected:
        doc = {
            "version": 1,
            "project_name": "n",
            "stacks": [name],
            "verify_commands": {name: ["echo ok"]},
        }
        assert list(config.iter_errors(doc)), name

    receipt_schema = json.loads(
        (REPO_ROOT / "schemas/evidence_receipt.schema.json").read_text("utf-8")
    )
    receipt = {
        "receipt_id": "rcpt-1",
        "git_sha": "0123456",
        "working_tree_hash": "blake3:" + "0" * 64,
        "receipt_hash": "blake3:" + "1" * 64,
        "verdict": "PASS",
        "tests_run": 1,
        "tests_passed": 1,
        "tests_failed": 0,
        "stacks_checked": ["go"],
        "layers_checked": ["all"],
        "ratchet_status": "SKIPPED",
        "timestamp_utc": "2026-01-01T00:00:00Z",
        "epoch_secs": 0,
        "command": "hkit verify",
        "summary": "verdict=PASS",
    }
    jsonschema.Draft202012Validator(receipt_schema).validate(receipt)
    bad_receipt = {**receipt, "stacks_checked": ["Go"]}
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.Draft202012Validator(receipt_schema).validate(bad_receipt)


# SPEC-H65:AC-1 — risk assessment schema validation
def test_risk_assessment_schema_validates_output() -> None:
    schema = load_schema("risk_assessment.schema.json")
    validator = jsonschema.Draft202012Validator(schema)

    # Valid minimal risk assessment
    valid = {
        "schema_version": "risk_assessment/1",
        "policy_version": "risk_floor/1",
        "class": "low",
        "reasons": [{"path": "README.md", "rule": "low-docs", "class": "low"}],
        "files": [{"path": "README.md", "status": "modified", "added": 1, "removed": 1}],
        "changed_lines": 2,
    }
    validator.validate(valid)

    # All class values accepted
    for cls in ["low", "medium", "high", "critical"]:
        payload = {**valid, "class": cls}
        validator.validate(payload)

    # Extra property rejected (additionalProperties: false)
    with pytest.raises(jsonschema.ValidationError):
        validator.validate({**valid, "surprise": True})

    # Bad class enum rejected
    with pytest.raises(jsonschema.ValidationError):
        validator.validate({**valid, "class": "unknown"})

    # Missing required field rejected
    with pytest.raises(jsonschema.ValidationError):
        validator.validate({k: v for k, v in valid.items() if k != "class"})

    # Bad reason structure rejected
    with pytest.raises(jsonschema.ValidationError):
        validator.validate({**valid, "reasons": [{"rule": "missing-class"}]})

    # Bad file structure rejected
    with pytest.raises(jsonschema.ValidationError):
        validator.validate({**valid, "files": [{"path": "x.md"}]})

    # Wrong schema_version rejected
    with pytest.raises(jsonschema.ValidationError):
        validator.validate({**valid, "schema_version": "risk_assessment/2"})

    # Wrong policy_version rejected
    with pytest.raises(jsonschema.ValidationError):
        validator.validate({**valid, "policy_version": "risk_floor/2"})
