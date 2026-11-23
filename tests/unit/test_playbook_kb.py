"""Tests for PlaybookKB OKF frontmatter indexing and rag_index opt-out (SPEC-006)."""

from __future__ import annotations

from pathlib import Path

from src.config import Settings
from src.knowledge.playbook_kb import PlaybookKB, playbook_kb


def test_playbook_kb_skips_docs_with_rag_index_false(tmp_path: Path) -> None:
    docs_dir = tmp_path / "docs"
    (docs_dir / "concepts").mkdir(parents=True)
    (docs_dir / "specs").mkdir(parents=True)

    (docs_dir / "concepts" / "CON-999-keep.md").write_text(
        "---\ntype: Concept\nid: CON-999\ntitle: Keep Me\ntags: [policy]\n---\n\n## Rule\nAlways indexed.\n",
        encoding="utf-8",
    )
    (docs_dir / "specs" / "SPEC-998-keep.md").write_text(
        "---\ntype: Spec\nid: SPEC-998\ntitle: Default Indexed\ntags: [spec]\n---\n\n## Section\nIndexed by default.\n",
        encoding="utf-8",
    )
    (docs_dir / "specs" / "SPEC-999-skip.md").write_text(
        "---\ntype: Spec\nid: SPEC-999\ntitle: Delivery Infra\nrag_index: false\ntags: [k8s, argo]\n---\n\n"
        "## Cluster\nNever pollutes collector RAG.\n",
        encoding="utf-8",
    )

    class _LocalSettings(Settings):
        @property
        def docs_dir(self) -> Path:
            return docs_dir

    cfg = _LocalSettings(
        port=8000,
        llm_mode="deterministic",
        llm_base_url="",
        llm_api_key="",
        llm_model="",
        rate_limit_rpm=120,
        data_dir=tmp_path / "data",
        storage_dir=tmp_path / "storage",
    )
    kb = PlaybookKB(cfg)
    kb.load(force=True)
    ids = {chunk.doc_id for chunk in kb.chunks}
    assert "CON-999" in ids
    assert "SPEC-998" in ids
    assert "SPEC-999" not in ids


def test_real_playbook_kb_excludes_spec_006_and_keeps_domain_docs() -> None:
    import pytest

    docs = Path(__file__).resolve().parents[2] / "docs"
    if not any((docs / "concepts").glob("CON-001*")):
        pytest.skip("product KB docs (docs/concepts, docs/specs) not vendored in this repo")
    playbook_kb.load(force=True)
    ids = {chunk.doc_id for chunk in playbook_kb.chunks}
    assert {"CON-001", "CON-002", "CON-003", "SPEC-001", "SPEC-004", "SPEC-005"} <= ids
    assert "SPEC-006" not in ids
