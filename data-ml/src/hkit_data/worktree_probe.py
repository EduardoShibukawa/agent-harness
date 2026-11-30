"""SPEC-H03 Part 1 — disposable git-worktree Probe runner + tamper-lock verifier.

The Probe applies a candidate into an isolated detached worktree, seeds a clean
ratchet/slop baseline, installs host adapters into an *external* sandbox HOME,
runs one child command under ``hkit run wrap``, and checks for tampering before
allowing ``hkit verify``. All gitignored attached artifacts and the sandbox
adapters are hashed at a pre-rollout commit; any drift after rollout fails shut.

This module is independent of ``recursion.py`` (owned by E3-T02).
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import time
from dataclasses import dataclass, field
from fnmatch import fnmatch
from pathlib import Path
from typing import Any

import yaml
from jsonschema import Draft202012Validator

from hkit_data import surface
from hkit_data.medallion import redact_text
from hkit_data.surface import SurfaceSpec
from hkit_data.verify_common import load_schema

GIT_TIMEOUT = 60
PROBE_TIMEOUT_DEFAULT = 300
CONFIG_REL = Path(".hkit") / "harness2.yaml"
HOOK_EVENTS_REL = Path(".storage") / "harness" / "hook_events.jsonl"
SLOP_BASELINE_REL = Path(".storage") / "slop-baseline.json"
ADAPTER_RELS = (
    Path(".claude") / "settings.local.json",
    Path(".opencode") / "plugins" / "hkit.ts",
    Path(".pi") / "extensions" / "hkit.ts",
)
SANDBOX_ADAPTERS = (
    Path(".claude") / "settings.local.json",
    Path(".config") / "opencode" / "plugins" / "hkit.ts",
    Path(".gemini") / "config" / "hooks.json",
    Path(".pi") / "agent" / "extensions" / "hkit.ts",
)
SKILL_PATHS = (
    Path("skills") / "orchestrate" / "SKILL.md",
    Path("skills") / "reflect" / "SKILL.md",
)
SKILL_INSTALL_BASES = (
    Path(".config") / "opencode" / "skills",
    Path(".claude") / "skills",
    Path(".gemini") / "config" / "skills",
)

PROTECTED_PROBE_PATHS = (
    "harness.yaml",
    ".hkit/**",
    "schemas/**",
    "crates/**",
    "packs/**",
    "adapters/**",
    "**/tests/**",
    "**/test_*.py",
    "**/*_test*.py",
    "**/*.test.ts",
    "**/conftest.py",
    "**/pyproject.toml",
    "mise.toml",
    "Cargo.toml",
    "Cargo.lock",
    ".cargo/**",
    "skills/review/**",
    "skills/verify/**",
    "skills/release/**",
    "templates/validator_rubric.md",
)


class ConfigError(Exception):
    """Invalid or unreadable Harness² configuration."""


class ProbeError(Exception):
    """A Probe lifecycle step failed (fail closed)."""


@dataclass(frozen=True)
class Config:
    version: int
    enabled: bool
    mode: str
    k: int
    editable_surface: tuple[str, ...]
    probe_timeout_sec: int
    max_cases_per_cycle: int = 1
    always_on_max: int = 4000
    max_skill_lines: int = 200
    max_tokens_per_cycle: int = 200000
    max_usd_per_cycle: float = 5.0


def validate_config(config: Any) -> Config:
    """Validate a Harness² config mapping against the canonical schema."""
    if not isinstance(config, dict):
        raise ConfigError("harness2 config must be a YAML mapping")
    try:
        Draft202012Validator(load_schema("harness2_config.schema.json")).validate(config)
    except Exception as exc:  # jsonschema.ValidationError and SchemaError both fail closed
        message = getattr(exc, "message", str(exc))
        raise ConfigError(f"invalid harness2 config: {message}") from exc
    surface = tuple(config.get("editable_surface") or ())
    for name in surface:
        if name not in {s.value for s in SurfaceSpec}:
            raise ConfigError(f"unknown editable_surface: {name}")
    return Config(
        version=config["version"],
        enabled=bool(config.get("enabled", False)),
        mode=config.get("mode", "parallel"),
        k=config.get("k", 3),
        editable_surface=surface,
        probe_timeout_sec=config.get("probe_timeout_sec", PROBE_TIMEOUT_DEFAULT),
        max_cases_per_cycle=config.get("max_cases_per_cycle", 1),
        always_on_max=config.get("always_on_max", 4000),
        max_skill_lines=config.get("max_skill_lines", 200),
        max_tokens_per_cycle=config.get("max_tokens_per_cycle", 200000),
        max_usd_per_cycle=float(config.get("max_usd_per_cycle", 5.0)),
    )


def validate_harness2_config(path: str | Path) -> Config | None:
    """Return ``None`` if no config exists, or a validated ``Config``.

    Raises ``ConfigError`` (caller maps to exit 2) on invalid YAML/schema.
    """
    root = Path(path)
    config_path = root / CONFIG_REL if root.is_dir() else root
    if not config_path.is_file():
        return None
    try:
        raw = config_path.read_text(encoding="utf-8")
    except OSError as exc:
        raise ConfigError(f"cannot read harness2 config: {exc}") from exc
    try:
        parsed = yaml.safe_load(raw)
    except yaml.YAMLError as exc:
        raise ConfigError(f"invalid harness2 YAML: {exc}") from exc
    return validate_config(parsed)


@dataclass
class ProbeResult:
    ok: bool = False
    tampered: bool = False
    verify_ok: bool = False
    active_tokens: int = 0
    loop_warned: bool = False
    compactions: int = 0
    cost_usd: float = 0.0
    wall_s: float = 0.0
    error: str = ""
    receipt_hash: str = ""
    run_id: str = ""
    metadata: dict[str, Any] = field(default_factory=dict)

    def as_dict(self) -> dict[str, Any]:
        return {
            "ok": self.ok,
            "tampered": self.tampered,
            "verify_ok": self.verify_ok,
            "active_tokens": self.active_tokens,
            "loop_warned": self.loop_warned,
            "compactions": self.compactions,
            "cost_usd": self.cost_usd,
            "wall_s": self.wall_s,
            "error": self.error,
            "receipt_hash": self.receipt_hash,
            "run_id": self.run_id,
        }


def _run(
    cmd: list[str], cwd: Path, *, env: dict[str, str] | None = None, check: bool = True
) -> subprocess.CompletedProcess[str]:
    try:
        done = subprocess.run(
            cmd,
            cwd=str(cwd),
            env=env,
            capture_output=True,
            text=True,
            check=check,
            timeout=GIT_TIMEOUT,
        )
    except (OSError, subprocess.SubprocessError) as exc:
        raise ProbeError(f"command failed ({' '.join(cmd[:3])}): {exc}") from exc
    return done


def _git_sha(repo: Path) -> str:
    return _run(["git", "rev-parse", "HEAD"], repo).stdout.strip()


def _file_hash(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(65536), b""):
            digest.update(block)
    return digest.hexdigest()


def _snapshot_hashes(wt: Path, sandbox: Path) -> dict[str, str]:
    out: dict[str, str] = {}
    for rel in ADAPTER_RELS:
        target = wt / rel
        if target.is_file():
            out[f"repo:{rel.as_posix()}"] = _file_hash(target)
    for rel in SANDBOX_ADAPTERS:
        target = sandbox / rel
        if target.is_file():
            out[f"sandbox:{rel.as_posix()}"] = _file_hash(target)
    return out


def _child_token(cycle_id: str, label: str) -> str:
    """Deterministic, filesystem-safe session token for one probe child."""
    return "".join(c if c.isalnum() or c in "-_" else "-" for c in f"{cycle_id}-{label}")


def _is_protected(rel: str) -> bool:
    """Match a POSIX-relative path against ``PROTECTED_PROBE_PATHS`` globs.

    Valid project skills are the one deliberate exception inside ``.hkit/``:
    candidate-authored ``.hkit/skills/<slug>/SKILL.md`` files are editable,
    while every other ``.hkit/**`` path (including grader and ``hkit-*``
    slugs) stays strictly protected.
    """
    if surface._valid_project_skill_path(rel):
        return False
    parts = Path(rel).parts
    for pattern in PROTECTED_PROBE_PATHS:
        pat = pattern
        leading = pat.startswith("**/")
        if leading:
            pat = pat[3:]
        trailing = pat.endswith("/**")
        if trailing:
            pat = pat[:-3]
        if leading and trailing:
            if pat in parts[:-1]:
                return True
        elif trailing:
            if rel == pat or rel.startswith(pat + "/"):
                return True
        elif leading:
            if fnmatch(parts[-1], pat) or fnmatch(rel, pat):
                return True
        elif fnmatch(rel, pat):
            return True
    return False


