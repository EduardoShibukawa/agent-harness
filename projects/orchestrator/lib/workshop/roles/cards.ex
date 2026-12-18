defmodule Workshop.Roles.Cards do
  @moduledoc """
  Role cards for the seven ADLC lifecycle stages (SPEC-H65 §3, AC-4): each card names the
  stage's inputs, allowed capabilities (a subset of `Workshop.Capabilities.Registry`),
  deterministic checks, outputs, forbidden actions and the T7 eval task that measures the
  role. One pure module: definitions only, no runtime and no I/O. Eval tasks are reused
  across stages on purpose until measured role evals justify a split (AC-4: start small).
  """

  @type stage :: :intent | :design | :implement | :verify | :review | :docs | :retro

  @type card :: %{
          stage: stage(),
          inputs: [String.t()],
          allowed_capabilities: [String.t()],
          deterministic_checks: [String.t()],
          outputs: [String.t()],
          forbidden_actions: [String.t()],
          eval_task: String.t()
        }

  @stages [:intent, :design, :implement, :verify, :review, :docs, :retro]

  @cards [
    %{
      stage: :intent,
      inputs: ["user intent", "constraints", "existing modules and typespecs", "references"],
      allowed_capabilities: ["repo.read_file", "repo.search", "state.task_get"],
      deterministic_checks: [
        "intent_contract required fields",
        "mix compile --warnings-as-errors"
      ],
      outputs: ["intent_contract", "answers to open questions or an escalation"],
      forbidden_actions: [
        "writing code before intent is understood",
        "materializing tasks before JUDGE PASS (ADR-H12)"
      ],
      eval_task: "escalation_packet"
    },
    %{
      stage: :design,
      inputs: ["intent_contract", "open questions", "spec and ADR references"],
      allowed_capabilities: ["repo.read_file", "repo.search"],
      deterministic_checks: ["design packet required fields", "AC recipes per SPEC-H66"],
      outputs: ["design packet", "FR/NFR", "stack", "milestones", "draft tasks", "AC recipes"],
      forbidden_actions: [
        "dispatching tasks before JUDGE PASS",
        "inventing new Mix apps or umbrellas without an ADR"
      ],
      eval_task: "escalation_packet"
    },
    %{
      stage: :implement,
      inputs: ["task", "spec", "design packet", "file pointers", "recent failures"],
      allowed_capabilities: [
        "repo.read_file",
        "repo.search",
        "state.task_get",
        "harness.fast_check"
      ],
      deterministic_checks: [
        "mix format --check-formatted",
        "mix compile --warnings-as-errors",
        "mix test"
      ],
      outputs: ["slice code", "tests"],
      forbidden_actions: [
        "Code.eval_string of untrusted model text in the main BEAM",
        "silent rescue",
        "dynamic atoms"
      ],
      eval_task: "event_log_version_conflict"
    },
    %{
      stage: :verify,
      inputs: ["diff", "acceptance criteria", "design packet", "receipts"],
      allowed_capabilities: ["repo.read_file", "repo.search", "state.task_get", "harness.verify"],
      deterministic_checks: ["mix test", "doctests", "mix compile --warnings-as-errors"],
      outputs: ["verification receipts", "verdict"],
      forbidden_actions: [
        "accepting an implementer claim",
        "PASS with zero executed tests",
        "skipping or weakening tests"
      ],
      eval_task: "supervisor_restart"
    },
    %{
      stage: :review,
      inputs: ["diff", "spec and ACs", "risk class", "tests", "receipts"],
      allowed_capabilities: ["repo.read_file", "repo.search", "state.task_get"],
      deterministic_checks: [
        "fresh context",
        "G0/G1/G2 rubric",
        "VSA and 750-line check",
        "risk class check"
      ],
      outputs: ["validation verdict", "concrete, actionable findings"],
      forbidden_actions: [
        "reviewing own implementation",
        "sharing the implementer session",
        "auto-merging high or critical changes"
      ],
      eval_task: "port_json_timeout"
    },
    %{
      stage: :docs,
      inputs: ["changed behavior", "spec and ACs", "existing docs", "optional Tucupi facts"],
      allowed_capabilities: ["repo.read_file", "repo.search"],
      deterministic_checks: [
        "markdown links",
        "frontmatter",
        "docs/INDEX entry",
        "AGENTS.md <= 80 lines"
      ],
      outputs: ["task-scoped docs in the same change", "stale or drift notes"],
      forbidden_actions: [
        "rewriting code semantics",
        "editing the Tucupi engine",
        "creating a second source of truth"
      ],
      eval_task: "escalation_packet"
    },
    %{
      stage: :retro,
      inputs: ["event log", "traces", "receipts", "merge outcomes", "incidents"],
      allowed_capabilities: ["repo.read_file", "repo.search", "state.task_get"],
      deterministic_checks: ["deterministic mining", "shadow or A/B validation"],
      outputs: ["redacted learning or guardrail draft"],
      forbidden_actions: ["editing core", "opening PRs", "self-editing thresholds"],
      eval_task: "event_log_version_conflict"
    }
  ]

  @doc "All seven lifecycle stages, in lifecycle order."
  @spec stages() :: [stage()]
  def stages, do: @stages

  @doc "The role card for a stage, or nil when the stage is unknown."
  @spec card(stage() | term()) :: card() | nil
  def card(stage) when stage in @stages, do: Enum.find(@cards, &(&1.stage == stage))
  def card(_unknown_stage), do: nil

  @doc "All role cards, in lifecycle order."
  @spec cards() :: [card()]
  def cards, do: @cards
end
