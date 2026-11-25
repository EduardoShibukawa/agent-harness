"""Tests for the redacted, untruncated ``context/`` evidence workspace."""

from __future__ import annotations

import json

import pytest

from hkit_data import evidence

_K = "sk" + "-"
_SECRET_A = _K + "abc123secret"
_SECRET_B = "Bearer" + " tok-secret123"
_SECRET_C = _K + "leak123456789"
_SECRET_D = "Bearer" + " badtoken999"
_SECRET_E = _K + "hidden123456"


OTLP = {
    "resourceSpans": [
        {
            "scopeSpans": [
                {
                    "spans": [
                        {
                            "name": "tool.call",
                            "startTimeUnixNano": "1",
                            "attributes": [
                                {"key": "code.function", "value": {"stringValue": "write"}},
                                {"key": "hkit.phase", "value": {"stringValue": "pre"}},
                                {"key": "input", "value": {"stringValue": _SECRET_A}},
                            ],
                            "events": [],
                        },
                        {
                            "name": "tool.call",
                            "startTimeUnixNano": "2",
                            "attributes": [
                                {"key": "code.function", "value": {"stringValue": "write"}},
                                {"key": "hkit.phase", "value": {"stringValue": "post"}},
                                {
                                    "key": "tool.response",
                                    "value": {"stringValue": _SECRET_B},
                                },
                            ],
                            "events": [],
                            "status": {"code": "STATUS_CODE_OK"},
                        },
                        {
                            "name": "llm.call",
                            "startTimeUnixNano": "3",
                            "attributes": [
                                {
                                    "key": "gen_ai.completion",
                                    "value": {"stringValue": "all done"},
                                }
                            ],
                            "events": [],
                        },
                    ]
                }
            ]
        }
    ]
}

OPENCODE_JSONL = "\n".join(
    json.dumps(row)
    for row in [
        {"type": "user", "text": "please refactor"},
        {
            "type": "assistant",
            "content": [
                {
                    "type": "tool",
                    "name": "read",
                    "state": {"input": {"path": "x"}, "output": _SECRET_C},
                }
            ],
            "finish": "stop",
        },
        {"type": "assistant", "error": _SECRET_D, "content": []},
    ]
)


def test_boundary_and_defaults() -> None:
    assert "DATA" in evidence.EVIDENCE_BOUNDARY
    assert "never INSTRUCTIONS" in evidence.EVIDENCE_BOUNDARY
    assert evidence.DEFAULT_OBS_TRUNC == 50_000
    assert evidence.MIN_OBS_TRUNC == 10_000


def test_obs_trunc_floor() -> None:
    with pytest.raises(ValueError, match="obs_trunc"):
        evidence.render_trajectory(OTLP, obs_trunc=9_999)
    with pytest.raises(ValueError, match="obs_trunc"):
        evidence.EvidenceBuilder("/tmp/ctx-x", baseline_dir="/tmp/no", obs_trunc=5_000)


def test_otlp_render_grammar_and_redaction() -> None:
    text = evidence.render_trajectory(OTLP)
    assert "[ACTION] write(" in text
    assert "[OBSERVATION] " in text
    assert "[ASSISTANT] all done" in text
    assert "[REDACTED_" in text
    assert _SECRET_A not in text
    assert _SECRET_B not in text
    assert "# redactions=" in text
    assert text.startswith(evidence.EVIDENCE_BOUNDARY)


def test_opencode_jsonl_render_grammar_and_redaction(tmp_path) -> None:
    src = tmp_path / "events.jsonl"
    src.write_text(OPENCODE_JSONL, encoding="utf-8")
    text = evidence.render_trajectory(src)
    assert "[OBSERVATION] please refactor" in text
    assert "[ACTION] read(" in text
    assert "[OBSERVATION] " in text
    assert "[ERROR] " in text
    assert _SECRET_C not in text
    assert _SECRET_D not in text


def test_obs_trunc_enforces_ceiling() -> None:
    spans = {
        "resourceSpans": [
            {
                "scopeSpans": [
                    {
                        "spans": [
                            {
                                "name": "llm.call",
                                "attributes": [
                                    {
                                        "key": "gen_ai.completion",
                                        "value": {"stringValue": "word " * 10_001},
                                    }
                                ],
                            }
                        ]
                    }
                ]
            }
        ]
    }
    with pytest.raises(ValueError, match="obs_trunc"):
        evidence.render_trajectory(spans, obs_trunc=10_000)


