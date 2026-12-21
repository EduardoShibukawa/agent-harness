defmodule Workshop.Merge.OutcomeTest do
  use ExUnit.Case
  alias Workshop.Merge.Outcome
  alias Workshop.State.{EventLog, Redactor}

  @moduletag :redact_cli

  defp params do
    %{
      pr: 64,
      merge_sha: String.duplicate("a", 40),
      merge_tree: String.duplicate("b", 40),
      trace_id: String.duplicate("c", 32),
      intent_id: "intent-1",
      spec_id: "SPEC-H64",
      task_id: "t1",
      risk_class: :low,
      checks: [%{name: "Lint (fmt + clippy)", status: "success"}],
      decision: :merged
    }
  end

  # SPEC-H64:AC-4 — merge outcome carries PR, SHAs, trace, intent/spec/task, risk, checks and decision.
  test "new/1 builds a complete outcome with a 14-day observation window" do
    assert Outcome.observation_window_days() == 14
    assert {:ok, o} = Outcome.new(params())
    assert o.pr == 64 and o.trace_id == String.duplicate("c", 32)
    assert o.observation_window_days == 14
  end

  # SPEC-H64:AC-4 — missing or invalid outcome fields fail closed.
  test "new/1 rejects missing or invalid fields" do
    assert {:error, {:missing_fields, [:pr]}} = Outcome.new(Map.delete(params(), :pr))
    assert {:error, {:invalid, :risk_class}} = Outcome.new(%{params() | risk_class: :unknown})
    assert {:error, {:invalid, :decision}} = Outcome.new(%{params() | decision: :auto})
    assert {:error, {:invalid, :checks}} = Outcome.new(%{params() | checks: []})
  end

  # SPEC-H64:AC-4 — every merge records an appendable merge.outcome event.
  test "record/3 appends merge.outcome to the task stream" do
    db = Path.join(System.tmp_dir!(), "merge_outcome_#{:rand.uniform()}.db")
    {:ok, _} = Redactor.start_link(name: :mo_red)
    {:ok, _} = EventLog.start_link(db_path: db, name: :mo_log, redactor_name: :mo_red)
    on_exit(fn -> File.rm(db) end)
    {:ok, o} = Outcome.new(params())
    assert {:ok, ev} = Outcome.record(o, %{actor: "owner"}, :mo_log)
    assert ev.type == "merge.outcome"
  end
end
