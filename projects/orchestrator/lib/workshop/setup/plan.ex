defmodule Workshop.Setup.Plan do
  @moduledoc "Builds a dry-run setup plan from inspection data."
  alias Workshop.Setup.Inspect

  @type plan :: %{
          required_checks: [String.t()],
          branch_protection: :available | :unavailable_on_plan,
          rulesets: :available | :unavailable_on_plan,
          merge_queue: :available | :unavailable_on_plan,
          auto_merge: :disabled,
          rollback_steps: [String.t()],
          proposed_workflows: [String.t()],
          existing_workflows: [String.t()],
          labels: [String.t()],
          codeowners: String.t() | nil
        }

  @spec build(Inspect.inspection()) :: plan()
  def build(i) do
    checks =
      [
        "Lint (fmt + clippy)",
        "Test (test-all)",
        "Verify (hkit verify --diff --ratchet --layer all)"
      ] ++
        if(File.exists?(Path.join(["projects", "orchestrator"])),
          do: ["Workshop (format + compile + test)"],
          else: []
        ) ++
        ["Secret Scan (gitleaks)"]

    existing = MapSet.new(i.existing_workflows)

    %{
      required_checks: checks,
      branch_protection: i.plan_capabilities.branch_protection,
      rulesets: i.plan_capabilities.rulesets,
      merge_queue: i.plan_capabilities.merge_queue,
      auto_merge: :disabled,
      rollback_steps: rollback(),
      proposed_workflows:
        Enum.filter([".github/workflows/ci.yml"], fn w -> not MapSet.member?(existing, w) end),
      existing_workflows: i.existing_workflows,
      labels: labels(),
      codeowners: nil
    }
  end

  defp rollback,
    do: [
      "Remove created workflow files from .github/workflows/",
      "Delete branch protection rules (if applied)",
      "Delete rulesets (if applied)",
      "Remove merge queue configuration (if applied)",
      "Remove auto-merge enablement (if applied)",
      "Remove labels created by setup",
      "Restore previous CODEOWNERS (if modified)"
    ]

  defp labels,
    do: [
      "workshop:ci-required",
      "workshop:auto-merge-eligible",
      "workshop:blocked",
      "risk:critical",
      "risk:high",
      "risk:medium",
      "risk:low"
    ]

  @spec hash(plan()) :: String.t()
  def hash(p) do
    canonical = Enum.sort(Map.to_list(p)) |> Enum.into(%{}) |> JSON.encode!()
    :crypto.hash(:sha256, canonical) |> Base.encode16(case: :lower)
  end

  @spec format_text(plan()) :: String.t()
  def format_text(p) do
    [
      "=== WORKSHOP.SETUP DRY-RUN PLAN ===",
      "",
      "Required checks:",
      Enum.map_join(p.required_checks, "\n", fn c -> "  - #{c}" end),
      "",
      "Branch protection: #{inspect(p.branch_protection)}",
      "Rulesets: #{inspect(p.rulesets)}",
      "Merge queue: #{inspect(p.merge_queue)}",
      "Auto-merge: #{inspect(p.auto_merge)}",
      "",
      "Proposed workflows:",
      Enum.map_join(p.proposed_workflows, "\n", fn w -> "  - #{w}" end),
      "",
      "Labels to create:",
      Enum.map_join(p.labels, "\n", fn l -> "  - #{l}" end),
      "",
      "Rollback steps:",
      Enum.map_join(p.rollback_steps, "\n", fn s -> "  - #{s}" end),
      "",
      "Plan hash: #{hash(p)}"
    ]
    |> Enum.join("\n")
  end

  @spec verify(Inspect.inspection(), plan()) :: %{drift: [String.t()], ok: boolean()}
  def verify(ci, op) do
    cp = build(ci)

    drift =
      cond do
        cp.required_checks != op.required_checks -> ["required_checks changed"]
        cp.branch_protection != op.branch_protection -> ["branch_protection capability changed"]
        cp.rulesets != op.rulesets -> ["rulesets capability changed"]
        cp.merge_queue != op.merge_queue -> ["merge_queue capability changed"]
        cp.auto_merge != op.auto_merge -> ["auto_merge changed (should remain disabled)"]
        cp.existing_workflows != op.existing_workflows -> ["existing_workflows changed"]
        cp.proposed_workflows != op.proposed_workflows -> ["proposed_workflows changed"]
        cp.labels != op.labels -> ["labels changed"]
        cp.codeowners != op.codeowners -> ["codeowners changed"]
        true -> []
      end

    %{drift: drift, ok: drift == []}
  end
end
