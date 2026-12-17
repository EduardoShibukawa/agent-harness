defmodule Workshop.Intent.DesignPacketTest do
  use ExUnit.Case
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

  # SPEC-H62:AC-1
  test "valid", do: assert({:ok, _} = DesignPacket.new(@p))

  test "missing field",
    do: assert({:error, :missing_fields, [:design]} = DesignPacket.new(Map.drop(@p, [:design])))

  test "empty design",
    do:
      assert(
        {:error, :ac_validation_failed, ["design: must be non-empty"]} =
          DesignPacket.new(Map.put(@p, :design, ""))
      )

  test "empty fr",
    do:
      assert(
        {:error, :ac_validation_failed, ["fr: must be non-empty list"]} =
          DesignPacket.new(Map.put(@p, :fr, []))
      )

  test "empty draft_tasks",
    do:
      assert(
        {:error, :ac_validation_failed, ["draft_tasks: must be non-empty list"]} =
          DesignPacket.new(Map.put(@p, :draft_tasks, []))
      )

  test "empty design_agent_model",
    do:
      assert(
        {:error, :ac_validation_failed, ["design_agent_model: must be non-empty"]} =
          DesignPacket.new(Map.put(@p, :design_agent_model, ""))
      )

  test "no ACs",
    do:
      assert(
        {:error, :ac_validation_failed, ["draft_task[0]: must have at least one AC"]} =
          DesignPacket.new(Map.put(@p, :draft_tasks, [%{@t | acs: []}]))
      )

  test "bad AC",
    do:
      assert(
        {:error, :ac_validation_failed, _} =
          DesignPacket.new(Map.put(@p, :draft_tasks, [%{@t | acs: [Map.put(@ac, "id", "BAD")]}]))
      )

  test "unknown key",
    do:
      assert(
        {:error, :ac_validation_failed, ["draft_task[0].acs: unknown: foo"]} =
          DesignPacket.new(Map.put(@p, :draft_tasks, [%{@t | acs: [Map.put(@ac, "foo", "bar")]}]))
      )

  test "critical/high" do
    assert DesignPacket.has_critical_or_high_tasks(
             DesignPacket.new!(Map.put(@p, :draft_tasks, [%{@t | risk_class: :critical}]))
           )

    refute DesignPacket.has_critical_or_high_tasks(DesignPacket.new!(@p))
  end

  test "family extraction" do
    assert DesignPacket.family(DesignPacket.new!(@p)) == "nvidia"

    assert DesignPacket.family(
             DesignPacket.new!(Map.put(@p, :design_agent_model, "google/gemini-4-argon"))
           ) == "google"
  end
end