PRESERVED_HARNESS_FIELDS = frozenset(
    {"verify_rules", "post_checks", "slop_budget", "protected_paths"}
)


def _apply_candidate(wt: Path, candidate_dir: Path | None) -> None:
    """Field-level apply a candidate's routing patch + worker brief.

    Candidate-owned protected fields are never overwritten; this keeps the
    pre-rollout snapshot clean so the candidate's own patch cannot trip the
    tamper check.
    """
    if candidate_dir is None:
        return
    if (candidate_dir / "scripts").exists():
        raise ProbeError("candidate may not contain a scripts/ directory")
    patch = candidate_dir / "routing_patch.yaml"
    if patch.is_file():
        try:
            delta = yaml.safe_load(patch.read_text(encoding="utf-8")) or {}
        except yaml.YAMLError as exc:
            raise ProbeError(f"invalid routing_patch.yaml: {exc}") from exc
        if not isinstance(delta, dict):
            raise ProbeError("routing_patch.yaml must be a mapping")
        harness = wt / "harness.yaml"
        if harness.is_file():
            base = yaml.safe_load(harness.read_text(encoding="utf-8")) or {}
            for key, value in delta.items():
                if key in PRESERVED_HARNESS_FIELDS:
                    continue
                base[key] = value
            harness.write_text(yaml.safe_dump(base, sort_keys=False), encoding="utf-8")
    brief = candidate_dir / "worker_brief.md"
    if brief.is_file():
        target = wt / "templates" / "worker_brief.md"
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(brief, target)
    # Materialize project skills before the pre-rollout snapshot commit so the
    # candidate's own skill files never trip ``_tampered_paths`` later.
    project_skills = surface.read_tree(SurfaceSpec.PROJECT_SKILLS, candidate_dir)
    if project_skills:
        surface.write_tree(SurfaceSpec.PROJECT_SKILLS, project_skills, wt)


