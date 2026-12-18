Application.ensure_all_started(:workshop)

ExUnit.start()

workdir = System.get_env("EVAL_WORKDIR")
Path.wildcard(Path.join([workdir, "*.ex"]))
|> Enum.each(fn f -> Code.compile_file(f) end)
Code.ensure_loaded(EvalTask.EscalationPacket)

defmodule EvalTask.EscalationPacketTest do
  use ExUnit.Case

  @valid %{
    question: "Q?",
    options: ["a", "b"],
    recommendation: "a",
    summary: "S",
    spec_links: [{"S", "1"}],
    task_links: ["t"],
    evidence_hashes: ["h"],
    paths_tried: ["p"],
    risk: "high",
    rollback: "R",
    deadline: "2026-12-17T12:00:00Z",
    diff_refs: []
  }

  test "valid passes" do
    assert :ok = EvalTask.EscalationPacket.validate(@valid)
  end

  test "missing required fields fails" do
    assert {:error, m} = EvalTask.EscalationPacket.validate(%{})
    assert length(m) >= 10
  end

  test "recommendation not in options fails" do
    p = Map.put(@valid, :recommendation, "c")
    assert {:error, [:recommendation]} = EvalTask.EscalationPacket.validate(p)
  end

  test "invalid risk fails" do
    p = Map.put(@valid, :risk, "invalid")
    assert {:error, [:risk]} = EvalTask.EscalationPacket.validate(p)
  end

  test "invalid deadline fails" do
    p = Map.put(@valid, :deadline, "not-a-date")
    assert {:error, [:deadline]} = EvalTask.EscalationPacket.validate(p)
  end
end

result = ExUnit.run()
failures = if is_map(result), do: result.failures, else: elem(result, 1)
if failures > 0, do: System.halt(1)