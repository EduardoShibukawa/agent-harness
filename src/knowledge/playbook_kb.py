"""Open Knowledge Format (OKF) Markdown & YAML frontmatter indexer (SPEC-004)."""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Any

import yaml

from src.config import Settings, settings

STOPWORDS = {
    "a",
    "an",
    "and",
    "are",
    "as",
    "at",
    "be",
    "by",
    "can",
    "do",
    "does",
    "for",
    "from",
    "has",
    "have",
    "how",
    "i",
    "in",
    "is",
    "it",
    "much",
    "of",
    "on",
    "or",
    "our",
    "so",
    "that",
    "the",
    "their",
    "them",
    "they",
    "this",
    "to",
    "was",
    "we",
    "what",
    "when",
    "which",
    "who",
    "with",
}


def _tokenize(text: str) -> set[str]:
    return {tok for tok in re.findall(r"[a-z0-9_]+", text.lower()) if len(tok) > 1 and tok not in STOPWORDS}


@dataclass(frozen=True)
class OKFChunk:
    doc_id: str
    doc_type: str
    doc_title: str
    section_title: str
    tags: tuple[str, ...]
    related: tuple[str, ...]
    source_path: str
    content: str
    tokens: frozenset[str]


def _parse_frontmatter(raw_text: str) -> tuple[dict[str, Any], str]:
    if not raw_text.startswith("---"):
        return {}, raw_text
    parts = raw_text.split("---", 2)
    if len(parts) < 3:
        return {}, raw_text
    meta = yaml.safe_load(parts[1]) or {}
    return meta, parts[2].strip()


class PlaybookKB:
    """Indexes docs/concepts/*.md and docs/specs/*.md by OKF frontmatter and sections."""

    def __init__(self, app_settings: Settings | None = None) -> None:
        self._settings = app_settings or settings
        self._chunks: list[OKFChunk] = []
        self._loaded = False

    def load(self, force: bool = False) -> None:
        if self._loaded and not force:
            return
        chunks: list[OKFChunk] = []
        docs_dir = self._settings.docs_dir
        target_dirs = [docs_dir / "concepts", docs_dir / "specs"]
        for folder in target_dirs:
            if not folder.exists():
                continue
            for md_path in sorted(folder.glob("*.md")):
                raw = md_path.read_text(encoding="utf-8")
                meta, body = _parse_frontmatter(raw)
                if meta.get("rag_index") is False:
                    continue
                doc_id = str(meta.get("id", md_path.stem))
                doc_type = str(meta.get("type", "Document"))
                doc_title = str(meta.get("title", md_path.stem))
                tags = tuple(str(t).lower() for t in (meta.get("tags") or []))
                related = tuple(str(r) for r in (meta.get("related") or []))
                rel_path = (
                    str(md_path.relative_to(docs_dir.parent)) if docs_dir.parent in md_path.parents else str(md_path)
                )

                sections = re.split(r"(?m)^##\s+", body)
                for idx, sec in enumerate(sections):
                    cleaned = sec.strip()
                    if not cleaned:
                        continue
                    lines = cleaned.splitlines()
                    section_title = lines[0].strip() if idx > 0 else "Overview"
                    sec_body = "\n".join(lines[1:]).strip() if idx > 0 else cleaned
                    if not sec_body:
                        sec_body = section_title
                    tok_source = f"{doc_id} {doc_title} {' '.join(tags)} {section_title} {sec_body}"
                    chunks.append(
                        OKFChunk(
                            doc_id=doc_id,
                            doc_type=doc_type,
                            doc_title=doc_title,
                            section_title=section_title,
                            tags=tags,
                            related=related,
                            source_path=rel_path,
                            content=sec_body,
                            tokens=frozenset(_tokenize(tok_source)),
                        )
                    )
        self._chunks = chunks
        self._loaded = True

    @property
    def chunks(self) -> list[OKFChunk]:
        self.load()
        return self._chunks

    def search(self, query: str, top_k: int = 4) -> list[OKFChunk]:
        self.load()
        q_tokens = _tokenize(query)
        q_lower = query.lower()
        scored: list[tuple[float, OKFChunk]] = []

        for chunk in self._chunks:
            overlap = len(q_tokens & chunk.tokens)
            tag_hits = sum(2.0 for t in chunk.tags if t.replace("-", " ") in q_lower or t in q_tokens)
            title_hits = len(q_tokens & _tokenize(f"{chunk.doc_title} {chunk.section_title}")) * 1.5
            type_boost = 1.25 if chunk.doc_type in {"Policy", "Concept"} else 0.8
            phrase_boost = 0.0
            for phrase in (
                "payment link",
                "payment plan",
                "auto-pay",
                "autopay",
                "outbound call",
                "scheduled message",
                "invoice reminder",
                "bank",
                "settled",
                "overdue",
                "outstanding",
                "complaint",
                "churn",
                "sms",
                "email",
                "budget",
            ):
                if phrase in q_lower and (phrase in chunk.content.lower() or phrase in chunk.section_title.lower()):
                    phrase_boost += 3.0

            score = (overlap + tag_hits + title_hits + phrase_boost) * type_boost
            if score > 0:
                scored.append((score, chunk))

        scored.sort(key=lambda item: item[0], reverse=True)
        if not scored:
            # Default fallback to primary CON-001/CON-002 overview chunks
            return [c for c in self._chunks if c.doc_type in {"Policy", "Concept"}][:top_k]
        return [chunk for _, chunk in scored[:top_k]]


playbook_kb = PlaybookKB()
