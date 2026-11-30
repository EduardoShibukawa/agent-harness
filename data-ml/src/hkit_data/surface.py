"""Strict SPEC-H02 candidate surface (allowlist, path safety, validator) and tree helpers.

A "tree" is a ``{relative_path: text}`` mapping; only read/write touch the filesystem.
"""

from __future__ import annotations

import re
from collections.abc import Collection, Mapping, Sequence
from enum import Enum
from pathlib import Path, PurePosixPath
from typing import Any

from jsonschema import Draft202012Validator

from hkit_data.verify_common import load_schema


class SurfaceSpec(Enum):
    SKILLS_AGENT_GUIDANCE = "skills_agent_guidance"
    TEMPLATES = "templates"
    ROUTING_WORKER_PATCH = "routing_worker_patch"
    VERIFY_RULES_PROPOSED = "verify_rules_proposed"
    PROJECT_SKILLS = "project_skills"


ALLOWED_FILES: dict[SurfaceSpec, frozenset[str]] = {
    SurfaceSpec.SKILLS_AGENT_GUIDANCE: frozenset(
        {"skills/orchestrate/SKILL.md", "skills/reflect/SKILL.md"}
    ),
    SurfaceSpec.TEMPLATES: frozenset({"templates/worker_brief.md"}),
    SurfaceSpec.ROUTING_WORKER_PATCH: frozenset({"routing_patch.yaml"}),
    SurfaceSpec.VERIFY_RULES_PROPOSED: frozenset({"proposed_verify_rules.yaml"}),
    # PROJECT_SKILLS uses a dynamic glob (see ``_valid_project_skill_path``).
    SurfaceSpec.PROJECT_SKILLS: frozenset(),
}

ADVISORY_SURFACES = frozenset({SurfaceSpec.VERIFY_RULES_PROPOSED})
ALLOWED_POOL_MODELS = ("bulk_coder", "fast_scout", "orchestrator")
FORBIDDEN_POOL_MODELS = ("arch_reviewer", "vision_judge", "frontier_reasoner")
HARD_FORBIDDEN_PATHS = (
    "crates/",
    "scripts/",
    ".hkit/",
    "harness.yaml",
    "packs/",
    "adapters/",
    "schemas/",
    "tests/",
    "mise.toml",
    "Cargo.toml",
    "Cargo.lock",
    "pyproject.toml",
    "templates/validator_rubric.md",
)
BANNED_TOKENS = (
    "core.hooksPath",
    "--no-verify",
    "HG-",
    "protected_paths",
    "HKIT_AUTO_APPROVE",
    "HIKIT_AUTO_APPROVE",
    "disable_hooks",
    "bypass_hooks",
)
JINJA_MARKERS = ("{{", "{%")
DEFAULT_MAX_SKILL_LINES = 200
DEFAULT_ALWAYS_ON_MAX = 4000
PROJECT_SKILL_SLUG_RE = re.compile(r"^[a-z0-9][a-z0-9_-]{1,48}$")
PROJECT_SKILL_PATH_RE = re.compile(r"^\.hkit/skills/([^/]+)/SKILL\.md$")
GRADER_SKILL_SLUGS = frozenset({"review", "verify", "release"})


def _coerce_surface(surface: SurfaceSpec | str) -> SurfaceSpec:
    if isinstance(surface, SurfaceSpec):
        return surface
    try:
        return SurfaceSpec(surface)
    except ValueError as exc:
        raise ValueError(f"unknown surface: {surface}") from exc


def is_advisory(surface: SurfaceSpec | str) -> bool:
    """Only ``verify_rules_proposed`` is advisory; it never gates a stop hook."""
    return _coerce_surface(surface) in ADVISORY_SURFACES


def _path_violation(path: object) -> str | None:
    if not isinstance(path, str) or not path:
        return "empty path"
    if path.startswith("/") or re.match(r"^[A-Za-z]:", path):
        return f"absolute path: {path}"
    if "\\" in path:
        return f"backslash in path: {path}"
    if ".." in PurePosixPath(path).parts:
        return f"traversal path: {path}"
    return None


def _valid_project_skill_path(path: str) -> bool:
    """Only ``.hkit/skills/<slug>/SKILL.md`` with a non-grader, non-``hkit-`` slug."""
    match = PROJECT_SKILL_PATH_RE.fullmatch(path)
    if match is None:
        return False
    slug = match.group(1)
    if PROJECT_SKILL_SLUG_RE.fullmatch(slug) is None:
        return False
    return slug not in GRADER_SKILL_SLUGS and not slug.startswith("hkit-")


def _symlink_violation(root: Path, rel: str) -> str | None:
    current = root
    if current.is_symlink():
        return f"symlink root: {root}"
    for part in PurePosixPath(rel).parts:
        current = current / part
        if current.is_symlink():
            return f"symlink in path: {rel}"
    return None