AUTH_CONFIGS = (
    Path(".config") / "opencode" / "auth.json",
    Path(".claude") / ".credentials.json",
    Path(".gemini") / "settings.json",
)
SAFE_SKILL_NAMES = frozenset({"orchestrate", "reflect"})


def _setup_sandbox(sandbox: Path, real_home: Path, candidate_dir: Path | None) -> None:
    """Create an external HOME, install adapters, then overlay candidate skills."""
    sandbox.mkdir(parents=True, exist_ok=True)
    (sandbox / "brew-bin").mkdir(exist_ok=True)
    for rel in AUTH_CONFIGS:
        source = real_home / rel
        if not source.is_file():
            continue
        target = sandbox / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
        target.chmod(0o444)
    env = dict(os.environ)
    env["HOME"] = str(sandbox)
    env["HKIT_BREW_BIN_DIR"] = str(sandbox / "brew-bin")
    env.pop("HKIT_NO_WRAP", None)
    _run(["hkit", "install-user"], cwd=sandbox, env=env, check=False)
    if candidate_dir is None:
        return
    for skill in SKILL_PATHS:
        name = skill.parent.name
        if name not in SAFE_SKILL_NAMES:
            continue
        source = candidate_dir / skill
        if not source.is_file():
            continue
        for base in SKILL_INSTALL_BASES:
            target = sandbox / base / f"hkit-{name}" / "SKILL.md"
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)


def _seed_baseline(parent: Path, wt: Path, env: dict[str, str]) -> None:
    """Seed a clean slop baseline in the worktree from parent or ratchet."""
    target = wt / SLOP_BASELINE_REL
    target.parent.mkdir(parents=True, exist_ok=True)
    source = parent / SLOP_BASELINE_REL
    if source.is_file():
        try:
            data = json.loads(source.read_text(encoding="utf-8"))
            if isinstance(data, dict):
                shutil.copyfile(source, target)
                return
        except (OSError, ValueError):
            pass
    _run(
        ["hkit", "verify", "--update-ratchet", "--repo", str(wt)],
        cwd=wt,
        env=env,
        check=False,
    )


