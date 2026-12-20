defmodule Workshop.Setup.PlanTest do
  use ExUnit.Case

  alias Workshop.Setup.Plan

  # SPEC-H64:AC-6
  test "inspect: GitHub Free 403 -> unavailable_on_plan in plan" do
    i = %{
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
      secret_names: []
    }

    p = Plan.build(i)
    assert p.branch_protection == :unavailable_on_plan
    assert p.rulesets == :unavailable_on_plan
    assert p.merge_queue == :unavailable_on_plan
  end

  # SPEC-H64:AC-6
  # SPEC-H64:AC-3 — auto-merge stays off by default in MVP.
  # SPEC-H66:AC-2 — CI/setup recipe: dry-run plan, required checks, auto-merge disabled.
  test "plan: auto_merge is always disabled" do
    i = %{
      remote: "git@github.com:owner/repo.git",
      default_branch: "main",
      visibility: :private,
      plan_capabilities: %{
        branch_protection: :available,
        rulesets: :available,
        merge_queue: :available
      },
      existing_workflows: [],
      mise_tasks: [],
      bun_scripts: [],
      harness_yaml_present: false,
      secret_names: []
    }

    p = Plan.build(i)
    assert p.auto_merge == :disabled
  end

  # SPEC-H64:AC-6
  test "plan: required checks include base + workshop when orchestrator exists" do
    i = %{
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
      secret_names: []
    }

    p = build_from_repo_root(i)

    assert p.required_checks == [
             "Lint (fmt + clippy)",
             "Test (test-all)",
             "Verify (hkit verify --diff --ratchet --layer all)",
             "Workshop (format + compile + test)",
             "Secret Scan (gitleaks)"
           ]

    assert "Lint (fmt + clippy)" in p.required_checks
    assert "Test (test-all)" in p.required_checks
    assert "Verify (hkit verify --diff --ratchet --layer all)" in p.required_checks
    assert "Workshop (format + compile + test)" in p.required_checks
    assert "Secret Scan (gitleaks)" in p.required_checks

    old_labels = [
      "lint (fmt+clippy)",
      "test (mise run test-all)",
      "verify (hkit verify --diff --ratchet --layer all)",
      "workshop (format/compile -W/test)",
      "secret-scan (gitleaks)"
    ]

    refute Enum.any?(old_labels, &(&1 in p.required_checks))
  end

  # Plan.build/1 resolves the orchestrator path against the working directory and
  # mix test runs inside projects/orchestrator, so run from the repo root to
  # exercise the conditional Workshop check (AC-6).
  defp build_from_repo_root(inspection) do
    original = File.cwd!()

    try do
      File.cd!(Path.expand("../..", original))
      Plan.build(inspection)
    after
      File.cd!(original)
    end
  end

  # SPEC-H64:AC-6
  test "plan: hash is deterministic for same inspection" do
    i = %{
      remote: "git@github.com:owner/repo.git",
      default_branch: "main",
      visibility: :private,
      plan_capabilities: %{
        branch_protection: :unavailable_on_plan,
        rulesets: :unavailable_on_plan,
        merge_queue: :unavailable_on_plan
      },
      existing_workflows: [".github/workflows/ci.yml"],
      mise_tasks: ["test"],
      bun_scripts: ["build"],
      harness_yaml_present: true,
      secret_names: ["TOKEN"]
    }

    p1 = Plan.build(i)
    p2 = Plan.build(i)
    assert Plan.hash(p1) == Plan.hash(p2)
  end

  # SPEC-H64:AC-6
  test "plan: secret names never appear in plan output" do
    i = %{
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
      secret_names: ["GH_TOKEN", "SECRET_VALUE"]
    }

    p = Plan.build(i)
    refute String.contains?(Plan.format_text(p), "GH_TOKEN")
    refute String.contains?(JSON.encode!(p), "SECRET_VALUE")
  end

  # SPEC-H64:AC-6
  test "verify: detects drift when workflows change" do
    orig_i = %{
      remote: "git@github.com:owner/repo.git",
      default_branch: "main",
      visibility: :private,
      plan_capabilities: %{
        branch_protection: :unavailable_on_plan,
        rulesets: :unavailable_on_plan,
        merge_queue: :unavailable_on_plan
      },
      existing_workflows: [".github/workflows/ci.yml"],
      mise_tasks: [],
      bun_scripts: [],
      harness_yaml_present: false,
      secret_names: []
    }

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
    i = %{
      remote: "git@github.com:owner/repo.git",
      default_branch: "main",
      visibility: :private,
      plan_capabilities: %{
        branch_protection: :available,
        rulesets: :available,
        merge_queue: :available
      },
      existing_workflows: [],
      mise_tasks: [],
      bun_scripts: [],
      harness_yaml_present: false,
      secret_names: []
    }

    p = Plan.build(i) |> Map.put(:auto_merge, :enabled)
    assert not Plan.verify(i, p).ok
    assert "auto_merge changed (should remain disabled)" in Plan.verify(i, p).drift
  end

  # SPEC-H64:AC-6
  test "verify: no drift when inspection unchanged" do
    i = %{
      remote: "git@github.com:owner/repo.git",
      default_branch: "main",
      visibility: :private,
      plan_capabilities: %{
        branch_protection: :unavailable_on_plan,
        rulesets: :unavailable_on_plan,
        merge_queue: :unavailable_on_plan
      },
      existing_workflows: [".github/workflows/ci.yml"],
      mise_tasks: ["test"],
      bun_scripts: ["build"],
      harness_yaml_present: true,
      secret_names: ["TOKEN"]
    }

    p = Plan.build(i)
    assert Plan.verify(i, p).ok
    assert Plan.verify(i, p).drift == []
  end
end

defmodule Workshop.Setup.IntegrationTest do
  use ExUnit.Case

  setup do
    # Skip if gh auth is not available
    case System.cmd("gh", ["auth", "status"], stderr_to_stdout: true) do
      {_, 0} ->
        :ok

      _ ->
        {:skip, "gh auth not available, skipping integration test"}
    end
  end

  # SPEC-H64:AC-6
  @tag :integration
  @tag :requires_gh
  test "real dry-run on this repo: exit 0, auto_merge disabled, protection unavailable_on_plan" do
    worktree = File.cwd!()

    {output, exit_code} =
      System.cmd("mix", ["workshop.setup", "--json"], cd: worktree, stderr_to_stdout: false)

    assert exit_code == 0, "Expected exit 0, got #{exit_code}: #{output}"

    plan = JSON.decode!(output)

    assert plan["auto_merge"] == "disabled",
           "Expected auto_merge: 'disabled', got #{inspect(plan["auto_merge"])}"

    assert plan["branch_protection"] == "unavailable_on_plan",
           "Expected branch_protection: 'unavailable_on_plan', got #{inspect(plan["branch_protection"])}"

    assert is_list(plan["required_checks"]), "required_checks should be a list"
    assert plan["required_checks"] != [], "required_checks should not be empty"
  end
end