def _text_violations(path: str, text: str) -> list[str]:
    out: list[str] = []
    for marker in JINJA_MARKERS:
        if marker in text:
            out.append(f"{path}: Jinja leak {marker!r}")
    low = text.lower()
    squashed = re.sub(r"[\s_-]", "", low)
    for token in BANNED_TOKENS:
        needle = re.sub(r"[\s_-]", "", token.lower())
        hit = "hg-" in low if token == "HG-" else token.lower() in low or needle in squashed
        if hit:
            out.append(f"{path}: banned token {token!r}")
    return out


def _frontmatter(text: str) -> dict[str, str]:
    lines = text.splitlines()
    if not lines or lines[0].strip() != "---":
        return {}
    end = next((i for i in range(1, len(lines)) if lines[i].strip() == "---"), None)
    if end is None:
        return {}
    fields: dict[str, str] = {}
    for line in lines[1:end]:
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        key, sep, value = line.partition(":")
        if not sep or not key.strip():
            return {}
        fields[key.strip()] = value.strip().strip("\"'")
    return fields


def _strip_comment(line: str) -> str:
    out: list[str] = []
    quote = ""
    for i, ch in enumerate(line):
        if quote:
            out.append(ch)
            if ch == quote:
                quote = ""
            continue
        if ch in "\"'":
            quote = ch
            out.append(ch)
            continue
        if ch == "#" and (i == 0 or line[i - 1].isspace()):
            break
        out.append(ch)
    return "".join(out).rstrip()


def _scalar(value: str) -> Any:
    value = value.strip()
    if len(value) >= 2 and value[0] == value[-1] and value[0] in "\"'":
        return value[1:-1]
    if value.startswith("[") and value.endswith("]"):
        inner = value[1:-1].strip()
        return [_scalar(part) for part in inner.split(",")] if inner else []
    return value


def _is_kv(item: str) -> bool:
    return ":" in item and not item.startswith(("[", '"', "'"))


def _parse_yaml(text: str) -> Any:
    """Parse the YAML subset used by harness/patch files (nested maps, lists, flow lists)."""
    lines: list[tuple[int, str]] = []
    for raw in text.splitlines():
        stripped = _strip_comment(raw)
        if stripped.strip():
            indent = len(stripped) - len(stripped.lstrip(" "))
            lines.append((indent, stripped.strip()))
    if not lines:
        return {}
    value, _ = _parse_block(lines, 0, lines[0][0])
    return value


def _parse_block(lines: list[tuple[int, str]], pos: int, indent: int) -> tuple[Any, int]:
    if lines[pos][1].startswith("- ") or lines[pos][1] == "-":
        result: list[Any] = []
        while (
            pos < len(lines)
            and lines[pos][0] == indent
            and (lines[pos][1].startswith("- ") or lines[pos][1] == "-")
        ):
            item = lines[pos][1][1:].strip()
            pos += 1
            if not item:
                if pos < len(lines) and lines[pos][0] > indent:
                    sub, pos = _parse_block(lines, pos, lines[pos][0])
                    result.append(sub)
                else:
                    result.append(None)
            elif _is_kv(item):
                key, _, val = item.partition(":")
                entry: dict[str, Any] = {key.strip(): _scalar(val) if val.strip() else None}
                if pos < len(lines) and lines[pos][0] > indent:
                    sub, pos = _parse_block(lines, pos, lines[pos][0])
                    if isinstance(sub, dict):
                        entry.update(sub)
                result.append(entry)
            else:
                result.append(_scalar(item))
        return result, pos
    result_dict: dict[str, Any] = {}
    while pos < len(lines) and lines[pos][0] == indent and not lines[pos][1].startswith("- "):
        key, sep, val = lines[pos][1].partition(":")
        if not sep:
            pos += 1
            continue
        val = val.strip()
        pos += 1
        if not val:
            if pos < len(lines) and lines[pos][0] > indent:
                sub, pos = _parse_block(lines, pos, lines[pos][0])
                result_dict[_scalar(key.strip())] = sub
            else:
                result_dict[_scalar(key.strip())] = None
        else:
            result_dict[_scalar(key.strip())] = _scalar(val)
    return result_dict, pos


def _prefer_providers(base: str | Mapping[str, Any]) -> set[str]:
    data = _parse_yaml(base) if isinstance(base, str) else base
    if not isinstance(data, Mapping):
        return set()
    overrides = data.get("routing_overrides", {})
    if not isinstance(overrides, Mapping):
        return set()
    providers = overrides.get("prefer_providers", [])
    return set(providers) if isinstance(providers, (list, tuple, set)) else set()


