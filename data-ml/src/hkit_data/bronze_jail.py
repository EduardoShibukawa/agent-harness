"""OS-level Bronze jail for the Medallion reader (SPEC-H12, ADR-H05)."""

from __future__ import annotations

import hashlib
import os
import sys
from collections.abc import Mapping
from pathlib import Path
from typing import NoReturn

from hkit_data import evidence
from hkit_data.medallion import BronzeConfig, _project_output_dir

_MARKER = "HKIT_BRONZE_JAIL"


def _fail(reason: object) -> NoReturn:
    print(f"HG-BRONZE-JAIL: {reason}", file=sys.stderr)
    raise SystemExit(2)


def _safe(text: str) -> None:
    if any(ch in text for ch in ('"', "\\")) or any(ord(ch) < 0x20 for ch in text):
        raise ValueError(f"unquotable path in jail profile: {text!r}")


def _sandboxed() -> bool:
    import ctypes

    # Loaded lazily so this module imports on platforms without libSystem.
    libsystem = ctypes.CDLL("/usr/lib/libSystem.B.dylib")
    libsystem.sandbox_check.restype = ctypes.c_int
    return libsystem.sandbox_check(os.getpid(), None, 0) != 0


def jail_roots(cfg: BronzeConfig) -> list[Path]:
    """Every Bronze path the ETL may read, realpathed, sorted and de-duplicated."""
    roots: set[Path] = set()

    def add(path: Path | str) -> None:
        roots.add(Path(os.path.realpath(path)))

    add(cfg.claude_projects_dir)
    add(cfg.agy_brain_dir)
    add(cfg.pi_sessions_dir)
    add(cfg.opencode_db_path.parent)
    add(Path(os.path.realpath(cfg.opencode_db_path)).parent)
    add(cfg.feedback_ledger_path)
    add(cfg.governance_dir)

    git = cfg.alti_repo_dir / ".git"
    add(git)
    if git.is_file():
        first = git.read_text(encoding="utf-8", errors="replace").strip()
        if first.startswith("gitdir:"):
            target = Path(first[len("gitdir:") :].strip())
            if not target.is_absolute():
                target = cfg.alti_repo_dir / target
            add(target)
            commondir = target / "commondir"
            if commondir.exists():
                common = Path(commondir.read_text(encoding="utf-8").strip())
                if not common.is_absolute():
                    common = target / common
                add(common)

    harness_paths = evidence._harness_protected_paths(cfg.alti_repo_dir)
    for entry in (*evidence.DEFAULT_PROTECTED_PATHS, *harness_paths):
        if Path(entry).is_absolute():
            add(entry)
    for entry in harness_paths:
        if Path(entry).is_absolute():
            continue
        norm = os.path.normpath(entry)
        if norm == "." or Path(norm).parts[0] == "..":
            raise ValueError(f"relative protected path escapes the repo: {entry}")
        add(cfg.alti_repo_dir / entry)
    return sorted(roots)


def jail_profile(roots: list[Path], sqlite_db: Path, out_dir: Path) -> str:
    """A five-line SBPL profile denying writes to roots, with two narrow allows."""
    if not roots:
        raise ValueError("jail needs at least one root")
    for root in roots:
        _safe(str(root))
    real_db = os.path.realpath(sqlite_db)
    real_out = os.path.realpath(out_dir)
    _safe(real_db)
    _safe(real_out)
    out_path = Path(real_out)
    for root in roots:
        root_path = Path(os.path.realpath(root))
        if out_path == root_path or root_path in out_path.parents or out_path in root_path.parents:
            raise ValueError(f"output directory overlaps jail root: {root}")
    deny = " ".join(f'(subpath "{root}")' for root in roots)
    return "\n".join(
        [
            "(version 1)",
            "(allow default)",
            f"(deny file-write* {deny})",
            f'(allow file-write* (literal "{real_db}-shm") (literal "{real_db}-wal"))',
            f'(allow file-write* (subpath "{real_out}"))',
        ]
    )


def enter_jail(
    cfg: BronzeConfig,
    argv: list[str],
    *,
    sandbox_exec: Path = Path("/usr/bin/sandbox-exec"),
    platform: str = sys.platform,
    environ: Mapping[str, str] = os.environ,
) -> str:
    """Re-exec under sandbox-exec on macOS; return the jail state or fail closed."""
    if platform != "darwin":
        print(
            "HG-BRONZE-JAIL unavailable: sandbox-exec is macOS-only; running unjailed",
            file=sys.stderr,
        )
        return "unavailable"
    out_dir = _project_output_dir(cfg.output_dir, cfg.project_name)
    try:
        profile = jail_profile(jail_roots(cfg), cfg.opencode_db_path, out_dir)
    except ValueError as exc:
        _fail(exc)
    marker = hashlib.sha256(profile.encode("utf-8")).hexdigest()
    if _MARKER in environ:
        if environ[_MARKER] == marker and _sandboxed():
            return "sandbox-exec"
        _fail("child marker is stale or the process is not sandboxed")
    if not sandbox_exec.is_file():
        _fail(f"sandbox-exec not found: {sandbox_exec}")
    if _sandboxed():
        _fail("parent is already sandboxed; nested sandbox-exec is not possible")
    try:
        os.execve(
            str(sandbox_exec),
            ["sandbox-exec", "-p", profile, sys.executable, "-m", "hkit_data.medallion", *argv],
            {**environ, _MARKER: marker},
        )
    except OSError as exc:
        _fail(f"sandbox-exec re-exec failed: {exc}")
