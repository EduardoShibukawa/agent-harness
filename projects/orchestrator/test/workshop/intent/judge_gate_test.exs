defmodule Workshop.Intent.JudgeGateTest do
  use ExUnit.Case
  alias Workshop.Intent.JudgeGate
  alias Workshop.Intent.DesignPacket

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
  # same family (nvidia)
  @sa Map.merge(@pa, %{"validator_model" => "nvidia/nemotron-3-ultra-550b-a55b"})
  # different family (google)
  @ga Map.merge(@pa, %{"validator_model" => "google/gemini"})
  @sc Map.merge(@pa, %{"scope_ok" => false})

  setup do: {:ok, packet: DesignPacket.new!(@p)}

  # SPEC-H62:AC-1, AC-3
  test "pass (different family)", %{packet: p} do
    assert JudgeGate.decide(p, [@ga], 0, false) == :pass
  end

  test "empty design", %{packet: p} do
    assert {:needs_changes, r} = JudgeGate.decide(%{p | design: ""}, [@ga], 0, false)
    assert Enum.any?(r, &String.contains?(&1, "design"))
  end

  test "no ACs", %{packet: p} do
    assert {:needs_changes, r} =
             JudgeGate.decide(%{p | draft_tasks: [%{@t | acs: []}]}, [@ga], 0, false)

    assert Enum.any?(r, &String.contains?(&1, "AC"))
  end

  test "no verdict", %{packet: p} do
    assert {:needs_changes, ["no validation_verdict (System-2 required)"]} =
             JudgeGate.decide(p, [], 0, false)
  end

  test "same family verdict rejected", %{packet: p} do
    assert {:needs_changes,
            [
              "System-2 verdict must come from a different model family than design agent (nvidia)"
            ]} =
             JudgeGate.decide(p, [@sa], 0, false)
  end

  test "FAIL", %{packet: p} do
    assert {:needs_changes, ["no PASS verdict"]} = JudgeGate.decide(p, [@fa], 0, false)
  end

  test "scope fail", %{packet: p} do
    assert {:needs_changes, ["PASS verdict has scope_ok=false or slop_budget_ok=false"]} =
             JudgeGate.decide(p, [@sc], 0, false)
  end

  test "critical no human", %{packet: p} do
    assert {:escalate, _} = JudgeGate.decide(%{p | draft_tasks: [@ct]}, [@ga], 0, false)
  end

  test "critical human", %{packet: p} do
    assert JudgeGate.decide(%{p | draft_tasks: [@ct]}, [@ga], 0, true) == :pass
  end

  test "round 2 escalate", %{packet: p} do
    assert {:escalate, _} = JudgeGate.decide(p, [@fa], 2, false)
  end

  # SPEC-H65:AC-9 — tasks materialize only after the intent-first gate and a JUDGE PASS verdict.
  test "materialize", %{packet: p} do
    assert {:ok, ts} = JudgeGate.materialize_tasks(p, :pass)
    assert length(ts) == 1 and Enum.at(ts, 0).id == "t1"

    assert {:error, :judge_not_passed, _} =
             JudgeGate.materialize_tasks(p, {:needs_changes, ["x"]})

    assert {:error, :judge_not_passed, _} = JudgeGate.materialize_tasks(p, {:escalate, "x"})
  end

  test "missing validator_model in verdict", %{packet: p} do
    verdict = Map.put(@pa, "validator_model", "")

    assert {:needs_changes, ["validation_verdict missing validator_model"]} =
             JudgeGate.decide(p, [verdict], 0, false)
  end

  # AH-I002-S07: the family is the segment before the model name, so a router prefix is ignored.
  test "AH-I002-S07:AC-1 a PASS from the author's family does not open the gate", %{packet: p} do
    assert DesignPacket.family_of("openrouter/nvidia/x") == "nvidia"
    assert DesignPacket.family_of("nvidia/nvidia/x") == "nvidia"
    assert DesignPacket.family_of("judge") == nil

    # A PASS from the author's family beside a FAIL from another family is not a pass.
    assert {:needs_changes, ["no PASS verdict"]} = JudgeGate.decide(p, [@sa, @fa], 0, false)

    routed = Map.put(@pa, "validator_model", "openrouter/nvidia/judge")
    assert {:needs_changes, [same]} = JudgeGate.decide(p, [routed], 0, false)
    assert same =~ "different model family"

    unknown = Map.put(@pa, "validator_model", "judge")
    assert {:needs_changes, _} = JudgeGate.decide(p, [unknown], 0, false)
    assert JudgeGate.decide(p, [@sa, @ga], 0, false) == :pass
  end
end
