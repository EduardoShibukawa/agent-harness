"""Adapter de Builder/fix executável: comando configurável + diff real via git.

Sem command configurado, o chamador mantém o stub explícito (ver loop.BUILDER_STUB).
Nenhuma telemetria é inventada aqui: o comando é o único agente; o git é a evidência.
"""

from __future__ import annotations

import os
import subprocess
from dataclasses import dataclass
from pathlib import Path

from .redaction import redact

MAX_EXCERPT = 2000
GIT_TIMEOUT = 10.0


@dataclass(frozen=True)
class BuildResult:
    """Resultado de uma invocação do adapter de builder/fix."""

    command: str
    exit_code: int
    excerpt: str
    patch: str
    files: list[str]


def _excerpt(text: str) -> str:
    return redact(text).strip()[-MAX_EXCERPT:]


def _git(repo: Path, *args: str) -> tuple[int, str]:
    """Executa git sem shell; retorna (exit_code, stdout+stderr). Nunca lança."""
    try:
        proc = subprocess.run(
            ["git", *args],
            cwd=repo,
            capture_output=True,
            text=True,
            timeout=GIT_TIMEOUT,
            check=False,
        )
        return proc.returncode, (proc.stdout or "") + (proc.stderr or "")
    except (OSError, subprocess.TimeoutExpired):
        return 127, ""


def _is_repo(repo: Path) -> bool:
    code, _ = _git(repo, "rev-parse", "--git-dir")
    return code == 0


def changed_files(repo: Path) -> list[str]:
    """Arquivos modificados (tracked + untracked) no repo, relativos à raiz."""
    if not _is_repo(repo):
        return []
    code, out = _git(repo, "diff", "--name-only", "HEAD")
    if code != 0:
        # Sem commit inicial: compara índice/working tree.
        code, out = _git(repo, "diff", "--name-only")
    files = {line.strip() for line in out.splitlines() if line.strip()} if code == 0 else set()
    code, out = _git(repo, "ls-files", "--others", "--exclude-standard")
    if code == 0:
        files.update(line.strip() for line in out.splitlines() if line.strip())
    return sorted(files)


def git_diff(repo: Path) -> str:
    """Unified diff real. Inclui arquivos untracked via `git diff --no-index`."""
    if not _is_repo(repo):
        return ""
    code, out = _git(repo, "diff", "HEAD", "--no-ext-diff")
    patch = out if code == 0 else ""
    code, untracked = _git(repo, "ls-files", "--others", "--exclude-standard")
    if code == 0:
        for name in (line.strip() for line in untracked.splitlines() if line.strip()):
            target = repo / name
            if not target.is_file():
                continue
            _, single = _git(repo, "diff", "--no-index", "--", os.devnull, name)
            patch += single
    return patch


def run_builder(
    command: str,
    repo: Path,
    *,
    feedback: str = "",
    round_number: int = 1,
    timeout_seconds: float = 60.0,
) -> BuildResult:
    """Executa o comando no repo, injeta feedback determinístico e captura o diff real."""
    env = os.environ.copy()
    env["GAUNTLET_FEEDBACK"] = feedback
    env["GAUNTLET_ROUND"] = str(round_number)
    try:
        proc = subprocess.run(
            command,
            shell=True,
            cwd=repo,
            env=env,
            capture_output=True,
            text=True,
            timeout=timeout_seconds,
            check=False,
        )
        exit_code = proc.returncode
        output = (proc.stdout or "") + (proc.stderr or "")
    except subprocess.TimeoutExpired as exc:
        exit_code = 124
        output = f"TIMEOUT após {timeout_seconds}s"
        if exc.output:
            output += "\n" + (
                exc.output if isinstance(exc.output, str) else exc.output.decode("utf-8", "replace")
            )
    except OSError as exc:
        exit_code = 127
        output = f"EXEC ERROR: {exc}"
    return BuildResult(
        command=command,
        exit_code=exit_code,
        excerpt=_excerpt(output),
        patch=git_diff(repo),
        files=changed_files(repo),
    )
