defmodule Workshop.Intent.JudgeGateTest do
  use ExUnit.Case

  alias Workshop.Intent.JudgeGate
  alias Workshop.Intent.DesignPacket

  @valid_ac %{
    "id" => "AC-1",
    "statement" => "System validates intent contract",
    "kind" => "schema",
    "given" => "an intent contract with blocking questions",
    "when" => "understood?/1 is called",
    "then" => "returns false until all blocking questions answered",
    "recipe" => "ExUnit test calling understood?/1",
    "oracle" => "test assertion",
    "evidence" => "test log",
    "risk_class" => "medium",
    "milestone" => "MVP",
    "independent_verifier" => "verifier_agent"
  }

  @valid_draft_task %{
    id: "task-1",
    title: "Implement intent contract",
    acs: [@valid_ac],
    risk_class: :medium,
    depends: []
  }

  @critical_draft_task %{
    id: "task-2",
    title: "Critical task",
    acs: [@valid_ac],
    risk_class: :critical,
    depends: []
  }

  @valid_packet_params %{
    design: "Design document content",
    fr: ["FR-1: Validate intent"],
    nfr: ["NFR-1: Pure functions"],
    stack: ["Elixir", "OTP"],
    milestones: ["MVP"],
    draft_tasks: [@valid_draft_task],
    open_question_answers: %{"q1" => "Answer 1"}
  }

  @valid_verdict %{
    "schema_version" => "validation_verdict/1",
    "task_id" => "task-1",
    "gate" => "G1",
    # Different family from anthropic
    "validator_model" => "google/gemini-4-argon",
    "verdict" => "PASS",
    "findings" => [],
    "scope_ok" => true,
    "slop_budget_ok" => true,
    "evidence_refs" => ["ref1"]
  }

  @same_family_verdict %{
    "schema_version" => "validation_verdict/1",
    "task_id" => "task-1",
    "gate" => "G1",
    # Same family as design agent (assumed)
    "validator_model" => "anthropic/claude-opus-5-5",
    "verdict" => "PASS",
    "findings" => [],
    "scope_ok" => true,
    "slop_budget_ok" => true,
    "evidence_refs" => ["ref1"]
  }

  @fail_verdict %{
    "schema_version" => "validation_verdict/1",
    "task_id" => "task-1",
    "gate" => "G1",
    "validator_model" => "google/gemini-4-argon",
    "verdict" => "FAIL",
    "findings" => [],
    "scope_ok" => true,
    "slop_budget_ok" => true,
    "evidence_refs" => ["ref1"]
  }

  @verdict_scope_fail %{
    "schema_version" => "validation_verdict/1",
    "task_id" => "task-1",
    "gate" => "G1",
    "validator_model" => "google/gemini-4-argon",
    "verdict" => "PASS",
    "findings" => [],
    "scope_ok" => false,
    "slop_budget_ok" => true,
    "evidence_refs" => ["ref1"]
  }

  # SPEC-H62:AC-1 — JUDGE gate deterministic check; vague AC fails
  # SPEC-H62:AC-3 — Escalation triggers: same-family verdict rejected, critical without human approval, 2 non-pass rounds

  test "happy path: valid packet, different-family PASS verdict, no critical tasks -> :pass" do
    {:ok, packet} = DesignPacket.new(@valid_packet_params)
    decision = JudgeGate.decide(packet, [@valid_verdict], 0, false)
    assert decision == :pass
  end

  test "empty design field rejected at packet creation" do
    params = Map.put(@valid_packet_params, :design, "")

    assert {:error, :ac_validation_failed, ["design: must be non-empty"]} =
             DesignPacket.new(params)
  end

  test "draft task without ACs rejected at packet creation" do
    task = Map.put(@valid_draft_task, :acs, [])
    params = Map.put(@valid_packet_params, :draft_tasks, [task])

    assert {:error, :ac_validation_failed, ["draft_task[0]: must have at least one AC"]} =
             DesignPacket.new(params)
  end

  test "no validation_verdict provided -> needs_changes" do
    {:ok, packet} = DesignPacket.new(@valid_packet_params)
    decision = JudgeGate.decide(packet, [], 0, false)
    assert {:needs_changes, reasons} = decision
    assert Enum.any?(reasons, &String.contains?(&1, "no validation_verdict"))
  end

  test "same-family verdict rejected -> needs_changes" do
    {:ok, packet} = DesignPacket.new(@valid_packet_params)
    decision = JudgeGate.decide(packet, [@same_family_verdict], 0, false)
    assert {:needs_changes, reasons} = decision
    assert Enum.any?(reasons, &String.contains?(&1, "different model family"))
  end

  test "FAIL verdict -> needs_changes" do
    {:ok, packet} = DesignPacket.new(@valid_packet_params)
    decision = JudgeGate.decide(packet, [@fail_verdict], 0, false)
    assert {:needs_changes, reasons} = decision
    assert Enum.any?(reasons, &String.contains?(&1, "no PASS verdict"))
  end

  test "PASS verdict with scope_ok=false -> needs_changes" do
    {:ok, packet} = DesignPacket.new(@valid_packet_params)
    decision = JudgeGate.decide(packet, [@verdict_scope_fail], 0, false)
    assert {:needs_changes, reasons} = decision
    assert Enum.any?(reasons, &String.contains?(&1, "scope_ok=false"))
  end

  test "critical task without human approval -> escalate" do
    params = Map.put(@valid_packet_params, :draft_tasks, [@critical_draft_task])
    {:ok, packet} = DesignPacket.new(params)
    decision = JudgeGate.decide(packet, [@valid_verdict], 0, false)
    assert {:escalate, reason} = decision
    assert String.contains?(reason, "human approval required")
  end

  test "critical task with human approval -> pass" do
    params = Map.put(@valid_packet_params, :draft_tasks, [@critical_draft_task])
    {:ok, packet} = DesignPacket.new(params)
    decision = JudgeGate.decide(packet, [@valid_verdict], 0, true)
    assert decision == :pass
  end

  test "high task without human approval -> escalate" do
    high_task = Map.put(@valid_draft_task, :risk_class, :high)
    params = Map.put(@valid_packet_params, :draft_tasks, [high_task])
    {:ok, packet} = DesignPacket.new(params)
    decision = JudgeGate.decide(packet, [@valid_verdict], 0, false)
    assert {:escalate, reason} = decision
    assert String.contains?(reason, "human approval required")
  end

  test "round 2 non-pass -> escalate" do
    {:ok, packet} = DesignPacket.new(@valid_packet_params)
    decision = JudgeGate.decide(packet, [@fail_verdict], 2, false)
    assert {:escalate, reason} = decision
    assert String.contains?(reason, "JUDGE non-pass after 3 rounds")
  end

  test "round 1 non-pass -> needs_changes (not escalate yet)" do
    {:ok, packet} = DesignPacket.new(@valid_packet_params)
    decision = JudgeGate.decide(packet, [@fail_verdict], 1, false)
    assert {:needs_changes, _} = decision
  end

  test "materialize_tasks only works after PASS" do
    {:ok, packet} = DesignPacket.new(@valid_packet_params)

    # PASS -> ok
    {:ok, tasks} = JudgeGate.materialize_tasks(packet, :pass)
    assert length(tasks) == 1
    assert Enum.at(tasks, 0).id == "task-1"

    # needs_changes -> error
    assert {:error, :judge_not_passed, _} =
             JudgeGate.materialize_tasks(packet, {:needs_changes, ["reason"]})

    # escalate -> error
    assert {:error, :judge_not_passed, _} =
             JudgeGate.materialize_tasks(packet, {:escalate, "reason"})
  end
end