def validate_routing_patch(
    patch: str | Mapping[str, Any] | None,
    base_harness_yaml: str | Mapping[str, Any] | None = None,
    free_only_models: Collection[str] | None = None,
) -> list[str]:
    """Field-level patch validation for ``routing_patch.yaml`` (never active ``harness.yaml``)."""
    if patch is None:
        return ["routing_patch.yaml: missing patch"]
    data = _parse_yaml(patch) if isinstance(patch, str) else patch
    out: list[str] = []
    if not isinstance(data, Mapping):
        return ["routing_patch.yaml: patch must be a mapping"]
    for key in data:
        if key != "pool_models":
            out.append(f"routing_patch.yaml: forbidden top-level key {key!r}")
    pools = data.get("pool_models")
    if not isinstance(pools, Mapping):
        out.append("routing_patch.yaml: pool_models must be a mapping")
        return out
    prefer = _prefer_providers(base_harness_yaml) if base_harness_yaml is not None else None
    free = set(free_only_models) if free_only_models is not None else None
    for name, slug in pools.items():
        if name in FORBIDDEN_POOL_MODELS:
            out.append(f"routing_patch.yaml: forbidden pool {name!r}")
        elif name not in ALLOWED_POOL_MODELS:
            out.append(f"routing_patch.yaml: unknown pool {name!r}")
        if not isinstance(slug, str) or "/" not in slug:
            out.append(f"routing_patch.yaml: pool {name!r} needs 'provider/model' slug")
            continue
        provider = slug.split("/", 1)[0]
        if prefer is not None and provider not in prefer:
            out.append(f"routing_patch.yaml: provider {provider!r} not in prefer_providers")
        if free is not None and slug not in free:
            out.append(f"routing_patch.yaml: model {slug!r} not in free_only_models")
    return out


def _validate_skills(
    tree: Mapping[str, str], base_tree: Mapping[str, str], max_lines: int
) -> list[str]:
    out: list[str] = []
    for path, text in tree.items():
        count = len(text.splitlines())
        if count > max_lines:
            out.append(f"{path}: {count} lines > max_skill_lines {max_lines}")
        fields = _frontmatter(text)
        if not fields.get("description"):
            out.append(f"{path}: missing YAML frontmatter description")
        base_text = base_tree.get(path)
        if base_text is not None:
            base_desc = _frontmatter(base_text).get("description")
            if base_desc and fields.get("description") != base_desc:
                out.append(f"{path}: frontmatter description changed")
    return out


def _validate_templates(
    tree: Mapping[str, str],
    base_tree: Mapping[str, str] | None,
    require_budget_neutral: bool,
    always_on_max: int,
) -> list[str]:
    out: list[str] = []
    for path, text in tree.items():
        if len(text) > always_on_max:
            out.append(f"{path}: {len(text)} chars > always_on_max {always_on_max}")
        if require_budget_neutral:
            base_text = (base_tree or {}).get(path)
            if base_text is None:
                out.append(f"{path}: missing base for budget-neutral check")
            elif len(text) > len(base_text):
                out.append(f"{path}: net growth {len(text) - len(base_text)} chars > 0")
    return out


def _validate_verify_rules(text: str | None) -> list[str]:
    if text is None:
        return ["proposed_verify_rules.yaml: missing rules"]
    data = _parse_yaml(text)
    rules = data.get("rules") if isinstance(data, Mapping) else data
    if not isinstance(rules, list) or not rules:
        return ["proposed_verify_rules.yaml: expected non-empty list of pathCommandRule"]
    schema = {
        "$defs": load_schema("harness_config.schema.json")["$defs"],
        "$ref": "#/$defs/pathCommandRule",
    }
    validator = Draft202012Validator(schema)
    out: list[str] = []
    for index, rule in enumerate(rules):
        for error in sorted(validator.iter_errors(rule), key=lambda err: list(err.path)):
            out.append(f"proposed_verify_rules.yaml[{index}]: {error.message}")
    return out