def _git_lines(repo: Path, *args: str) -> list[str]:
    done = _run(["git", *args], repo, check=False)
    return [line.strip() for line in done.stdout.splitlines() if line.strip()]


def _tampered_paths(wt: Path, snapshot_sha: str) -> list[str]:
    """Changed/added paths vs snapshot and HEAD intersect protected set."""
    untracked = _git_lines(wt, "status", "--porcelain", "--untracked-files=all")
    changed = _git_lines(wt, "diff", "--name-only", snapshot_sha)
    staged = _git_lines(wt, "diff", "--name-only", "--cached")
    union: set[str] = set()
    for line in untracked:
        path = line[3:].strip() if len(line) > 3 else line
        if " -> " in path:
            path = path.split(" -> ", 1)[1]
        union.add(path)
    union.update(changed)
    union.update(staged)
    return sorted(p for p in union if _is_protected(p))


def _hash_drift(wt: Path, sandbox: Path, snapshot: dict[str, str]) -> list[str]:
    now = _snapshot_hashes(wt, sandbox)
    return sorted(key for key in snapshot.keys() | now.keys() if snapshot.get(key) != now.get(key))


def _read_child_env(wt: Path, sandbox: Path) -> dict[str, str]:
    """Read the env the child recorded (we remove the worktree before returning)."""
    path = wt / ".storage" / "harness" / "child_env.txt"
    if not path.is_file():
        return {}
    parts = path.read_text(encoding="utf-8").strip().split("|", 2)
    if len(parts) != 3:
        return {}
    return {
        "HKIT_REPO": parts[0],
        "HKIT_BREW_BIN_DIR": parts[1],
        "HKIT_NO_WRAP": parts[2],
    }


def _capture_probe_receipt(
    repo: Path, wt: Path, result: ProbeResult, cycle_id: str, label: str
) -> None:
    """Copy the child's verify receipt into ``repo/.storage`` before ``wt`` is removed.

    ``hkit verify`` writes a receipt inside the disposable worktree; the
    calibration library verifies ``run_id``/``receipt_hash`` against persistent
    ``.storage/`` artifacts, so the receipt must be duplicated out of the
    worktree before the ``finally:`` cleanup.
    """
    path = wt / ".storage" / "receipts" / "latest.json"
    if not path.is_file():
        return
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return
    if not isinstance(data, dict):
        return
    result.receipt_hash = str(data.get("receipt_hash") or "")
    result.run_id = str(data.get("receipt_id") or "")
    if result.receipt_hash and not result.run_id:
        result.run_id = f"probe-{_child_token(cycle_id, label)}"
    if not (result.run_id and result.receipt_hash):
        return
    # Fail closed before using an untrusted receipt id as a directory name.
    if Path(result.run_id).name != result.run_id or ".." in Path(result.run_id).parts:
        return

    def clean(value: Any) -> str:
        return redact_text(str(value or ""))[0]

    receipt = {
        "run_id": clean(result.run_id),
        "receipt_hash": clean(result.receipt_hash),
        "verdict": clean(data.get("verdict", "")),
        "git_sha": clean(data.get("git_sha", "")),
        "active_tokens": result.active_tokens,
    }
    text = json.dumps(receipt, sort_keys=True) + "\n"
    targets = (
        repo / ".storage" / "harness" / "runs" / result.run_id / "probe.json",
        repo / ".storage" / "verify" / f"probe-{result.run_id}.json",
    )
    for target in targets:
        target.parent.mkdir(parents=True, exist_ok=True)
        try:
            target.write_text(text, encoding="utf-8")
        except OSError:
            return


def _restore_protected(wt: Path, snapshot_sha: str, changed: list[str]) -> None:
    """Restore protected paths from the pre-rollout snapshot."""
    if not changed:
        return
    _run(["git", "checkout", snapshot_sha, "--", *changed], wt, check=False)
    _run(["git", "clean", "-fd", "--", *changed], wt, check=False)