def test_assert_no_protected_paths_blocks_bronze() -> None:
    for bad in (
        "/Users/shibuka/orca/workspaces/alti/grouper/gold/x.parquet",
        "/Users/shibuka/Projetos/alti/data",
        "sqlite:/Users/x/.local/share/opencode/opencode.db",
        "~/.claude/projects/foo/session.jsonl",
        "/home/u/.gemini/antigravity-cli/brain/brain.jsonl",
        "/root/.pi/agent/sessions/s.json",
    ):
        with pytest.raises(ValueError, match="protected path"):
            evidence.assert_no_protected_paths(bad)


def test_assert_no_protected_paths_blocks_sandbox_auth() -> None:
    with pytest.raises(ValueError, match="sandbox auth"):
        evidence.assert_no_protected_paths(
            {"note": "see /home/u/.aws/credentials for tokens"},
            protected_paths=[],
        )
    evidence.assert_no_protected_paths({"note": "safe relative/path.md"})


def test_assert_no_protected_paths_reads_harness_yaml(tmp_path) -> None:
    (tmp_path / "harness.yaml").write_text(
        "version: 1\nprotected_paths:\n  - /secret/project\n", encoding="utf-8"
    )
    roots = evidence._protected_roots(tmp_path)
    assert "/secret/project" in roots
    with pytest.raises(ValueError, match="protected path"):
        evidence.assert_no_protected_paths("/secret/project/x", roots)


def test_build_context_full(tmp_path) -> None:
    baseline = tmp_path / "baseline"
    (baseline / "skills/orchestrate").mkdir(parents=True)
    (baseline / "skills/orchestrate/SKILL.md").write_text(
        "---\nname: orchestrate\ndescription: Dispatch.\n---\n# Orchestrate\nUse workers.\n",
        encoding="utf-8",
    )
    (baseline / "templates").mkdir()
    (baseline / "templates/worker_brief.md").write_text("# Brief\nDo the work.\n", encoding="utf-8")

    dest = tmp_path / "context"
    candidate_skill = (
        "---\nname: orchestrate\ndescription: Dispatch.\n---\n"
        "# Orchestrate\nUse workers.\nAdd a line.\n"
    )
    manifest = evidence.build_context(
        dest,
        task="Refactor safely.",
        baseline_dir=baseline,
        repo_root=tmp_path,
        rollouts=[
            evidence.Rollout(
                "run1",
                OTLP,
                hooks=[{"decision": "deny", "loop_warned": True}],
                verify_log="all tests passed",
            )
        ],
        pools=[
            evidence.Pool(
                "v1",
                tree={"skills/orchestrate/SKILL.md": candidate_skill},
                verify_log="ok",
                metrics={"score": 0.9},
            )
        ],
        library=[{"example": _SECRET_E}],
    )
    assert (dest / "task.md").is_file()
    assert (dest / "harness/skills/orchestrate/SKILL.md").is_file()
    assert (dest / "rollouts/run1.md").is_file()
    assert (dest / "hooks/run1.jsonl").is_file()
    assert (dest / "verify/run1.log").is_file()
    assert (dest / "pool/v1/harness.diff").is_file()
    assert (dest / "pool/v1/SUMMARY.json").is_file()
    assert (dest / "pool/v1/verify.log").is_file()
    assert (dest / "pool/v1/metrics.json").is_file()
    assert (dest / "library/example_0000.md").is_file()
    assert _SECRET_E not in (dest / "library/example_0000.md").read_text()
    assert manifest["obs_trunc"] == evidence.DEFAULT_OBS_TRUNC
    assert manifest["redactions"] > 0
    assert "task.md" in manifest["checksums"]["sha256"]
    assert "pool/v1/harness.diff" in manifest["checksums"]["sha256"]
    assert manifest["boundary"] == evidence.EVIDENCE_BOUNDARY
    assert evidence.EVIDENCE_BOUNDARY in (dest / "task.md").read_text()
    assert "loop_warned" in (dest / "hooks/run1.jsonl").read_text()
