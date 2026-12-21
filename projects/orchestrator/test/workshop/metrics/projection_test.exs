defmodule Workshop.Metrics.ProjectionTest do
  use ExUnit.Case
  alias Workshop.Metrics.{Projection, Dictionary}

  setup do
    task = "t1"

    # Real events emitted by runner and escalation queue
    events = [
      %{
        "event_id" => 0,
        "stream_id" => "task:#{task}",
        "version" => 0,
        "type" => "TaskCreated",
        "payload" => %{"task_id" => task, "risk_class" => "high"},
        "trace_id" => "tr",
        "span_id" => "s1",
        "actor" => "sys",
        "payload_hash" => "h0",
        "created_at" => "2024-01-01T00:00:00Z"
      },
      %{
        "event_id" => 1,
        "stream_id" => "task:#{task}",
        "version" => 1,
        "type" => "TaskAttemptIncremented",
        "payload" => %{"increment" => 1},
        "trace_id" => "tr",
        "span_id" => "s2",
        "actor" => "sys",
        "payload_hash" => "h1",
        "created_at" => "2024-01-01T00:00:01Z"
      },
      %{
        "event_id" => 2,
        "stream_id" => "task:#{task}",
        "version" => 2,
        "type" => "attempt.started",
        "payload" => %{"attempt" => 1},
        "trace_id" => "tr",
        "span_id" => "s3",
        "actor" => "runner",
        "payload_hash" => "h2",
        "created_at" => "2024-01-01T00:00:02Z"
      },
      # Successful attempt.finished with "result"
      %{
        "event_id" => 3,
        "stream_id" => "task:#{task}",
        "version" => 3,
        "type" => "attempt.finished",
        "payload" => %{"attempt" => 1, "result" => %{"output" => "ok"}},
        "trace_id" => "tr",
        "span_id" => "s4",
        "actor" => "runner",
        "payload_hash" => "h3",
        "created_at" => "2024-01-01T00:01:00Z"
      },
      # Capability calls
      %{
        "event_id" => 4,
        "stream_id" => "capability.calls",
        "version" => 0,
        "type" => "capability.called",
        "payload" => %{"receipt_hash" => "r1", "actor" => "w"},
        "trace_id" => "tr",
        "span_id" => "s5",
        "actor" => "w",
        "payload_hash" => "h4",
        "created_at" => "2024-01-01T00:02:00Z"
      },
      %{
        "event_id" => 5,
        "stream_id" => "capability.calls",
        "version" => 1,
        "type" => "capability.called",
        "payload" => %{"receipt_hash" => "", "actor" => "w"},
        "trace_id" => "tr",
        "span_id" => "s6",
        "actor" => "w",
        "payload_hash" => "h5",
        "created_at" => "2024-01-01T00:03:00Z"
      },
      # Escalation
      %{
        "event_id" => 6,
        "stream_id" => "escalation:esc1",
        "version" => 0,
        "type" => "escalation.opened",
        "payload" => %{
          "packet" => %{
            "question" => "Q",
            "options" => ["a", "b"],
            "recommendation" => "a",
            "summary" => "s",
            "spec_links" => [["SPEC", "§1"]],
            "task_links" => [task],
            "evidence_hashes" => ["h1"],
            "diff_refs" => [],
            "paths_tried" => ["attempt 1"],
            "risk" => "high",
            "rollback" => "r",
            "deadline" => "2024-01-02T00:00:00Z"
          }
        },
        "trace_id" => "tr",
        "span_id" => "s7",
        "actor" => "sys",
        "payload_hash" => "h6",
        "created_at" => "2024-01-01T00:04:00Z"
      }
    ]

    spans = [
      %{
        "name" => "workshop.task",
        "trace_id" => "tr",
        "span_id" => "s1",
        "parent_span_id" => nil,
        "start_time_ns" => 1_000_000_000,
        "end_time_ns" => 2_000_000_000,
        "attributes" => %{"workshop.task_id" => task},
        "status" => :ok,
        "links" => [],
        "_dropped_count" => 0
      },
      %{
        "name" => "workshop.capability",
        "trace_id" => "tr",
        "span_id" => "s2",
        "parent_span_id" => "s1",
        "start_time_ns" => 1_100_000_000,
        "end_time_ns" => 1_500_000_000,
        "attributes" => %{"workshop.capability.name" => "x"},
        "status" => :ok,
        "links" => [],
        "_dropped_count" => 0
      },
      %{
        "name" => "hkit.verify",
        "trace_id" => "tr",
        "span_id" => "s3",
        "parent_span_id" => "s1",
        "start_time_ns" => 1_600_000_000,
        "end_time_ns" => 1_900_000_000,
        "attributes" => %{"hkit.verdict" => "PASS"},
        "status" => :ok,
        "links" => [],
        "_dropped_count" => 0
      }
    ]

    win = %{"start" => "2024-01-01T00:00:00Z", "end" => "2024-01-01T00:05:00Z"}
    %{events: events, spans: spans, win: win, task: task}
  end

  # SPEC-H66:AC-2 — observability/metrics recipe: deterministic recompute from source digest.
  # SPEC-H66:AC-7 — observability recipe: metric recomputation from source digest.
  # SPEC-H63:AC-6 — deterministic recompute, definition version, source digest, insufficient_data.
  # SPEC-H63:AC-3 — deterministic recompute, tamper detection, coverage rules
  # SPEC-H63:AC-4 — versioned dict, span_ok_rate vs task_success_rate separated

  test "recompute gives same digest and values", %{events: e, spans: s, win: w} do
    r = Projection.compute(e, s, window: w)
    assert r == Projection.compute(e, s, window: w)
    Enum.each(r, &assert(&1["source_digest"] != "" and String.length(&1["source_digest"]) == 16))
  end

  test "tampered event changes digest (count field)", %{events: e, spans: s, win: w} do
    r1 = Projection.compute(e, s, window: w)

    # Tamper receipt_hash (used in cap_receipt count)
    tampered =
      Enum.map(e, fn x ->
        if x["event_id"] == 4, do: put_in(x["payload"]["receipt_hash"], ""), else: x
      end)

    r2 = Projection.compute(tampered, s, window: w)
    m1 = Enum.find(r1, &(&1["name"] == "capability_receipt_coverage"))
    m2 = Enum.find(r2, &(&1["name"] == "capability_receipt_coverage"))
    assert m1["source_digest"] != m2["source_digest"]
  end

  test "tampered event changes digest (non-count field: created_at)", %{
    events: e,
    spans: s,
    win: w
  } do
    r1 = Projection.compute(e, s, window: w)

    # Tamper created_at on an event used in lost_ack
    tampered =
      Enum.map(e, fn x ->
        if x["event_id"] == 0, do: put_in(x["created_at"], "2024-01-01T00:00:99Z"), else: x
      end)

    r2 = Projection.compute(tampered, s, window: w)
    m1 = Enum.find(r1, &(&1["name"] == "lost_ack_events"))
    m2 = Enum.find(r2, &(&1["name"] == "lost_ack_events"))
    assert m1["source_digest"] != m2["source_digest"]
  end

  test "tampered event changes digest (non-count field: payload_hash)", %{
    events: e,
    spans: s,
    win: w
  } do
    r1 = Projection.compute(e, s, window: w)

    # Tamper payload_hash on an event used in lost_ack
    tampered =
      Enum.map(e, fn x ->
        if x["event_id"] == 0, do: put_in(x["payload_hash"], "tampered"), else: x
      end)

    r2 = Projection.compute(tampered, s, window: w)
    m1 = Enum.find(r1, &(&1["name"] == "lost_ack_events"))
    m2 = Enum.find(r2, &(&1["name"] == "lost_ack_events"))
    assert m1["source_digest"] != m2["source_digest"]
  end

  test "zero coverage -> insufficient_data for all metrics" do
    r =
      Projection.compute([], [],
        window: %{"start" => "2024-01-01T00:00:00Z", "end" => "2024-01-01T00:05:00Z"}
      )

    # All metrics should have coverage 0 and value :insufficient_data
    Enum.each(r, fn m ->
      assert m["coverage"] == 0.0,
             "metric #{m["name"]} coverage should be 0.0, got #{m["coverage"]}"

      assert m["value"] == :insufficient_data,
             "metric #{m["name"]} value should be :insufficient_data, got #{inspect(m["value"])}"
    end)
  end

  test "dict has all 10 MVP metrics with required fields" do
    req =
      ~w(lost_ack_events capability_receipt_coverage escalation_packet_completeness task_success_rate span_ok_rate trace_coverage span_completeness time_to_first_signal_p95 verified_change_rate code_mode_tokens_ratio)

    Enum.each(req, fn n ->
      m = Dictionary.get(n)
      refute is_nil(m)

      Enum.each(
        [
          :name,
          :unit,
          :numerator,
          :denominator,
          :source,
          :coverage_rule,
          :owner,
          :guardrail,
          :definition_version
        ],
        fn k -> assert Map.has_key?(m, k) end
      )

      assert m.definition_version == "1.0.0"
    end)

    assert Dictionary.get("span_ok_rate").guardrail !=
             Dictionary.get("task_success_rate").guardrail
  end

  test "fixture values: cap_receipt=0.5, esc_complete=1.0, task_success=1.0, span_ok=1.0", %{
    events: e,
    spans: s,
    win: w
  } do
    r = Projection.compute(e, s, window: w)
    assert Enum.find(r, &(&1["name"] == "capability_receipt_coverage"))["value"] == 0.5
    assert Enum.find(r, &(&1["name"] == "escalation_packet_completeness"))["value"] == 1.0
    assert Enum.find(r, &(&1["name"] == "task_success_rate"))["value"] == 1.0
    assert Enum.find(r, &(&1["name"] == "span_ok_rate"))["value"] == 1.0
  end

  test "task with attempt.finished error -> failed", %{events: e, spans: s, win: w, task: task} do
    # Add a failed attempt for a new task
    task2 = "t2"

    events_with_fail =
      e ++
        [
          %{
            "event_id" => 100,
            "stream_id" => "task:#{task2}",
            "version" => 0,
            "type" => "TaskCreated",
            "payload" => %{"task_id" => task2},
            "trace_id" => "tr",
            "span_id" => "s10",
            "actor" => "sys",
            "payload_hash" => "h10",
            "created_at" => "2024-01-01T00:10:00Z"
          },
          %{
            "event_id" => 101,
            "stream_id" => "task:#{task2}",
            "version" => 1,
            "type" => "TaskAttemptIncremented",
            "payload" => %{"increment" => 1},
            "trace_id" => "tr",
            "span_id" => "s11",
            "actor" => "sys",
            "payload_hash" => "h11",
            "created_at" => "2024-01-01T00:11:00Z"
          },
          %{
            "event_id" => 102,
            "stream_id" => "task:#{task2}",
            "version" => 2,
            "type" => "attempt.started",
            "payload" => %{"attempt" => 1},
            "trace_id" => "tr",
            "span_id" => "s12",
            "actor" => "runner",
            "payload_hash" => "h12",
            "created_at" => "2024-01-01T00:11:01Z"
          },
          %{
            "event_id" => 103,
            "stream_id" => "task:#{task2}",
            "version" => 3,
            "type" => "attempt.finished",
            "payload" => %{"attempt" => 1, "error" => "crash"},
            "trace_id" => "tr",
            "span_id" => "s13",
            "actor" => "runner",
            "payload_hash" => "h13",
            "created_at" => "2024-01-01T00:12:00Z"
          }
        ]

    r = Projection.compute(events_with_fail, s, window: w)
    # task t1: done=1, task t2: failed=1, total with terminal=2 -> success_rate = 0.5
    assert Enum.find(r, &(&1["name"] == "task_success_rate"))["value"] == 0.5
  end

  test "task with attempt.timed_out -> failed", %{events: e, spans: s, win: w, task: task} do
    task2 = "t3"

    events_with_timeout =
      e ++
        [
          %{
            "event_id" => 200,
            "stream_id" => "task:#{task2}",
            "version" => 0,
            "type" => "TaskCreated",
            "payload" => %{"task_id" => task2},
            "trace_id" => "tr",
            "span_id" => "s20",
            "actor" => "sys",
            "payload_hash" => "h20",
            "created_at" => "2024-01-01T00:20:00Z"
          },
          %{
            "event_id" => 201,
            "stream_id" => "task:#{task2}",
            "version" => 1,
            "type" => "TaskAttemptIncremented",
            "payload" => %{"increment" => 1},
            "trace_id" => "tr",
            "span_id" => "s21",
            "actor" => "sys",
            "payload_hash" => "h21",
            "created_at" => "2024-01-01T00:21:00Z"
          },
          %{
            "event_id" => 202,
            "stream_id" => "task:#{task2}",
            "version" => 2,
            "type" => "attempt.started",
            "payload" => %{"attempt" => 1},
            "trace_id" => "tr",
            "span_id" => "s22",
            "actor" => "runner",
            "payload_hash" => "h22",
            "created_at" => "2024-01-01T00:21:01Z"
          },
          %{
            "event_id" => 203,
            "stream_id" => "task:#{task2}",
            "version" => 3,
            "type" => "attempt.timed_out",
            "payload" => %{"attempt" => 1},
            "trace_id" => "tr",
            "span_id" => "s23",
            "actor" => "runner",
            "payload_hash" => "h23",
            "created_at" => "2024-01-01T00:22:00Z"
          }
        ]

    r = Projection.compute(events_with_timeout, s, window: w)
    assert Enum.find(r, &(&1["name"] == "task_success_rate"))["value"] == 0.5
  end

  test "task with task.closed -> closed (not counted as success)", %{
    events: e,
    spans: s,
    win: w,
    task: task
  } do
    task2 = "t4"

    events_with_closed =
      e ++
        [
          %{
            "event_id" => 300,
            "stream_id" => "task:#{task2}",
            "version" => 0,
            "type" => "TaskCreated",
            "payload" => %{"task_id" => task2},
            "trace_id" => "tr",
            "span_id" => "s30",
            "actor" => "sys",
            "payload_hash" => "h30",
            "created_at" => "2024-01-01T00:30:00Z"
          },
          %{
            "event_id" => 301,
            "stream_id" => "task:#{task2}",
            "version" => 1,
            "type" => "TaskAttemptIncremented",
            "payload" => %{"increment" => 1},
            "trace_id" => "tr",
            "span_id" => "s31",
            "actor" => "sys",
            "payload_hash" => "h31",
            "created_at" => "2024-01-01T00:31:00Z"
          },
          %{
            "event_id" => 302,
            "stream_id" => "task:#{task2}",
            "version" => 2,
            "type" => "attempt.started",
            "payload" => %{"attempt" => 1},
            "trace_id" => "tr",
            "span_id" => "s32",
            "actor" => "runner",
            "payload_hash" => "h32",
            "created_at" => "2024-01-01T00:31:01Z"
          },
          %{
            "event_id" => 303,
            "stream_id" => "task:#{task2}",
            "version" => 3,
            "type" => "task.closed",
            "payload" => %{"task_id" => task2, "actor" => "human", "escalation_id" => "esc2"},
            "trace_id" => "tr",
            "span_id" => "s33",
            "actor" => "human",
            "payload_hash" => "h33",
            "created_at" => "2024-01-01T00:32:00Z"
          }
        ]

    r = Projection.compute(events_with_closed, s, window: w)
    # t1 done, t4 closed -> success_rate = 1/2 = 0.5
    assert Enum.find(r, &(&1["name"] == "task_success_rate"))["value"] == 0.5
  end

  test "incomplete escalation packet -> 0 completeness", %{events: e, spans: s, win: w} do
    base = Enum.at(e, 6)
    bad = put_in(base["payload"]["packet"]["spec_links"], [])
    r = Projection.compute([bad | Enum.slice(e, 0, 6)], s, window: w)
    assert Enum.find(r, &(&1["name"] == "escalation_packet_completeness"))["value"] == 0.0
  end

  test "lost_ack_events: version gaps detected" do
    # Stream with missing version (0, 2 -> missing 1)
    events = [
      %{
        "event_id" => 0,
        "stream_id" => "task:a",
        "version" => 0,
        "type" => "TaskCreated",
        "payload" => %{"task_id" => "a"},
        "trace_id" => "tr",
        "span_id" => "s1",
        "actor" => "sys",
        "payload_hash" => "h0",
        "created_at" => "2024-01-01T00:00:00Z"
      },
      %{
        "event_id" => 1,
        "stream_id" => "task:a",
        "version" => 2,
        "type" => "attempt.started",
        "payload" => %{"attempt" => 1},
        "trace_id" => "tr",
        "span_id" => "s2",
        "actor" => "sys",
        "payload_hash" => "h1",
        "created_at" => "2024-01-01T00:00:01Z"
      },
      %{
        "event_id" => 2,
        "stream_id" => "task:b",
        "version" => 0,
        "type" => "TaskCreated",
        "payload" => %{"task_id" => "b"},
        "trace_id" => "tr",
        "span_id" => "s3",
        "actor" => "sys",
        "payload_hash" => "h2",
        "created_at" => "2024-01-01T00:00:00Z"
      },
      %{
        "event_id" => 3,
        "stream_id" => "task:b",
        "version" => 1,
        "type" => "attempt.started",
        "payload" => %{"attempt" => 1},
        "trace_id" => "tr",
        "span_id" => "s4",
        "actor" => "sys",
        "payload_hash" => "h3",
        "created_at" => "2024-01-01T00:00:01Z"
      }
    ]

    # Stream a: versions [0, 2] -> expected 0..2 = 3 slots, unique 2, dup 0 -> lost = 1
    # Stream b: versions [0, 1] -> expected 0..1 = 2 slots, unique 2, dup 0 -> lost = 0
    # Total expected = 5, total lost = 1 -> ratio = 0.2
    r =
      Projection.compute(events, [],
        window: %{"start" => "2024-01-01T00:00:00Z", "end" => "2024-01-01T00:05:00Z"}
      )

    m = Enum.find(r, &(&1["name"] == "lost_ack_events"))
    assert m["value"] == 0.2
    assert m["numerator"] == 1
    assert m["denominator"] == 5
  end

  # SPEC-H63:AC-9 — risk/review/docs/fast-feedback metrics live in the dictionary.
  # SPEC-H65:AC-8 — risk, review, docs and specialized-agent metrics are in the dictionary.
  test "dictionary includes risk, review, docs and specialized-agent metrics" do
    names = Dictionary.all() |> Enum.map(& &1.name)

    for name <- [
          "risk_classification_coverage",
          "review_independence_rate",
          "docs_drift_rate",
          "specialized_agent_eval_coverage"
        ] do
      metric = Dictionary.get(name)
      assert metric != nil
      assert metric.coverage_rule > 0.0
      assert metric.guardrail != ""
    end

    assert "risk_classification_coverage" in names
  end

  # SPEC-H64:AC-8 — CI/CD, risk and post-merge metrics are in the dictionary with guardrails.
  test "dictionary includes CI/CD, risk and post-merge metrics" do
    for name <- [
          "ci_required_check_pass_rate",
          "ci_duration_p95",
          "merge_queue_wait_p95",
          "flaky_check_rate",
          "risk_under_classification_rate",
          "auto_merge_eligible_rate",
          "auto_merge_revert_rate",
          "post_merge_failure_rate",
          "time_to_detect",
          "time_to_revert",
          "learning_recurrence_drop",
          "setup_success_rate",
          "setup_drift"
        ] do
      metric = Dictionary.get(name)
      assert metric != nil, "missing metric #{name}"
      assert metric.coverage_rule > 0.0 and metric.guardrail != ""
      assert metric.definition_version == "1.0.0"
    end
  end
end
