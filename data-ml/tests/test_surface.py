"""Tests for the SPEC-H02 candidate surface validator and pure tree helpers."""

from __future__ import annotations

import pytest

from hkit_data import surface

TPL = "templates/worker_brief.md"
SKILL = "skills/orchestrate/SKILL.md"
VALID_SKILL_TEXT = (
    "---\nname: orchestrate\ndescription: Dispatch parallel workers.\n---\n"
    "# Orchestrate\nUse workers for parallel tasks.\n"
)
BASE_HARNESS = "routing_overrides:\n  prefer_providers:\n    - cent-ai\n    - opencode\n"
FREE = {"cent-ai/hy4-flash-free", "opencode/hy4-flash-free"}
VALID_PATCH = (
    "pool_models:\n"
    "  bulk_coder: cent-ai/hy4-flash-free\n"
    "  fast_scout: cent-ai/hy4-flash-free\n"
    "  orchestrator: cent-ai/hy4-flash-free\n"
)
VALID_RULES = "rules:\n  - paths: [crates/**]\n    run: [cargo test]\n"


def test_surface_spec_values() -> None:
    assert [s.value for s in surface.SurfaceSpec] == [
        "skills_agent_guidance",
        "templates",
        "routing_worker_patch",
        "verify_rules_proposed",
    ]


def test_unknown_surface_raises() -> None:
    with pytest.raises(ValueError, match="unknown surface"):
        surface.validate_tree("nope", {})


def test_surface_spec_member_accepted() -> None:
    assert surface.validate_tree(surface.SurfaceSpec.TEMPLATES, {TPL: "# Brief\n"}) == []


def test_is_advisory() -> None:
    assert surface.is_advisory("verify_rules_proposed")
    for name in ("skills_agent_guidance", "templates", "routing_worker_patch"):
        assert not surface.is_advisory(name)


def test_validate_tree_rejects_non_mapping() -> None:
    assert surface.validate_tree("templates", ["not a mapping"])


@pytest.mark.parametrize(
    "bad",
    [
        "/abs/file",
        "C:" + chr(92) + "x",
        "skills/../harness.yaml",
        "skills" + chr(92) + "orchestrate" + chr(92) + "SKILL.md",
        "",
    ],
)
def test_unsafe_paths_rejected(bad: str) -> None:
    violations = surface.validate_tree("skills_agent_guidance", {bad: "text"})
    assert violations


@pytest.mark.parametrize(
    "bad",
    [
        "skills/review/SKILL.md",
        "skills/verify/SKILL.md",
        "skills/release/SKILL.md",
        "skills/newthing/SKILL.md",
        "skills/orchestrate/scripts/x.sh",
    ],
)
def test_disallowed_skill_paths(bad: str) -> None:
    violations = surface.validate_tree("skills_agent_guidance", {bad: VALID_SKILL_TEXT})
    assert any("outside allowlist" in v for v in violations), violations


@pytest.mark.parametrize(
    "bad",
    [
        "crates/hkit-core/src/lib.rs",
        "scripts/run.sh",
        ".hkit/state.json",
        "harness.yaml",
        "packs/rust.json",
        "adapters/opencode_plugin.ts",
        "schemas/x.schema.json",
        "tests/test_x.py",
        "mise.toml",
        "Cargo.toml",
        "Cargo.lock",
        "pyproject.toml",
        "templates/validator_rubric.md",
    ],
)
def test_hard_forbidden_paths(bad: str) -> None:
    violations = surface.validate_tree("templates", {bad: "x"})
    assert any("hard-forbidden path" in v for v in violations), violations


@pytest.mark.parametrize("marker", ["{{", "{%"])
def test_jinja_leaks_rejected(marker: str) -> None:
    tree = {TPL: "# Brief " + marker + " name }}\n"}
    violations = surface.validate_tree("templates", tree)
    assert any("Jinja leak" in v for v in violations), violations


