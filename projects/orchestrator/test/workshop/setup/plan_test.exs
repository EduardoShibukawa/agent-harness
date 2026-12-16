defmodule Workshop.Setup.PlanTest do
  use ExUnit.Case
  alias Workshop.Setup.Plan

  @base_inspection %{
    remote: "git@github.com:owner/repo.git",
    default_branch: "main",
    visibility: :private,
    plan_capabilities: %{
      branch_protection: :unavailable_on_plan,
      rulesets: :unavailable_on_plan,
      merge_queue: :unavailable_on_plan
    },
    existing_workflows: [],
    mise_tasks: [],
    bun_scripts: [],
    harness_yaml_present: false,
    secret_names: [],
    protected_paths: []
  }

  # SPEC-H64:AC-6
  test "inspect: GitHub Free 403 -> unavailable_on_plan in plan" do
    i =
      Map.put(@base_inspection, :plan_capabilities, %{
        branch_protection: :unavailable_on_plan,
        rulesets: :unavailable_on_plan,
        merge_queue: :unavailable_on_plan
      })

    p = Plan.build(i)
    assert p.branch_protection == :unavailable_on_plan
    assert p.rulesets == :unavailable_on_plan
    assert p.merge_queue == :unavailable_on_plan
  end

  # SPEC-H64:AC-6
  test "plan: auto_merge is always disabled" do
    p = Plan.build(@base_inspection)
    assert p.auto_merge == :disabled
  end

  # SPEC-H64:AC-6
  test "plan: required checks include base + workshop when orchestrator exists" do
    p = Plan.build(@base_inspection)
    assert "lint (fmt+clippy)" in p.required_checks
    assert "test (mise run test-all)" in p.required_checks
    assert "verify (hkit verify --diff --ratchet --layer all)" in p.required_checks
    assert "secret-scan (gitleaks)" in p.required_checks
  end

  # SPEC-H64:AC-6
  test "plan: hash is deterministic for same inspection" do
    p1 = Plan.build(@base_inspection)
    p2 = Plan.build(@base_inspection)
    assert Plan.hash(p1) == Plan.hash(p2)
  end

  # SPEC-H64:AC-6
  test "plan: secret names never appear in plan output" do
    i = Map.put(@base_inspection, :secret_names, ["GH_TOKEN", "SECRET_VALUE"])
    p = Plan.build(i)
    refute String.contains?(Plan.format_text(p), "GH_TOKEN")
    refute String.contains?(JSON.encode!(p), "SECRET_VALUE")
  end

  # SPEC-H64:AC-6
  test "verify: detects drift when workflows change" do
    orig_i = Map.put(@base_inspection, :existing_workflows, [".github/workflows/ci.yml"])

    curr_i =
      Map.put(orig_i, :existing_workflows, [
        ".github/workflows/ci.yml",
        ".github/workflows/new.yml"
      ])

    assert not Plan.verify(curr_i, Plan.build(orig_i)).ok
    assert "existing_workflows changed" in Plan.verify(curr_i, Plan.build(orig_i)).drift
  end

  # SPEC-H64:AC-6
  test "verify: detects drift when auto_merge changes" do
    p = Plan.build(@base_inspection) |> Map.put(:auto_merge, :enabled)
    assert not Plan.verify(@base_inspection, p).ok
    assert "auto_merge changed (should remain disabled)" in Plan.verify(@base_inspection, p).drift
  end

  # SPEC-H64:AC-6
  test "verify: no drift when inspection unchanged" do
    p = Plan.build(@base_inspection)
    assert Plan.verify(@base_inspection, p).ok
    assert Plan.verify(@base_inspection, p).drift == []
  end
end
