defmodule Workshop.Tasks.SupervisorTest do
  use ExUnit.Case

  alias Workshop.State.EventLog
  alias Workshop.State.Redactor
  alias Workshop.Tasks.Supervisor
  alias Workshop.Escalation.Queue
  alias Workshop.Escalation.Packet

  @moduletag :redact_cli

  setup do
    tmp_dir = System.tmp_dir!()
    db_path = Path.join(tmp_dir, "supervisor_test_#{:rand.uniform()}.db")
    test_name = :supervisor_test_event_log_
    redactor_name = :supervisor_test_redactor_
    {:ok, _} = Redactor.start_link(name: redactor_name)

    {:ok, _} =
      EventLog.start_link(db_path: db_path, name: test_name, redactor_name: redactor_name)

    # Use the already-started Supervisor (from application)
    # Pass test's event_log in meta to Supervisor.start_task
    %{test_name: test_name}
  end

  defp valid_packet do
    %{
      question: "Should we proceed?",
      options: ["resume", "close"],
      recommendation: "Resume",
      summary: "Test escalation",
      spec_links: [{"SPEC-H62", "§5"}],
      task_links: ["task-1"],
      evidence_hashes: ["hash1"],
      diff_refs: ["ref1"],
      paths_tried: ["retry"],
      risk: :medium,
      rollback: "Rollback plan",
      deadline: DateTime.add(DateTime.utc_now(), 3600, :second) |> DateTime.to_iso8601()
    }
  end

  defp create_task_stream(task_id, test_name, meta \\ %{}) do
    # Include risk_class in TaskCreated so projection stores it
    EventLog.append(
      "task:" <> task_id,
      0,
      "TaskCreated",
      %{task_id: task_id, risk_class: "low"},
      meta,
      test_name
    )

    EventLog.append(
      "task:" <> task_id,
      1,
      "TaskStateChanged",
      %{state: "task_ready"},
      meta,
      test_name
    )
  end

  defp open_escalation(test_name, task_id, packet, meta \\ %{}) do
    {:ok, packet_struct} = Packet.new(packet)
    Queue.open(test_name, task_id, packet_struct, meta)
  end

  # Work function that succeeds
  defp success_work(_view) do
    {:ok, "success_result"}
  end

  # SPEC-H62:AC-3 — Supervisor returns :dispatch_paused when 5+ escalations open

  test "supervisor returns :dispatch_paused when 5+ escalations open", %{test_name: test_name} do
    # Open 5 escalations
    for i <- 1..5 do
      {:ok, _} = open_escalation(test_name, "task-#{i}", valid_packet(), %{actor: "test"})
    end

    # Create a new task
    task_id = "task-dispatch-paused"
    create_task_stream(task_id, test_name)

    # Supervisor should return :dispatch_paused
    assert {:error, :dispatch_paused} =
             Supervisor.start_task(task_id, &success_work/1, %{
               actor: "test",
               event_log: test_name
             })
  end

  test "supervisor starts task when under dispatch limit", %{test_name: test_name} do
    # Open 4 escalations (under limit)
    for i <- 1..4 do
      {:ok, _} = open_escalation(test_name, "task-#{i}", valid_packet(), %{actor: "test"})
    end

    # Create a new task
    task_id = "task-under-limit"
    create_task_stream(task_id, test_name)

    # Pass risk_class in meta since EventLog redacts TaskCreated payload
    assert {:ok, _ref} =
             Supervisor.start_task(task_id, &success_work/1, %{
               actor: "test",
               event_log: test_name,
               risk_class: :low
             })
  end
end
