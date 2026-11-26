"""Tests for project-scoped experience library and fail-closed evidence verification."""

from __future__ import annotations

import json

import pytest

from hkit_data import library

_SECRET = "sk" + "-abc123secret456"


def _storage(tmp_path, *, run_id="run-1", receipt="blake3:abc123", metrics=None):
    """Create a minimal but real .storage/ with run + receipt artifacts."""
    storage = tmp_path / ".storage"
    run_dir = storage / "harness/runs" / run_id
    run_dir.mkdir(parents=True)
    verify = storage / "verify"
    verify.mkdir(parents=True)
    probe = {
        "run_id": run_id,
        "receipt_hash": receipt,
        "base_active_tokens": 100,
        "composed_active_tokens": 140,
        "active_tokens_delta": 40,
    }
    if metrics:
        probe.update(metrics)
    (run_dir / "probe.json").write_text(json.dumps(probe), encoding="utf-8")
    (verify / "receipt.json").write_text(
        json.dumps({"run_id": run_id, "receipt_hash": receipt, "status": "PASS"}),
        encoding="utf-8",
    )
    return storage


def _evidence(run_id="run-1", receipt="blake3:abc123", **extra):
    return {"run_id": run_id, "receipt_hash": receipt, **extra}


def test_resolve_project_name_sources(tmp_path) -> None:
    assert library.resolve_project_name(tmp_path, "agent-harness") == "agent-harness"
    (tmp_path / "harness.yaml").write_text("project_name: alti\n", encoding="utf-8")
    assert library.resolve_project_name(tmp_path) == "alti"
    assert library.resolve_project_name(tmp_path, "override-1") == "override-1"
    bare = tmp_path / "bare-repo"
    bare.mkdir()
    assert library.resolve_project_name(bare) == "bare-repo"


@pytest.mark.parametrize("bad", ["", ".", "..", "../x", "a/b", "a\\b", "a b"])
def test_resolve_project_name_rejects_unsafe(bad) -> None:
    with pytest.raises(ValueError, match="invalid project_name"):
        library.resolve_project_name("/tmp/anything", bad)


def test_project_scoping_and_default_root(tmp_path) -> None:
    lib = library.Library(tmp_path)
    assert lib.project_dir == tmp_path / ".storage/harness/library" / lib.project_name
    assert lib.entries_dir == lib.project_dir / "entries"
    assert lib.index_path == lib.project_dir / "INDEX.md"
    custom = library.Library(tmp_path, root=tmp_path / "lib", project_name="p1")
    assert custom.project_dir == tmp_path / "lib/p1"


def test_verify_happy_path_and_redaction(tmp_path) -> None:
    _storage(tmp_path)
    result = library.verify_experience_evidence(
        tmp_path,
        cue=f"use {_SECRET}",
        lesson="always check the receipt",
        evidence=_evidence(),
        confidence=0.9,
    )
    assert result.ok
    assert result.reasons == ()
    assert _SECRET not in result.sanitized_cue
    assert "[REDACTED_API_KEY]" in result.sanitized_cue
    assert result.sanitized_lesson == "always check the receipt"


@pytest.mark.parametrize(
    "cue,lesson,confidence,evidence,storage",
    [
        ("", "ok", 0.8, _evidence(), True),
        ("cue", "", 0.8, _evidence(), True),
        ("cue", "lesson", 1.5, _evidence(), True),
        ("cue", "lesson", 0.8, {"receipt_hash": "blake3:x"}, True),
        ("cue", "lesson", 0.8, {"run_id": "run-1"}, True),
        ("cue", "lesson", 0.8, _evidence(run_id="run-missing"), True),
        ("cue", "lesson", 0.8, _evidence(receipt="blake3:missing"), True),
        ("cue", "lesson", 0.8, _evidence(), False),
    ],
)
def test_verify_fail_closed(tmp_path, cue, lesson, confidence, evidence, storage) -> None:
    if storage:
        _storage(tmp_path)
    result = library.verify_experience_evidence(
        tmp_path, cue=cue, lesson=lesson, evidence=evidence, confidence=confidence
    )
    assert not result.ok
    assert result.reasons


def test_verify_rejects_protected_paths(tmp_path) -> None:
    _storage(tmp_path)
    (tmp_path / "harness.yaml").write_text(
        "project_name: p\nprotected_paths:\n  - /var/secret/project\n", encoding="utf-8"
    )
    result = library.verify_experience_evidence(
        tmp_path,
        cue="read /var/secret/project/x",
        lesson="ok",
        evidence=_evidence(),
        confidence=0.8,
    )
    assert not result.ok
    assert any("protected path" in r for r in result.reasons)


def test_verify_metric_mismatch_fails(tmp_path) -> None:
    _storage(tmp_path)
    result = library.verify_experience_evidence(
        tmp_path,
        cue="c",
        lesson="l",
        evidence=_evidence(active_tokens_delta=999),
        confidence=0.8,
    )
    assert not result.ok
    assert any("active_tokens_delta" in r for r in result.reasons)


