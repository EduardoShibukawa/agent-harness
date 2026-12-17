defmodule Workshop.Escalation.QueueTest do
  use ExUnit.Case

  alias Workshop.State.EventLog
  alias Workshop.State.Redactor
  alias Workshop.Escalation.Queue
  alias Workshop.Escalation.Packet

  @moduletag :redact_cli

  setup do
    tmp_dir = System.tmp_dir!()
    db_path = Path.join(tmp_dir, "queue_test_#{:rand.uniform()}.db")
    test_name = :queue_test_event_log_
    redactor_name = :queue_test_redactor_
    {:ok, _} = Redactor.start_link(name: redactor_name)

    {:ok, _} =
      EventLog.start_link(db_path: db_path, name: test_name, redactor_name: redactor_name)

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

  defp open_escalation(ctx, task_id, packet, meta \\ %{}) do
    {:ok, packet_struct} = Packet.new(packet)
    Queue.open(ctx.test_name, task_id, packet_struct, meta)
  end

  defp read_all_events(ctx) do
    case EventLog.read_all(0, ctx.test_name) do
      {:ok, events} -> events
      {:error, reason} -> raise "read_all failed: #{inspect(reason)}"
    end
  end

  # SPEC-H62:AC-3 — 6th escalation IS recorded and dispatch_allowed? is false;
  # answering close -> projection :closed; answering resume -> :task_ready;
  # answer without actor -> :actor_required

  test "open escalation appends escalation.opened event", %{test_name: _} = ctx do
    task_id = "task-queue-1"
    {:ok, escalation_id} = open_escalation(ctx, task_id, valid_packet(), %{actor: "test"})

    events = read_all_events(ctx)
    opened = Enum.find(events, &(&1.type == "escalation.opened"))
    assert opened != nil
    assert Map.get(opened.payload, "escalation_id") == escalation_id
    assert Map.get(opened.payload, "task_id") == task_id
  end

  test "incomplete packet rejected when opening", %{test_name: _} = ctx do
    task_id = "task-queue-2"
    incomplete = Map.drop(valid_packet(), [:question, :risk])
    assert {:error, :missing_fields, _missing} = Packet.new(incomplete)
  end

  test "6th escalation IS recorded and dispatch_allowed? is false", %{test_name: _} = ctx do
    # Open 5 escalations
    for i <- 1..5 do
      {:ok, _} = open_escalation(ctx, "task-#{i}", valid_packet(), %{actor: "test"})
    end

    # 6th IS recorded (never dropped)
    assert {:ok, _} = open_escalation(ctx, "task-6", valid_packet(), %{actor: "test"})

    # But dispatch_allowed? is false
    events = read_all_events(ctx)
    assert Queue.count_open(events) == 6
    refute Queue.dispatch_allowed?(events)
  end

  test "dispatch_allowed? true when under limit", %{test_name: _} = ctx do
    {:ok, _} = open_escalation(ctx, "task-1", valid_packet(), %{actor: "test"})
    events = read_all_events(ctx)
    assert Queue.dispatch_allowed?(events)
  end

  test "answer resume appends escalation.answered with resume and task.resumed -> projection :task_ready",
       %{test_name: _} = ctx do
    task_id = "task-answer-1"
    {:ok, escalation_id} = open_escalation(ctx, task_id, valid_packet(), %{actor: "test"})

    assert {:ok, :resume} =
             Queue.answer(ctx.test_name, escalation_id, "resume", %{actor: "human"})

    events = read_all_events(ctx)
    answered = Enum.find(events, &(&1.type == "escalation.answered"))
    assert answered != nil
    assert Map.get(answered.payload, "escalation_id") == escalation_id
    assert Map.get(answered.payload, "answer") == "resume"
    assert Map.get(answered.payload, "actor") == "human"
    assert Map.get(answered.payload, "task_id") == task_id

    # Also check task.resumed event was appended
    resumed = Enum.find(events, &(&1.type == "task.resumed"))
    assert resumed != nil
    assert Map.get(resumed.payload, "task_id") == task_id
    assert Map.get(resumed.payload, "actor") == "human"

    # Verify projected state is :task_ready
    task_events = Enum.filter(events, fn e -> e.stream_id == "task:" <> task_id end)
    view = Workshop.State.Projection.rebuild(task_events)
    assert view.state == "task_ready"
  end

  test "answer close appends escalation.answered with close and task.closed -> projection :closed",
       %{test_name: _} = ctx do
    task_id = "task-answer-2"
    {:ok, escalation_id} = open_escalation(ctx, task_id, valid_packet(), %{actor: "test"})

    assert {:ok, :close} = Queue.answer(ctx.test_name, escalation_id, "close", %{actor: "human"})

    events = read_all_events(ctx)
    answered = Enum.find(events, &(&1.type == "escalation.answered"))
    assert answered != nil
    assert Map.get(answered.payload, "answer") == "close"

    # Also check task.closed event was appended
    closed = Enum.find(events, &(&1.type == "task.closed"))
    assert closed != nil
    assert Map.get(closed.payload, "task_id") == task_id
    assert Map.get(closed.payload, "actor") == "human"

    # Verify projected state is :closed
    task_events = Enum.filter(events, fn e -> e.stream_id == "task:" <> task_id end)
    view = Workshop.State.Projection.rebuild(task_events)
    assert view.state == "closed"
  end

  test "answering non-existent escalation returns not_found", %{test_name: _} = ctx do
    assert {:error, :not_found} =
             Queue.answer(ctx.test_name, "esc_nonexistent", "resume", %{actor: "human"})
  end

  test "answering already answered escalation returns already_answered", %{test_name: _} = ctx do
    task_id = "task-answer-3"
    {:ok, escalation_id} = open_escalation(ctx, task_id, valid_packet(), %{actor: "test"})
    Queue.answer(ctx.test_name, escalation_id, "resume", %{actor: "human"})

    assert {:error, :already_answered} =
             Queue.answer(ctx.test_name, escalation_id, "close", %{actor: "human"})
  end

  test "answer without actor returns actor_required", %{test_name: _} = ctx do
    task_id = "task-answer-4"
    {:ok, escalation_id} = open_escalation(ctx, task_id, valid_packet(), %{actor: "test"})

    assert {:error, :actor_required} = Queue.answer(ctx.test_name, escalation_id, "resume", %{})
  end

  test "invalid answer returns invalid_answer", %{test_name: _} = ctx do
    task_id = "task-answer-5"
    {:ok, escalation_id} = open_escalation(ctx, task_id, valid_packet(), %{actor: "test"})

    assert {:error, :invalid_answer} =
             Queue.answer(ctx.test_name, escalation_id, "invalid", %{actor: "human"})
  end

  test "get_open_escalations returns only unanswered", %{test_name: _} = ctx do
    {:ok, esc1} = open_escalation(ctx, "task-1", valid_packet(), %{actor: "test"})
    {:ok, esc2} = open_escalation(ctx, "task-2", valid_packet(), %{actor: "test"})
    Queue.answer(ctx.test_name, esc1, "resume", %{actor: "human"})

    events = read_all_events(ctx)
    open_escs = Queue.get_open_escalations(events)
    assert length(open_escs) == 1
    assert hd(open_escs).escalation_id == esc2
  end

  test "get_escalation_state returns open for unanswered", %{test_name: _} = ctx do
    {:ok, escalation_id} = open_escalation(ctx, "task-1", valid_packet(), %{actor: "test"})
    events = read_all_events(ctx)

    assert {:ok, :open} = Queue.get_escalation_state(escalation_id, events)
  end

  test "get_escalation_state returns answered_resume after resume answer",
       %{test_name: _} = ctx do
    {:ok, escalation_id} = open_escalation(ctx, "task-1", valid_packet(), %{actor: "test"})
    Queue.answer(ctx.test_name, escalation_id, "resume", %{actor: "human"})
    events = read_all_events(ctx)

    assert {:ok, :answered_resume} = Queue.get_escalation_state(escalation_id, events)
  end

  test "get_escalation_state returns answered_close after close answer", %{test_name: _} = ctx do
    {:ok, escalation_id} = open_escalation(ctx, "task-1", valid_packet(), %{actor: "test"})
    Queue.answer(ctx.test_name, escalation_id, "close", %{actor: "human"})
    events = read_all_events(ctx)

    assert {:ok, :answered_close} = Queue.get_escalation_state(escalation_id, events)
  end

  test "count_open counts only unanswered", %{test_name: _} = ctx do
    {:ok, _} = open_escalation(ctx, "task-1", valid_packet(), %{actor: "test"})
    {:ok, _} = open_escalation(ctx, "task-2", valid_packet(), %{actor: "test"})
    events = read_all_events(ctx)
    assert Queue.count_open(events) == 2

    # Answer one
    open_escs = Queue.get_open_escalations(events)
    Queue.answer(ctx.test_name, hd(open_escs).escalation_id, "resume", %{actor: "human"})
    events = read_all_events(ctx)
    assert Queue.count_open(events) == 1
  end

  test "property: dispatch_allowed? false when queue full (5 open)", %{test_name: _} = ctx do
    # Property check: at 4 open, allowed; at 5 open (full), not allowed
    for i <- 1..4 do
      {:ok, _} = open_escalation(ctx, "task-prop-#{i}", valid_packet(), %{actor: "test"})
    end

    events = read_all_events(ctx)
    assert Queue.count_open(events) == 4
    assert Queue.dispatch_allowed?(events) == true

    # 5th fills the queue
    {:ok, _} = open_escalation(ctx, "task-prop-5", valid_packet(), %{actor: "test"})
    events = read_all_events(ctx)
    assert Queue.count_open(events) == 5
    assert Queue.dispatch_allowed?(events) == false

    # 6th IS recorded (never dropped)
    {:ok, _} = open_escalation(ctx, "task-prop-6", valid_packet(), %{actor: "test"})
    events = read_all_events(ctx)
    assert Queue.count_open(events) == 6
    assert Queue.dispatch_allowed?(events) == false
  end
end
