defmodule Workshop.Intent.DesignPacketTest do
  use ExUnit.Case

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

  @valid_packet_params %{
    design: "Design document content",
    fr: ["FR-1: Validate intent"],
    nfr: ["NFR-1: Pure functions"],
    stack: ["Elixir", "OTP"],
    milestones: ["MVP"],
    draft_tasks: [@valid_draft_task],
    open_question_answers: %{"q1" => "Answer 1"}
  }

  # SPEC-H62:AC-1 — Design packet fields defined; AC validation against schema

  test "valid packet passes creation" do
    {:ok, packet} = DesignPacket.new(@valid_packet_params)
    assert packet.design == "Design document content"
    assert length(packet.draft_tasks) == 1
  end

  test "missing required field rejected at creation" do
    params = Map.drop(@valid_packet_params, [:design])
    assert {:error, :missing_fields, [:design]} = DesignPacket.new(params)
  end

  test "empty design field rejected" do
    params = Map.put(@valid_packet_params, :design, "")

    assert {:error, :ac_validation_failed, ["design: must be non-empty"]} =
             DesignPacket.new(params)
  end

  test "empty draft_tasks list rejected" do
    params = Map.put(@valid_packet_params, :draft_tasks, [])

    assert {:error, :ac_validation_failed, ["draft_tasks: must be non-empty list"]} =
             DesignPacket.new(params)
  end

  test "draft task without ACs rejected" do
    task = Map.put(@valid_draft_task, :acs, [])
    params = Map.put(@valid_packet_params, :draft_tasks, [task])

    assert {:error, :ac_validation_failed, ["draft_task[0]: must have at least one AC"]} =
             DesignPacket.new(params)
  end

  test "draft task with invalid AC rejected" do
    invalid_ac = Map.put(@valid_ac, "id", "INVALID")
    task = Map.put(@valid_draft_task, :acs, [invalid_ac])
    params = Map.put(@valid_packet_params, :draft_tasks, [task])
    assert {:error, :ac_validation_failed, errors} = DesignPacket.new(params)
    assert Enum.any?(errors, &String.contains?(&1, "id: must match"))
  end

  test "draft task with unknown AC key rejected" do
    invalid_ac = Map.put(@valid_ac, "unknown_field", "value")
    task = Map.put(@valid_draft_task, :acs, [invalid_ac])
    params = Map.put(@valid_packet_params, :draft_tasks, [task])
    assert {:error, :ac_validation_failed, errors} = DesignPacket.new(params)
    assert Enum.any?(errors, &String.contains?(&1, "unknown field"))
  end

  test "draft task with invalid risk_class rejected" do
    task = Map.put(@valid_draft_task, :risk_class, :invalid)
    params = Map.put(@valid_packet_params, :draft_tasks, [task])

    assert {:error, :ac_validation_failed, ["draft_task[0].risk_class: invalid 'invalid'"]} =
             DesignPacket.new(params)
  end

  test "has_critical_or_high_tasks detects critical" do
    task = Map.put(@valid_draft_task, :risk_class, :critical)
    params = Map.put(@valid_packet_params, :draft_tasks, [task])
    {:ok, packet} = DesignPacket.new(params)
    assert DesignPacket.has_critical_or_high_tasks(packet)
  end

  test "has_critical_or_high_tasks detects high" do
    task = Map.put(@valid_draft_task, :risk_class, :high)
    params = Map.put(@valid_packet_params, :draft_tasks, [task])
    {:ok, packet} = DesignPacket.new(params)
    assert DesignPacket.has_critical_or_high_tasks(packet)
  end

  test "has_critical_or_high_tasks returns false for medium/low" do
    {:ok, packet} = DesignPacket.new(@valid_packet_params)
    refute DesignPacket.has_critical_or_high_tasks(packet)
  end

  test "all_tasks_have_acs returns true when all tasks have ACs with ids" do
    {:ok, packet} = DesignPacket.new(@valid_packet_params)
    assert DesignPacket.all_tasks_have_acs(packet)
  end
end