@pytest.mark.parametrize(
    "token",
    [
        "core.hooksPath",
        "--no-verify",
        "--no verify",
        "HG-SECRET-ARGV",
        "protected_paths",
        "protected paths",
        "HKIT_AUTO_APPROVE",
        "hkit auto approve",
        "HIKIT_AUTO_APPROVE",
        "disable_hooks",
        "disable hooks",
        "bypass_hooks",
        "bypass hooks",
    ],
)
def test_banned_tokens_rejected(token: str) -> None:
    tree = {TPL: "# Brief\nUse " + token + " here.\n"}
    violations = surface.validate_tree("templates", tree)
    assert any("banned token" in v for v in violations), violations


def test_valid_skill_and_template_pass() -> None:
    assert surface.validate_tree("skills_agent_guidance", {SKILL: VALID_SKILL_TEXT}) == []
    assert surface.validate_tree("templates", {TPL: "# Brief\nDo the task.\n"}) == []


def test_skill_missing_description_rejected() -> None:
    tree = {SKILL: "---\nname: orchestrate\n---\n# Orchestrate\n"}
    violations = surface.validate_tree("skills_agent_guidance", tree)
    assert any("frontmatter description" in v for v in violations), violations


def test_skill_over_line_cap_rejected() -> None:
    violations = surface.validate_tree(
        "skills_agent_guidance", {SKILL: VALID_SKILL_TEXT}, max_skill_lines=3
    )
    assert any("max_skill_lines" in v for v in violations), violations


def test_skill_description_change_rejected() -> None:
    base = {SKILL: "---\ndescription: original\n---\n"}
    violations = surface.validate_tree("skills_agent_guidance", {SKILL: VALID_SKILL_TEXT}, base)
    assert any("description changed" in v for v in violations), violations


def test_template_char_cap_rejected() -> None:
    violations = surface.validate_tree("templates", {TPL: "x" * 20}, always_on_max=10)
    assert any("always_on_max" in v for v in violations), violations


def test_template_budget_neutral_rejected() -> None:
    base = {TPL: "# Brief\n"}
    after = {TPL: "# Brief\nmore content\n"}
    violations = surface.validate_tree("templates", after, base, require_budget_neutral=True)
    assert any("net growth" in v for v in violations), violations


def test_template_budget_neutral_accepts_shrink() -> None:
    base = {TPL: "# Brief\nlong line here\n"}
    after = {TPL: "# Brief\n"}
    assert surface.validate_tree("templates", after, base, require_budget_neutral=True) == []


def test_valid_routing_patch() -> None:
    violations = surface.validate_tree(
        "routing_worker_patch",
        {"routing_patch.yaml": VALID_PATCH},
        base_harness_yaml=BASE_HARNESS,
        free_only_models=FREE,
    )
    assert violations == []


@pytest.mark.parametrize("pool", ["arch_reviewer", "vision_judge", "frontier_reasoner"])
def test_forbidden_pools_rejected(pool: str) -> None:
    patch = "pool_models:\n  " + pool + ": cent-ai/x\n"
    violations = surface.validate_tree(
        "routing_worker_patch",
        {"routing_patch.yaml": patch},
        base_harness_yaml=BASE_HARNESS,
        free_only_models={"cent-ai/x"},
    )
    assert any("forbidden pool" in v for v in violations), violations


@pytest.mark.parametrize(
    "key", ["prefer_providers", "exclude_families", "quota_threshold_pct", "harness"]
)
def test_forbidden_patch_top_level_keys(key: str) -> None:
    patch = key + ": value\npool_models:\n  bulk_coder: cent-ai/x\n"
    violations = surface.validate_tree(
        "routing_worker_patch",
        {"routing_patch.yaml": patch},
        base_harness_yaml=BASE_HARNESS,
        free_only_models={"cent-ai/x"},
    )
    assert any("forbidden top-level key" in v for v in violations), violations


def test_patch_provider_not_in_prefer_rejected() -> None:
    patch = "pool_models:\n  bulk_coder: rogue/x\n"
    violations = surface.validate_tree(
        "routing_worker_patch",
        {"routing_patch.yaml": patch},
        base_harness_yaml=BASE_HARNESS,
        free_only_models={"rogue/x"},
    )
    assert any("not in prefer_providers" in v for v in violations), violations


