defmodule T do
  use ExUnit.Case
  alias Workshop.Escalation.Packet
  @v %{question: "Q?", options: ["a", "b"], recommendation: "a", summary: "S", spec_links: [{"S", "1"}], task_links: ["t"], evidence_hashes: ["h"], paths_tried: ["p"], risk: "high", rollback: "R", deadline: "2026-12-17T12:00:00Z", diff_refs: []}
  test "valid passes" do
    assert :ok = Packet.validate(@v)
  end
  test "missing fields fails" do
    assert {:error, m} = Packet.validate(%{})
    assert length(m) >= 10
  end
end
ExUnit.run()