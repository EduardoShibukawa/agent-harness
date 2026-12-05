"""Artefatos de run em .storage/, com escrita atômica (invariante 7)."""

from __future__ import annotations

import json
import os
import secrets
import tempfile
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from .redaction import redact_json

TASK_MD = "task.md"
CHANGES_PATCH = "changes.patch"
VERIFY_JSON = "verify.json"
DECISION_JSON = "decision.json"
SUMMARY_MD = "summary.md"
PLAN_JSON = "plan.json"
SELF_EVAL_JSON = "self_eval.json"
APPROVAL_JSON = "approval.json"
LANES_JSON = "lanes.json"
COST_JSON = "cost.json"
REVIEWS_DIR = "reviews"
ROUNDS_DIR = "rounds"
ATTEMPTS_DIR = "attempts"
ARTIFACTS = (
    TASK_MD,
    CHANGES_PATCH,
    VERIFY_JSON,
    DECISION_JSON,
    SUMMARY_MD,
    PLAN_JSON,
    SELF_EVAL_JSON,
    APPROVAL_JSON,
    LANES_JSON,
    COST_JSON,
)


def new_run_id() -> str:
    """ID imutável: UTC + 4 hex aleatórios."""
    stamp = datetime.now(UTC).strftime("%Y%m%dT%H%M%SZ")
    return f"{stamp}-{secrets.token_hex(2)}"


def _atomic_write(path: Path, content: str) -> None:
    """Escreve via arquivo temporário no mesmo dir + os.replace (sem truncated writes)."""
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=path.parent, prefix=f".{path.name}.", suffix=".tmp")
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            fh.write(content)
        os.replace(tmp, path)
    except BaseException:
        Path(tmp).unlink(missing_ok=True)
        raise


def _json(payload: dict[str, Any]) -> str:
    return json.dumps(redact_json(payload), indent=2, ensure_ascii=False) + "\n"


class RunStore:
    """Dono do diretório de um único run. O run_id nunca muda após criação."""

    def __init__(self, root: str | Path, run_id: str | None = None):
        self.run_id = run_id or new_run_id()
        self.path = Path(root) / self.run_id

    def write_task(self, task: str, *, dry_run: bool = False) -> None:
        header = "# Task\n\n"
        if dry_run:
            header += "> DRY RUN — nenhum comando foi executado.\n\n"
        _atomic_write(self.path / TASK_MD, header + task.strip() + "\n")

    def write_plan(self, plan: dict[str, Any]) -> None:
        _atomic_write(self.path / PLAN_JSON, _json(plan))

    def write_lanes(self, lanes: dict[str, Any]) -> None:
        _atomic_write(self.path / LANES_JSON, _json(lanes))

    def write_changes(self, patch: str, *, round_number: int | None = None) -> None:
        _atomic_write(self.path / CHANGES_PATCH, patch)
        if round_number is not None:
            _atomic_write(self.path / ROUNDS_DIR / f"round-{round_number}" / CHANGES_PATCH, patch)

    def write_verify(self, verify: dict[str, Any], *, round_number: int | None = None) -> None:
        payload = _json(verify)
        _atomic_write(self.path / VERIFY_JSON, payload)
        if round_number is not None:
            _atomic_write(self.path / ROUNDS_DIR / f"round-{round_number}" / VERIFY_JSON, payload)

    def write_decision(self, decision: dict[str, Any], *, round_number: int | None = None) -> None:
        payload = _json(decision)
        _atomic_write(self.path / DECISION_JSON, payload)
        if round_number is not None:
            _atomic_write(self.path / ROUNDS_DIR / f"round-{round_number}" / DECISION_JSON, payload)

    def write_self_eval(
        self, self_eval: dict[str, Any], *, round_number: int | None = None
    ) -> None:
        payload = _json(self_eval)
        _atomic_write(self.path / SELF_EVAL_JSON, payload)
        if round_number is not None:
            _atomic_write(
                self.path / ROUNDS_DIR / f"round-{round_number}" / SELF_EVAL_JSON, payload
            )

    def write_approval(self, approval: dict[str, Any]) -> None:
        _atomic_write(self.path / APPROVAL_JSON, _json(approval))

    def write_cost(self, cost: dict[str, Any]) -> None:
        _atomic_write(self.path / COST_JSON, _json(cost))

    def write_summary(self, summary: str) -> None:
        _atomic_write(self.path / SUMMARY_MD, summary)

    def write_review(
        self, reviewer: str, review: dict[str, Any], *, round_number: int | None = None
    ) -> None:
        payload = _json(review)
        # Latest (compat): reviews/<reviewer>.json
        _atomic_write(self.path / REVIEWS_DIR / f"{reviewer}.json", payload)
        # History per round: reviews/round-<n>/<reviewer>.json
        if round_number is not None:
            _atomic_write(
                self.path / REVIEWS_DIR / f"round-{round_number}" / f"{reviewer}.json", payload
            )

    @staticmethod
    def _json(payload: dict[str, Any]) -> str:
        return _json(payload)