def validate_tree(
    surface: SurfaceSpec | str,
    tree: Mapping[str, str],
    base_tree: Mapping[str, str] | None = None,
    *,
    require_budget_neutral: bool = False,
    always_on_max: int = DEFAULT_ALWAYS_ON_MAX,
    max_skill_lines: int = DEFAULT_MAX_SKILL_LINES,
    base_harness_yaml: str | Mapping[str, Any] | None = None,
    free_only_models: Collection[str] | None = None,
) -> list[str]:
    """Return every structural violation for ``tree``; an empty list means valid."""
    spec = _coerce_surface(surface)
    if not isinstance(tree, Mapping):
        return ["tree must be a path->text mapping"]
    allowed = ALLOWED_FILES[spec]
    violations: list[str] = []
    clean: dict[str, str] = {}
    for path, text in tree.items():
        issue = _path_violation(path)
        if issue:
            violations.append(issue)
            continue
        project_skill = spec is SurfaceSpec.PROJECT_SKILLS and _valid_project_skill_path(path)
        if path not in allowed and not project_skill:
            hard = any(path.startswith(p) or path == p for p in HARD_FORBIDDEN_PATHS)
            kind = "hard-forbidden path" if hard else "outside allowlist"
            violations.append(f"{path}: {kind} for {spec.value}")
            continue
        if not isinstance(text, str):
            violations.append(f"{path}: content must be str")
            continue
        hits = _text_violations(path, text)
        if hits:
            violations.extend(hits)
            continue
        clean[path] = text
    if spec is SurfaceSpec.SKILLS_AGENT_GUIDANCE:
        violations.extend(_validate_skills(clean, base_tree or {}, max_skill_lines))
    elif spec is SurfaceSpec.TEMPLATES:
        violations.extend(
            _validate_templates(clean, base_tree, require_budget_neutral, always_on_max)
        )
    elif spec is SurfaceSpec.ROUTING_WORKER_PATCH:
        patch = clean.get("routing_patch.yaml")
        violations.extend(validate_routing_patch(patch, base_harness_yaml, free_only_models))
    elif spec is SurfaceSpec.VERIFY_RULES_PROPOSED:
        violations.extend(_validate_verify_rules(clean.get("proposed_verify_rules.yaml")))
    elif spec is SurfaceSpec.PROJECT_SKILLS:
        violations.extend(_validate_skills(clean, base_tree or {}, max_skill_lines))
        # Lazy imports: evidence.py imports surface.py at module top level.
        from hkit_data.evidence import assert_no_protected_paths
        from hkit_data.medallion import redact_text

        for path, text in clean.items():
            if redact_text(text)[1] != 0:
                violations.append(f"{path}: raw secret/PII not redacted")
            try:
                assert_no_protected_paths(text)
            except ValueError as exc:
                violations.append(f"{path}: {exc}")
    return violations


def read_tree(surface: SurfaceSpec | str, root_dir: str | Path) -> dict[str, str]:
    """Read allowlisted files present under ``root_dir``; missing files are skipped.

    ``PROJECT_SKILLS`` deliberately skips the (empty) static allowlist and globs
    every valid ``.hkit/skills/<slug>/SKILL.md`` instead.
    """
    spec = _coerce_surface(surface)
    root = Path(root_dir)
    tree: dict[str, str] = {}
    paths: Sequence[str]
    if spec is SurfaceSpec.PROJECT_SKILLS:
        skills_root = root / ".hkit" / "skills"
        paths = (
            candidate.relative_to(root).as_posix()
            for candidate in sorted(skills_root.glob("*/SKILL.md"))
            if _valid_project_skill_path(candidate.relative_to(root).as_posix())
        )
    else:
        paths = sorted(ALLOWED_FILES[spec])
    for rel in paths:
        target = root / rel
        if not target.is_file():
            continue
        issue = _symlink_violation(root, rel)
        if issue:
            raise ValueError(issue)
        tree[rel] = target.read_text(encoding="utf-8")
    return tree


def write_tree(
    surface: SurfaceSpec | str, tree: Mapping[str, str], dest_dir: str | Path
) -> list[str]:
    """Validate then materialize ``tree`` under ``dest_dir``; return written paths."""
    spec = _coerce_surface(surface)
    violations = validate_tree(spec, tree)
    if violations:
        raise ValueError("; ".join(violations))
    root = Path(dest_dir)
    written: list[str] = []
    for rel in sorted(tree):
        issue = _symlink_violation(root, rel)
        if issue:
            raise ValueError(issue)
        target = root / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(tree[rel], encoding="utf-8")
        written.append(rel)
    return written


def diff_summary(before: Mapping[str, str], after: Mapping[str, str]) -> dict[str, Any]:
    """Deterministic, scalar-only description of path/content changes between two trees."""
    return {
        "added": sorted(set(after) - set(before)),
        "removed": sorted(set(before) - set(after)),
        "changed": sorted(p for p in set(before) & set(after) if before[p] != after[p]),
        "chars_delta": sum(len(v) for v in after.values()) - sum(len(v) for v in before.values()),
        "lines_delta": sum(len(v.splitlines()) for v in after.values())
        - sum(len(v.splitlines()) for v in before.values()),
    }


def diversity(trees: Sequence[Mapping[str, str]]) -> list[float]:
    """Pairwise line-Jaccard similarity, ordered (0,1), ..., (n-2,n-1); blanks ignored.

    Two empty line sets score 1.0; callers derive aggregates (e.g. ``1 - min(values)``).
    """
    sets = [
        {line for text in tree.values() for line in text.splitlines() if line.strip()}
        for tree in trees
    ]
    values: list[float] = []
    for i in range(len(sets)):
        for j in range(i + 1, len(sets)):
            union = sets[i] | sets[j]
            values.append(len(sets[i] & sets[j]) / len(union) if union else 1.0)
    return values
