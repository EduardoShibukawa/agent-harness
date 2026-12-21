defmodule Workshop.Intent.WorkflowTest do
  use ExUnit.Case
  alias Workshop.Intent.Workflow
  alias Workshop.State.EventLog

  setup_all do
    # Start event log for tests
    {:ok, _} =
      EventLog.start_link(
        db_path: "/tmp/test_workflow_intent_#{:rand.uniform(1_000_000)}.db",
        name: :test_workflow_el
      )

    :ok
  end

  @el :test_workflow_el

  @ac %{
    "id" => "AC-1",
    "statement" => "s",
    "kind" => "schema",
    "given" => "g",
    "when" => "w",
    "then" => "t",
    "recipe" => "r",
    "oracle" => "o",
    "evidence" => "e",
    "risk_class" => "medium",
    "milestone" => "MVP",
    "independent_verifier" => "v"
  }
  @t %{id: "t1", title: "T", acs: [@ac], risk_class: :medium, depends: []}
  @ct %{@t | risk_class: :critical}
  @p %{
    design: "d",
    fr: ["f"],
    nfr: ["n"],
    stack: ["s"],
    milestones: ["M"],
    draft_tasks: [@t],
    open_question_answers: %{},
    design_agent_model: "nvidia/nemotron-3-ultra-550b-a55b"
  }
  @ctask %{
    design: "d",
    fr: ["f"],
    nfr: ["n"],
    stack: ["s"],
    milestones: ["M"],
    draft_tasks: [@ct],
    open_question_answers: %{},
    design_agent_model: "nvidia/nemotron-3-ultra-550b-a55b"
  }

  @pa %{
    "schema_version" => "v1",
    "task_id" => "t1",
    "gate" => "G1",
    "validator_model" => "google/gemini",
    "verdict" => "PASS",
    "findings" => [],
    "scope_ok" => true,
    "slop_budget_ok" => true,
    "evidence_refs" => ["x"]
  }
  @fa Map.merge(@pa, %{"verdict" => "FAIL"})
  @sa Map.merge(@pa, %{"validator_model" => "nvidia/nemotron-3-ultra-550b-a55b"})

  # Test 1: materialize before judge.passed -> refused and zero task.materialized events
  test "materialize before judge.passed refused" do
    intent_id = "test-intent-#{:rand.uniform(1_000_000)}"
    meta = %{actor: "test"}

    # Record intent with blocking question (not understood)
    contract_params =
      Map.put(
        %{
          goal: "g",
          users: ["u"],
          context: "c",
          constraints: [],
          success: [],
          non_goals: [],
          assumptions: [],
          open_questions: [%{id: "q1", question: "Q?", blocking: true, answer: nil}]
        },
        :goal,
        "Test goal"
      )

    {:ok, _} = Workflow.record_intent(intent_id, contract_params, meta, @el)

    # Try to materialize without design/judge
    assert {:error, :judge_not_passed} = Workflow.materialize(intent_id, @p, meta, @el)

    # Verify no task.materialized events
    events = EventLog.read_stream("intent:" <> intent_id, @el) |> elem(1)
    materialized = Enum.filter(events, fn e -> e.type == "task.materialized" end)
    assert materialized == []
  end

  # Test 2: same-family verdict -> needs_changes
  test "same family verdict needs_changes" do
    intent_id = "test-intent-#{:rand.uniform(1_000_000)}"
    meta = %{actor: "test"}

    contract_params = %{
      goal: "Test goal",
      users: ["u"],
      context: "c",
      constraints: [],
      success: [],
      non_goals: [],
      assumptions: [],
      open_questions: []
    }

    {:ok, _} = Workflow.record_intent(intent_id, contract_params, meta, @el)

    # Submit design
    {:ok, _} = Workflow.submit_design(intent_id, @p, meta, @el)

    # Judge with same-family verdict
    {:ok, _} = Workflow.judge(intent_id, @p, [@sa], Map.put(meta, :human_approved, true), @el)

    # Check judge.verdict event has needs_changes
    events = EventLog.read_stream("intent:" <> intent_id, @el) |> elem(1)
    verdict_event = Enum.find(events, fn e -> e.type == "judge.verdict" end)
    assert verdict_event != nil

    assert verdict_event.payload["decision"] ==
             %{
               "status" => "needs_changes",
               "reasons" => [
                 "System-2 verdict must come from a different model family than design agent (nvidia)"
               ]
             }

    # No judge.passed event
    passed = Enum.any?(events, fn e -> e.type == "judge.passed" end)
    refute passed
  end

  # Test 3: happy path produces ordered event types
  # SPEC-H61:AC-2 — intent -> design -> JUDGE -> materialized task loop
  test "happy path produces ordered events" do
    intent_id = "test-intent-#{:rand.uniform(1_000_000)}"
    meta = %{actor: "test"}

    contract_params = %{
      goal: "Test goal",
      users: ["u"],
      context: "c",
      constraints: [],
      success: [],
      non_goals: [],
      assumptions: [],
      open_questions: []
    }

    # 1. record_intent -> intent.contract, intent.understood
    {:ok, _} = Workflow.record_intent(intent_id, contract_params, meta, @el)

    # 2. submit_design -> design.submitted
    {:ok, _} = Workflow.submit_design(intent_id, @p, meta, @el)

    # 3. judge -> judge.verdict, judge.passed
    {:ok, _} = Workflow.judge(intent_id, @p, [@pa], Map.put(meta, :human_approved, true), @el)

    # 4. materialize -> task.materialized
    {:ok, _} = Workflow.materialize(intent_id, @p, meta, @el)

    # Verify ordered event types
    events = EventLog.read_stream("intent:" <> intent_id, @el) |> elem(1)
    event_types = Enum.map(events, & &1.type)

    assert event_types == [
             "intent.contract",
             "intent.understood",
             "design.submitted",
             "judge.verdict",
             "judge.passed",
             "task.materialized"
           ]
  end
end
