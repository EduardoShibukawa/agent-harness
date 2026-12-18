defmodule Workshop.Escalation.PacketTest do
  use ExUnit.Case

  alias Workshop.Escalation.Packet

  @valid_params %{
    question: "Should we proceed with the risky deployment?",
    options: ["resume", "close"],
    recommendation: "Resume with additional monitoring",
    summary: "Deployment failed health checks. Risk: data loss. Rollback: revert migration.",
    spec_links: [{"SPEC-H62", "§5"}, {"SPEC-H65", "§2"}],
    task_links: ["task-123", "task-456"],
    evidence_hashes: ["abc123", "def456"],
    diff_refs: ["blob:sha256:abc"],
    paths_tried: ["retry with backoff", "manual verification"],
    risk: :high,
    rollback: "Revert migration script and restore backup",
    deadline: "2026-12-31T23:59:59Z"
  }

  # SPEC-H62:AC-3 — Escalation packet fields defined; incomplete packet rejected

  test "valid packet passes completeness check" do
    {:ok, packet} = Packet.new(@valid_params)
    assert {:ok, :complete} = Packet.completeness(packet)
  end

  test "incomplete packet rejected at creation" do
    incomplete = Map.drop(@valid_params, [:question, :risk])
    assert {:error, :missing_fields, missing} = Packet.new(incomplete)
    assert :question in missing
    assert :risk in missing
  end

  test "completeness rejects empty string fields" do
    params = Map.put(@valid_params, :question, "")
    {:ok, packet} = Packet.new(params)
    assert {:error, :incomplete, [:question]} = Packet.completeness(packet)
  end

  test "completeness rejects empty list fields" do
    params = Map.put(@valid_params, :options, [])
    {:ok, packet} = Packet.new(params)
    assert {:error, :incomplete, [:options]} = Packet.completeness(packet)
  end

  test "completeness rejects nil fields" do
    params = Map.put(@valid_params, :summary, nil)
    {:ok, packet} = Packet.new(params)
    assert {:error, :incomplete, [:summary]} = Packet.completeness(packet)
  end

  test "deadline validation accepts valid ISO8601 UTC" do
    assert {:ok, _dt} = Packet.validate_deadline("2026-12-31T23:59:59Z")
    assert {:ok, _dt} = Packet.validate_deadline("2026-12-31T23:59:59.123Z")
  end

  test "deadline validation rejects invalid format" do
    assert {:error, :invalid_deadline} = Packet.validate_deadline("not-a-date")
    assert {:error, :invalid_deadline} = Packet.validate_deadline("2026-12-31")
  end

  test "is_expired returns true for past deadline" do
    past_deadline = DateTime.add(DateTime.utc_now(), -3600, :second) |> DateTime.to_iso8601()
    params = Map.put(@valid_params, :deadline, past_deadline)
    {:ok, packet} = Packet.new(params)
    assert Packet.is_expired(packet)
  end

  test "is_expired returns false for future deadline" do
    future_deadline = DateTime.add(DateTime.utc_now(), 3600, :second) |> DateTime.to_iso8601()
    params = Map.put(@valid_params, :deadline, future_deadline)
    {:ok, packet} = Packet.new(params)
    refute Packet.is_expired(packet)
  end

  test "is_expired returns true for invalid deadline (fail-closed)" do
    params = Map.put(@valid_params, :deadline, "invalid")
    {:ok, packet} = Packet.new(params)
    assert Packet.is_expired(packet)
  end

  test "all risk classes accepted" do
    for risk <- [:low, :medium, :high, :critical] do
      params = Map.put(@valid_params, :risk, risk)
      assert {:ok, packet} = Packet.new(params)
      assert packet.risk == risk
    end
  end
end