def test_verify_inconsistent_delta_fails(tmp_path) -> None:
    storage = _storage(tmp_path)
    for path in storage.rglob("*.json"):
        path.unlink()
    verify_dir = storage / "verify"
    verify_dir.mkdir(parents=True, exist_ok=True)
    (verify_dir / "receipt.json").write_text(
        json.dumps({"run_id": "run-1", "receipt_hash": "blake3:abc123"}), encoding="utf-8"
    )
    (storage / "harness/runs/run-1").mkdir(parents=True, exist_ok=True)
    result = library.verify_experience_evidence(
        tmp_path,
        cue="c",
        lesson="l",
        evidence=_evidence(
            base_active_tokens=100, composed_active_tokens=140, active_tokens_delta=7
        ),
        confidence=0.8,
    )
    assert not result.ok
    assert any("inconsistent" in r for r in result.reasons)


def test_add_entry_writes_structure_and_index(tmp_path) -> None:
    _storage(tmp_path)
    lib = library.Library(tmp_path, project_name="proj")
    path = lib.add_entry("case-1", cue="the cue", lesson="the lesson", evidence=_evidence())
    assert path == lib.entries_dir / "case-1/EXPERIENCE.md"
    text = path.read_text(encoding="utf-8")
    assert "EVIDENCE BOUNDARY" in text
    assert "case_slug: case-1" in text
    assert "## Cue" in text and "## Lesson" in text and "## Evidence" in text
    index = lib.index_path.read_text(encoding="utf-8")
    assert "case-1" in index and "blake3:abc123" in index


def test_add_entry_invalid_does_not_write(tmp_path) -> None:
    lib = library.Library(tmp_path, project_name="proj")
    with pytest.raises(ValueError):
        lib.add_entry("bad", cue="c", lesson="l", evidence=_evidence())
    assert not lib.entries_dir.exists()
    assert not lib.index_path.exists()


@pytest.mark.parametrize("bad", ["", "..", "../x", "a/b", "a\\b", "a b"])
def test_add_entry_rejects_unsafe_slug(tmp_path, bad) -> None:
    with pytest.raises(ValueError, match="invalid case_slug"):
        library.Library(tmp_path).add_entry(bad, cue="c", lesson="l", evidence=_evidence())


def test_surface_tree_is_sanitized_and_contained(tmp_path) -> None:
    _storage(tmp_path)
    lib = library.Library(tmp_path, project_name="proj")
    root = lib.add_entry(
        "case-2",
        cue="c",
        lesson="l",
        evidence=_evidence(),
        surface_tree={"CLAUDE.md": f"key {_SECRET}\n", "sub/SKILL.md": "safe"},
    )
    harness = root.parent / "harness"
    written = (harness / "CLAUDE.md").read_text(encoding="utf-8")
    assert _SECRET not in written
    assert "[REDACTED_API_KEY]" in written
    assert (harness / "sub/SKILL.md").is_file()


@pytest.mark.parametrize("bad", ["../escape.md", "/abs.md", "a/../../b.md"])
def test_surface_tree_rejects_traversal(tmp_path, bad) -> None:
    _storage(tmp_path)
    lib = library.Library(tmp_path, project_name="proj")
    with pytest.raises(ValueError, match="invalid surface path"):
        lib.add_entry("case-3", cue="c", lesson="l", evidence=_evidence(), surface_tree={bad: "x"})


def test_cross_project_isolation_and_ordering(tmp_path) -> None:
    _storage(tmp_path)
    a = library.Library(tmp_path, project_name="alti")
    b = library.Library(tmp_path, project_name="agent-harness")
    a.add_entry("shared", cue="from alti", lesson="l", evidence=_evidence(), confidence=0.5)
    assert b.load_entries() == []
    b.add_entry("high", cue="hi", lesson="l", evidence=_evidence(), confidence=0.9)
    b.add_entry("low", cue="lo", lesson="l", evidence=_evidence(), confidence=0.2)
    assert [e["case_slug"] for e in b.load_entries()] == ["high", "low"]
    assert "from alti" not in b.index_path.read_text(encoding="utf-8")
    assert b.load_entries(limit=1)[0]["case_slug"] == "high"


def test_render_for_propose(tmp_path) -> None:
    empty = library.Library(tmp_path, project_name="empty")
    assert empty.render_for_propose() == ""
    _storage(tmp_path)
    lib = library.Library(tmp_path, project_name="proj")
    lib.add_entry("c1", cue="the cue", lesson="the lesson", evidence=_evidence())
    rendered = lib.render_for_propose()
    assert "EVIDENCE BOUNDARY" in rendered
    assert "the cue" in rendered and "the lesson" in rendered
    assert "blake3:abc123" in rendered
