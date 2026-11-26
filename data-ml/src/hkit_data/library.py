"""Project-scoped experience library with fail-closed evidence verification (SPEC-H04 §3).

Entries are written only after ``run_id`` / ``receipt_hash`` / metric claims are checked
against real ``.storage/`` artifacts. All text passes the canonical redactor and guard.
"""

from __future__ import annotations

import json
import re
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import yaml

from hkit_data.evidence import (
    EVIDENCE_BOUNDARY,
    _protected_roots,
    assert_no_protected_paths,
)
from hkit_data.medallion import redact_text

_SLUG = re.compile(r"^[A-Za-z0-9._-]+$")
_TEXT_SUFFIXES = {".json", ".jsonl", ".txt", ".log", ".md", ".yaml", ".yml"}
_MAX_BYTES = 5_000_000
_DEFAULT_ROOT_SUFFIX = Path(".storage/harness/library")
_METRIC_KEYS = (
    "active_tokens_delta",
    "base_active_tokens",
    "composed_active_tokens",
    "loop_warned_delta",
)


def _slug(value: str, label: str) -> str:
    if not isinstance(value, str) or not value or value in (".", "..") or not _SLUG.match(value):
        raise ValueError(f"invalid {label}: {value!r}")
    return value


def resolve_project_name(repo: str | Path, project_name: str | None = None) -> str:
    """Resolve a strict project slug from the argument, harness.yaml, or repo name."""
    if project_name is not None:
        return _slug(project_name, "project_name")
    cfg = Path(repo) / "harness.yaml"
    if cfg.is_file():
        try:
            data = yaml.safe_load(cfg.read_text(encoding="utf-8"))
        except (OSError, ValueError, yaml.YAMLError):
            data = None
        if isinstance(data, dict):
            candidate = data.get("project_name")
            if isinstance(candidate, str) and candidate.strip():
                return _slug(candidate.strip(), "project_name")
    return _slug(Path(repo).resolve().name, "project_name")