def read_json(path: Path) -> dict[str, Any] | None:
    """Lê um artefato JSON; retorna None se ausente ou corrompido (fail-closed no chamador)."""
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    return value if isinstance(value, dict) else None


def _round_number(name: str, prefix: str = "round-") -> int | None:
    if not name.startswith(prefix):
        return None
    suffix = name[len(prefix) :]
    return int(suffix) if suffix.isdigit() else None


def patch_summary(patch: str | None) -> dict[str, Any]:
    """Resumo determinístico de um unified diff (arquivos, +/− linhas)."""
    text = patch or ""
    files: list[str] = []
    added = 0
    removed = 0
    for line in text.splitlines():
        if line.startswith("+++ b/"):
            files.append(line[6:])
        elif line.startswith("+") and not line.startswith("+++"):
            added += 1
        elif line.startswith("-") and not line.startswith("---"):
            removed += 1
    # fallback: alguns diffs podem não ter +++ b/; não inventar
    files = sorted(dict.fromkeys(files))
    return {"files": files, "added": added, "removed": removed}


def list_round_numbers(path: Path) -> list[int]:
    """Descobre rodadas persistidas (reviews/round-N e/ou rounds/round-N)."""
    rounds: set[int] = set()
    for base in (path / REVIEWS_DIR, path / ROUNDS_DIR):
        if not base.is_dir():
            continue
        for child in base.iterdir():
            if child.is_dir():
                number = _round_number(child.name)
                if number is not None:
                    rounds.add(number)
    return sorted(rounds)


def _read_text(path: Path) -> str | None:
    try:
        return path.read_text(encoding="utf-8")
    except OSError:
        return None


def read_round(path: Path, round_number: int) -> dict[str, Any]:
    """Lê o snapshot de uma rodada (verify/decision/reviews/patch) com compat."""
    round_dir = path / ROUNDS_DIR / f"round-{round_number}"
    verify = read_json(round_dir / VERIFY_JSON)
    decision = read_json(round_dir / DECISION_JSON)
    self_eval = read_json(round_dir / SELF_EVAL_JSON)
    patch_path = round_dir / CHANGES_PATCH
    patch = _read_text(patch_path)

    reviews: dict[str, Any] = {}
    review_dir = path / REVIEWS_DIR / f"round-{round_number}"
    if review_dir.is_dir():
        for f in sorted(review_dir.glob("*.json")):
            payload = read_json(f)
            if payload is not None:
                reviews[f.stem] = payload

    # Compat: runs antigos sem rounds/ podem ter só top-level final.
    top_decision = read_json(path / DECISION_JSON)
    top_round = top_decision.get("round") if top_decision else None
    if verify is None and decision is None and not reviews and top_round == round_number:
        verify = read_json(path / VERIFY_JSON)
        decision = top_decision
        self_eval = read_json(path / SELF_EVAL_JSON)
        top_reviews = path / REVIEWS_DIR
        if top_reviews.is_dir():
            for f in sorted(top_reviews.glob("*.json")):
                if f.is_file():
                    payload = read_json(f)
                    if payload is not None:
                        reviews[f.stem] = payload
    if patch is None and top_round == round_number:
        patch = _read_text(path / CHANGES_PATCH)
        if patch is not None:
            patch_path = path / CHANGES_PATCH
    if self_eval is None and top_round == round_number:
        self_eval = read_json(path / SELF_EVAL_JSON)

    rel_patch = None
    if patch is not None:
        try:
            rel_patch = str(patch_path.relative_to(path))
        except ValueError:
            rel_patch = str(patch_path)

    return {
        "round": round_number,
        "verify": verify,
        "decision": decision,
        "self_eval": self_eval,
        "reviews": reviews,
        "patch": patch,
        "patch_summary": patch_summary(patch),
        "patch_artifact": rel_patch,
    }