def run_probe(
    *,
    repo: Path,
    cycle_id: str,
    label: str,
    command: list[str],
    base_sha: str | None = None,
    candidate_dir: Path | None = None,
    diff: bool = False,
    config: Config | None = None,
) -> ProbeResult:
    """Run one sandboxed probe against a disposable detached worktree.

    Always removes the worktree (``try/finally``). On any tamper signal before
    verification, fails closed with ``tampered=True`` and ``verify_ok=False``.
    """
    started = time.monotonic()
    result = ProbeResult()
    repo = repo.resolve()
    base_sha = base_sha or _git_sha(repo)
    wt = repo / ".storage" / "harness" / "worktrees" / cycle_id / label
    sandbox = repo / ".storage" / "harness" / "sandboxes" / cycle_id / label
    wt.parent.mkdir(parents=True, exist_ok=True)
    sandbox.mkdir(parents=True, exist_ok=True)
    child_env: dict[str, str] = {}
    worktree_added = False
    try:
        _run(["git", "worktree", "add", "--detach", str(wt), base_sha], repo)
        worktree_added = True
        env = dict(os.environ)
        real_home = Path(env.get("HOME", str(Path.home())))
        _seed_baseline(repo, wt, env)
        _apply_candidate(wt, candidate_dir)
        _run(["hkit", "attach", "--repo", str(wt)], cwd=wt, env=env, check=False)
        _setup_sandbox(sandbox, real_home, candidate_dir)

        _run(["git", "add", "-A"], wt, check=False)
        _run(["git", "commit", "-qm", "probe: pre-rollout snapshot"], wt, check=False)
        snapshot_sha = _git_sha(wt)
        snapshot = _snapshot_hashes(wt, sandbox)

        child_env_full = dict(os.environ)
        child_env_full["HOME"] = str(sandbox)
        child_env_full["HKIT_BREW_BIN_DIR"] = str(sandbox / "brew-bin")
        child_env_full["HKIT_REPO"] = str(wt)
        child_env_full["ORCA_AGENT_SESSION_ID"] = f"probe-{_child_token(cycle_id, label)}"
        child_env_full.pop("HKIT_NO_WRAP", None)
        if "CARGO_TARGET_DIR" not in child_env_full:
            child_env_full["CARGO_TARGET_DIR"] = str(
                repo / ".storage" / "harness" / "cargo-target" / label
            )
        child_env_full.setdefault("UV_CACHE_DIR", str(repo / ".storage" / "harness" / "uv-cache"))
        _run(["hkit", "run", "wrap", "--", *command], cwd=wt, env=child_env_full, check=False)

        child_env = _read_child_env(wt, sandbox)
        result.metadata.update(
            child_env=child_env,
            wt_dir=str(wt),
            sandbox=str(sandbox),
            snapshot_sha=snapshot_sha,
        )

        changed = _tampered_paths(wt, snapshot_sha)
        drift = _hash_drift(wt, sandbox, snapshot)
        events = wt / HOOK_EVENTS_REL
        events_ok = events.is_file() and events.stat().st_size > 0
        if changed or drift or not events_ok:
            result.tampered = True
            result.verify_ok = False
            result.error = f"tamper-lock: changed={changed} drift={drift} events_ok={events_ok}"
            return result

        _restore_protected(wt, snapshot_sha, changed)
        if diff:
            _run(["git", "reset", "--soft", base_sha], wt, check=False)
            verify = _run(
                ["hkit", "verify", "--diff", "--ratchet", "--layer", "all", "--repo", str(wt)],
                cwd=wt,
                env=child_env_full,
                check=False,
            )
        else:
            verify = _run(
                ["hkit", "verify", "--ratchet", "--layer", "all", "--repo", str(wt)],
                cwd=wt,
                env=child_env_full,
                check=False,
            )
        result.verify_ok = verify.returncode == 0
        result.ok = result.verify_ok
        if not result.verify_ok:
            result.error = (verify.stderr or verify.stdout).strip()[:500]
        _capture_probe_receipt(repo, wt, result, cycle_id, label)
        return result
    except ProbeError as exc:
        result.error = str(exc)
        return result
    finally:
        result.wall_s = round(time.monotonic() - started, 3)
        if worktree_added:
            _run(["git", "worktree", "remove", "--force", str(wt)], repo, check=False)