def _redact(value: Any) -> Any:
    if isinstance(value, str):
        return redact_text(value)[0]
    if isinstance(value, Mapping):
        return {str(k): _redact(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [_redact(v) for v in value]
    return value


def _iter_artifacts(storage: Path) -> list[dict[str, Any]]:
    """Index readable, bounded text artifacts under ``storage``; skip binary/garbage."""
    artifacts: list[dict[str, Any]] = []
    if not storage.is_dir():
        return artifacts
    for path in sorted(storage.rglob("*")):
        if not path.is_file() or path.suffix.lower() not in _TEXT_SUFFIXES:
            continue
        try:
            if path.stat().st_size > _MAX_BYTES:
                continue
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        parsed: Any = None
        try:
            parsed = json.loads(text)
        except json.JSONDecodeError:
            rows = []
            try:
                for line in text.splitlines():
                    if line.strip():
                        rows.append(json.loads(line))
                parsed = rows or None
            except json.JSONDecodeError:
                parsed = None
        artifacts.append(
            {"rel": path.relative_to(storage).as_posix(), "text": text, "parsed": parsed}
        )
    return artifacts


def _has_field(obj: Any, key: str, value: Any) -> bool:
    if isinstance(obj, Mapping):
        for k, v in obj.items():
            if str(k) == key and isinstance(v, (str, int, float)) and str(v) == str(value):
                return True
            if _has_field(v, key, value):
                return True
    elif isinstance(obj, Sequence) and not isinstance(obj, (str, bytes)):
        return any(_has_field(item, key, value) for item in obj)
    return False


def _numeric_claims(artifacts: list[dict[str, Any]]) -> dict[str, set[float]]:
    claims: dict[str, set[float]] = {key: set() for key in _METRIC_KEYS}

    def walk(obj: Any) -> None:
        if isinstance(obj, Mapping):
            for k, v in obj.items():
                key = str(k)
                if key in claims and isinstance(v, (int, float)) and not isinstance(v, bool):
                    claims[key].add(float(v))
                walk(v)
        elif isinstance(obj, Sequence) and not isinstance(obj, (str, bytes)):
            for item in obj:
                walk(item)

    for artifact in artifacts:
        walk(artifact["parsed"])
    return claims


@dataclass(frozen=True)
class EvidenceVerification:
    ok: bool
    reasons: tuple[str, ...] = ()
    sanitized_cue: str = ""
    sanitized_lesson: str = ""
    sanitized_evidence: dict[str, Any] = field(default_factory=dict)


def _verify_storage(evidence: Mapping[str, Any], storage: Path, reasons: list[str]) -> None:
    run_id = str(evidence.get("run_id", "")).strip()
    receipt_hash = str(evidence.get("receipt_hash", "")).strip()
    artifacts = _iter_artifacts(storage)

    run_token = run_id if _SLUG.match(run_id) and run_id not in (".", "..") else ""
    run_dirs = (
        storage / "harness/runs" / run_token,
        storage / "telemetry" / run_token,
    )
    run_found = bool(run_token) and any(d.is_dir() for d in run_dirs)
    for artifact in artifacts:
        if _has_field(artifact["parsed"], "run_id", run_id) or run_id in artifact["text"]:
            run_found = True
            break
    if not run_found:
        reasons.append("run_id not found in .storage/ artifacts")

    receipt_found = False
    for artifact in artifacts:
        rel = artifact["rel"].lower()
        if not any(tag in rel for tag in ("receipt", "verify", "telemetr")):
            continue
        if _has_field(artifact["parsed"], "receipt_hash", receipt_hash) or (
            receipt_hash and receipt_hash in artifact["text"]
        ):
            receipt_found = True
            break
    if not receipt_found:
        reasons.append("receipt_hash not found in .storage/ receipt/verify artifacts")

    claims = _numeric_claims(artifacts)
    for key in ("active_tokens_delta", "loop_warned_delta"):
        claimed = evidence.get(key)
        if isinstance(claimed, (int, float)) and not isinstance(claimed, bool):
            stored = claims.get(key, set())
            if stored and float(claimed) not in stored:
                reasons.append(f"{key} mismatches .storage/ telemetry")

    base, composed, delta = (
        evidence.get("base_active_tokens"),
        evidence.get("composed_active_tokens"),
        evidence.get("active_tokens_delta"),
    )
    for key, value in (
        ("base_active_tokens", base),
        ("composed_active_tokens", composed),
    ):
        if isinstance(value, (int, float)) and not isinstance(value, bool):
            stored = claims.get(key, set())
            if stored and float(value) not in stored:
                reasons.append(f"{key} mismatches .storage/ telemetry")
    if (
        isinstance(base, (int, float))
        and isinstance(composed, (int, float))
        and isinstance(delta, (int, float))
        and float(delta) != float(composed) - float(base)
    ):
        reasons.append("active_tokens_delta inconsistent with base/composed tokens")


def verify_experience_evidence(
    repo: str | Path,
    *,
    cue: str,
    lesson: str,
    evidence: Mapping[str, Any],
    confidence: float,
    storage_dir: str | Path | None = None,
) -> EvidenceVerification:
    """Fail-closed verification of an experience entry before anything is written."""
    reasons: list[str] = []
    if not isinstance(cue, str) or not cue.strip():
        reasons.append("cue must be a non-empty string")
    if not isinstance(lesson, str) or not lesson.strip():
        reasons.append("lesson must be a non-empty string")
    try:
        conf = float(confidence)
    except (TypeError, ValueError):
        conf = float("nan")
    if not 0.0 <= conf <= 1.0:
        reasons.append("confidence must be within [0.0, 1.0]")
    if not isinstance(evidence, Mapping):
        reasons.append("evidence must be a mapping")
        evidence = {}

    run_id, receipt = evidence.get("run_id"), evidence.get("receipt_hash")
    if not isinstance(run_id, str) or not run_id.strip():
        reasons.append("evidence.run_id must be a non-empty string")
    if not isinstance(receipt, str) or not receipt.strip():
        reasons.append("evidence.receipt_hash must be a non-empty string")
    if isinstance(run_id, str) and run_id.strip() and isinstance(receipt, str) and receipt.strip():
        storage = Path(storage_dir) if storage_dir is not None else Path(repo) / ".storage"
        _verify_storage(evidence, storage, reasons)

    protected = _protected_roots(repo)
    for label, value in (("cue", cue), ("lesson", lesson), ("evidence", evidence)):
        try:
            assert_no_protected_paths(value, protected_paths=protected)
        except ValueError as exc:
            reasons.append(f"{label}: {exc}")

    return EvidenceVerification(
        ok=not reasons,
        reasons=tuple(reasons),
        sanitized_cue=_redact(cue) if isinstance(cue, str) else "",
        sanitized_lesson=_redact(lesson) if isinstance(lesson, str) else "",
        sanitized_evidence=_redact(dict(evidence)),
    )


def _frontmatter(text: str) -> dict[str, str]:
    parts = text.split("---", 2)
    meta: dict[str, str] = {}
    if len(parts) >= 3:
        for line in parts[1].splitlines():
            if ":" in line:
                key, _, value = line.partition(":")
                meta[key.strip()] = value.strip()
    return meta


def _parse_experience(text: str) -> dict[str, Any]:
    meta = _frontmatter(text)
    sections: dict[str, str] = {}
    for chunk in text.split("\n## ")[1:]:
        header, _, body = chunk.partition("\n")
        sections[header.strip()] = body.strip()
    raw = sections.get("Evidence", "{}")
    try:
        evidence = json.loads(raw)
    except json.JSONDecodeError:
        evidence = {}
    if not isinstance(evidence, dict):
        evidence = {}
    return {
        "case_slug": meta.get("case_slug", ""),
        "confidence": float(meta.get("confidence", "0") or 0),
        "run_id": meta.get("run_id", ""),
        "receipt_hash": meta.get("receipt_hash", ""),
        "cue": sections.get("Cue", ""),
        "lesson": sections.get("Lesson", ""),
        "evidence": evidence,
    }


def _render_experience(
    case_slug: str,
    conf: float,
    result: EvidenceVerification,
) -> str:
    def flat(text: str) -> str:
        return " ".join(text.split())

    meta = (
        f"case_slug: {case_slug}\n"
        f"confidence: {conf}\n"
        f"run_id: {flat(result.sanitized_evidence.get('run_id', ''))}\n"
        f"receipt_hash: {flat(result.sanitized_evidence.get('receipt_hash', ''))}\n"
    )
    body = (
        f"---\n{meta}---\n{EVIDENCE_BOUNDARY}\n\n"
        f"## Cue\n{result.sanitized_cue}\n\n"
        f"## Lesson\n{result.sanitized_lesson}\n\n"
        f"## Evidence\n{json.dumps(result.sanitized_evidence, sort_keys=True)}\n\n"
        f"## Confidence\n{conf}\n"
    )
    return body


class Library:
    """Project-scoped, evidence-verified experience store under ``<root>/<project>/``."""

    def __init__(
        self,
        repo: str | Path,
        *,
        root: str | Path | None = None,
        project_name: str | None = None,
    ) -> None:
        self.repo = Path(repo)
        self.project_name = resolve_project_name(self.repo, project_name)
        base = Path(root) if root is not None else self.repo / _DEFAULT_ROOT_SUFFIX
        self.project_dir = base / self.project_name
        self.entries_dir = self.project_dir / "entries"
        self.index_path = self.project_dir / "INDEX.md"

    def add_entry(
        self,
        case_slug: str,
        *,
        cue: str,
        lesson: str,
        evidence: Mapping[str, Any],
        confidence: float = 0.8,
        surface_tree: Mapping[str, str] | None = None,
        storage_dir: str | Path | None = None,
    ) -> Path:
        """Verify, then write a redacted EXPERIENCE.md (and optional surface snapshot)."""
        _slug(case_slug, "case_slug")
        result = verify_experience_evidence(
            self.repo,
            cue=cue,
            lesson=lesson,
            evidence=evidence,
            confidence=confidence,
            storage_dir=storage_dir,
        )
        if not result.ok:
            raise ValueError("; ".join(result.reasons))
        entry_dir = self.entries_dir / case_slug
        target = entry_dir / "EXPERIENCE.md"
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(
            _render_experience(case_slug, float(confidence), result), encoding="utf-8"
        )
        if surface_tree is not None:
            self._write_surface(entry_dir / "harness", surface_tree)
        self.rebuild_index()
        return target

    def _write_surface(self, root: Path, tree: Mapping[str, str]) -> None:
        protected = _protected_roots(self.repo)
        root.mkdir(parents=True, exist_ok=True)
        base = root.resolve()
        for rel, text in sorted(tree.items()):
            if not isinstance(rel, str) or not rel or "\0" in rel:
                raise ValueError(f"invalid surface path: {rel!r}")
            path = Path(rel)
            if path.is_absolute() or ".." in path.parts:
                raise ValueError(f"invalid surface path: {rel!r}")
            target = (base / path).resolve()
            if not target.is_relative_to(base):
                raise ValueError(f"surface path escapes project: {rel!r}")
            assert_no_protected_paths(rel, protected_paths=protected)
            cleaned, _ = redact_text(text if isinstance(text, str) else str(text))
            assert_no_protected_paths(cleaned, protected_paths=protected)
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(cleaned, encoding="utf-8")

    def load_entries(self, limit: int | None = None) -> list[dict[str, Any]]:
        """Parse this project's entries, sorted by confidence descending then slug."""
        if not self.entries_dir.is_dir():
            return []
        entries: list[dict[str, Any]] = []
        for experience in sorted(self.entries_dir.glob("*/EXPERIENCE.md")):
            try:
                entries.append(_parse_experience(experience.read_text(encoding="utf-8")))
            except (OSError, UnicodeDecodeError, ValueError):
                continue
        entries.sort(key=lambda e: (-e["confidence"], e["case_slug"]))
        return entries[:limit] if limit is not None else entries

    def rebuild_index(self) -> Path:
        """Render INDEX.md listing only this project's verified entries."""
        lines = [f"# Experience Index — {self.project_name}", ""]
        for entry in self.load_entries():
            lines.append(
                f"- {entry['case_slug']} | confidence={entry['confidence']} | "
                f"cue={entry['cue'].splitlines()[0] if entry['cue'] else ''} | "
                f"run_id={entry['run_id']} | receipt_hash={entry['receipt_hash']}"
            )
        self.project_dir.mkdir(parents=True, exist_ok=True)
        self.index_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
        return self.index_path

    def render_for_propose(self, limit: int = 5) -> str:
        """Return an evidence-boundary digest suitable for a propose prompt."""
        entries = self.load_entries(limit=limit)
        if not entries:
            return ""
        chunks = [EVIDENCE_BOUNDARY]
        for entry in entries:
            digest = json.dumps(entry["evidence"], sort_keys=True)
            chunks.append(
                f"[{entry['case_slug']}] cue={entry['cue']}\n"
                f"lesson={entry['lesson']}\nevidence={digest}"
            )
        return "\n\n".join(chunks) + "\n"