def read_rounds(path: Path) -> list[dict[str, Any]]:
    """Retorna snapshots por rodada em ordem crescente; fallback para run legado."""
    numbers = list_round_numbers(path)
    if not numbers:
        decision = read_json(path / DECISION_JSON)
        verify = read_json(path / VERIFY_JSON)
        if decision is None and verify is None:
            return []
        round_number = int(decision.get("round") or verify.get("round") or 1)
        reviews: dict[str, Any] = {}
        top_reviews = path / REVIEWS_DIR
        if top_reviews.is_dir():
            for f in sorted(top_reviews.glob("*.json")):
                if f.is_file():
                    payload = read_json(f)
                    if payload is not None:
                        reviews[f.stem] = payload
        patch = _read_text(path / CHANGES_PATCH)
        return [
            {
                "round": round_number,
                "verify": verify,
                "decision": decision,
                "self_eval": read_json(path / SELF_EVAL_JSON),
                "reviews": reviews,
                "patch": patch,
                "patch_summary": patch_summary(patch),
                "patch_artifact": CHANGES_PATCH if patch is not None else None,
            }
        ]
    return [read_round(path, n) for n in numbers]


def list_runs(root: str | Path, run_id: str | None = None) -> list[dict[str, Any]]:
    """Escaneia runs e resume decisão/verificação a partir dos artefatos."""
    base = Path(root)
    if not base.is_dir():
        return []
    ids = [base / run_id] if run_id else sorted(p for p in base.iterdir() if p.is_dir())
    result: list[dict[str, Any]] = []
    for path in ids:
        if not path.is_dir():
            continue
        decision = read_json(path / DECISION_JSON)
        verify = read_json(path / VERIFY_JSON)
        self_eval = read_json(path / SELF_EVAL_JSON)
        approval = read_json(path / APPROVAL_JSON)
        rounds = list_round_numbers(path)
        review_files = []
        review_dir = path / REVIEWS_DIR
        if review_dir.is_dir():
            review_files = sorted(
                str(p.relative_to(path)) for p in review_dir.rglob("*.json") if p.is_file()
            )
        artifacts = [name for name in ARTIFACTS if (path / name).exists()]
        if rounds:
            artifacts.append(f"{ROUNDS_DIR}/")
        if review_files:
            artifacts.append(f"{REVIEWS_DIR}/")
        result.append(
            {
                "run_id": path.name,
                "mode": decision.get("mode") if decision else None,
                "outcome": decision.get("outcome") if decision else None,
                "reason_code": decision.get("reason_code") if decision else None,
                "round": decision.get("round") if decision else None,
                "rounds": len(rounds) or (1 if decision or verify else 0),
                "passed": verify.get("passed") if verify else None,
                "self_eval_score": self_eval.get("score") if self_eval else None,
                "risk_signals": self_eval.get("risk_signals", []) if self_eval else [],
                "approval_required": bool(
                    (approval or {}).get(
                        "required", (approval or {}).get("requires_human_approval")
                    )
                )
                if approval
                else False,
                "approval_status": (approval or {}).get("status") if approval else None,
                "has_plan": (path / PLAN_JSON).exists(),
                "has_best_of_n": (path / ATTEMPTS_DIR).is_dir(),
                "artifacts": sorted(set(artifacts)),
            }
        )
    return result