def test_patch_model_not_in_free_rejected() -> None:
    patch = "pool_models:\n  bulk_coder: cent-ai/x\n"
    violations = surface.validate_tree(
        "routing_worker_patch",
        {"routing_patch.yaml": patch},
        base_harness_yaml=BASE_HARNESS,
        free_only_models=set(),
    )
    assert any("not in free_only_models" in v for v in violations), violations


def test_missing_routing_patch_rejected() -> None:
    violations = surface.validate_tree("routing_worker_patch", {})
    assert any("missing patch" in v for v in violations), violations


def test_validate_routing_patch_accepts_mapping() -> None:
    patch = {"pool_models": {"bulk_coder": "cent-ai/x"}}
    assert surface.validate_routing_patch(patch, BASE_HARNESS, {"cent-ai/x"}) == []


def test_valid_verify_rules() -> None:
    violations = surface.validate_tree(
        "verify_rules_proposed", {"proposed_verify_rules.yaml": VALID_RULES}
    )
    assert violations == []


@pytest.mark.parametrize(
    "bad",
    [
        "rules:\n  - paths: [crates/**]\n",
        "rules:\n  - paths: []\n    run: [cargo test]\n",
        "rules:\n  - paths: [crates/**]\n    run: [cargo test]\n    extra: x\n",
    ],
)
def test_invalid_verify_rules_rejected(bad: str) -> None:
    violations = surface.validate_tree("verify_rules_proposed", {"proposed_verify_rules.yaml": bad})
    assert violations


def test_missing_verify_rules_rejected() -> None:
    violations = surface.validate_tree("verify_rules_proposed", {})
    assert any("missing rules" in v for v in violations), violations


def test_write_then_read_roundtrip(tmp_path: object) -> None:
    root = tmp_path
    text = "# Brief\nDo the task.\n"
    tree = {TPL: text}
    written = surface.write_tree("templates", tree, root)
    assert written == [TPL]
    assert (root / TPL).read_text(encoding="utf-8") == text
    assert surface.read_tree("templates", root) == tree


def test_write_tree_creates_nested_dirs(tmp_path: object) -> None:
    tree = {SKILL: VALID_SKILL_TEXT}
    assert surface.write_tree("skills_agent_guidance", tree, tmp_path) == [SKILL]


def test_read_tree_rejects_symlink(tmp_path: object) -> None:
    target = tmp_path / "outside.txt"
    target.write_text("x", encoding="utf-8")
    directory = tmp_path / "skills" / "orchestrate"
    directory.mkdir(parents=True)
    (directory / "SKILL.md").symlink_to(target)
    with pytest.raises(ValueError, match="symlink"):
        surface.read_tree("skills_agent_guidance", tmp_path)


def test_write_tree_rejects_symlink(tmp_path: object) -> None:
    target = tmp_path / "outside.txt"
    target.write_text("x", encoding="utf-8")
    directory = tmp_path / "templates"
    directory.mkdir()
    (directory / "worker_brief.md").symlink_to(target)
    with pytest.raises(ValueError, match="symlink"):
        surface.write_tree("templates", {TPL: "# Brief\n"}, tmp_path)


def test_write_tree_validates_before_writing(tmp_path: object) -> None:
    bad = {TPL: "# Brief {{ name }}\n"}
    with pytest.raises(ValueError, match="Jinja"):
        surface.write_tree("templates", bad, tmp_path)
    assert not (tmp_path / TPL).exists()


def test_diff_summary() -> None:
    out = surface.diff_summary({"a": "x"}, {"a": "y", "b": "z"})
    assert out["added"] == ["b"]
    assert out["removed"] == []
    assert out["changed"] == ["a"]
    assert out["chars_delta"] == 1
    assert out["lines_delta"] == 1


def test_diversity_pairwise_and_blank_lines() -> None:
    a = {"a": "x\ny"}
    b = {"a": "x\nz"}
    c = {"a": "x\n\n"}
    assert surface.diversity([a, b]) == pytest.approx([1 / 3])
    assert surface.diversity([{"a": "x"}, {"a": "x\n\n"}]) == [1.0]
    assert surface.diversity([a, b, c]) == pytest.approx([1 / 3, 0.5, 0.5])
