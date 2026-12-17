defmodule Workshop.Metrics.ProjectionTest do
  use ExUnit.Case

  alias Workshop.Metrics.Projection
  alias Workshop.Metrics.Dictionary

  @test_task_id "test-task-123"

  # SPEC-H63:AC-3 — Deterministic signals with coverage rules
  # SPEC-H63:AC-4 — Versioned dictionary, span_ok_rate vs task_success_rate separated

  @fixed_seed_events [
    %{
      "event_id" => 0,
      "stream_id" => "task:" <> @test_task_id,
      "version" => 0,
      "type" => "TaskCreated",
      "payload" => %{"task_id" => @test_task_id},
      "trace_id" => "trace-1",
      "span_id" => "span-1",
      "actor" => "system",
      "payload_hash" => "hash_0",
      "created_at" => "2024-01-01T00:00:00Z"
    },
    %{
      "event_id" => 1,
      "stream_id" => "task:" <> @test_task_id,
      "version" => 1,
      "type" => "TaskStateChanged",
      "payload" => %{"state" => "done"},
      "trace_id" => "trace-1",
      "span_id" => "span-2",
      "actor" => "system",
      "payload_hash" => "hash_1",
      "created_at" => "2024-01-01T00:01:00Z"
    },
    %{
      "event_id" => 2,
      "stream_id" => "capability.calls",
      "version" => 0,
      "type" => "capability.called",
      "payload" => %{"receipt_hash" => "receipt-1", "actor" => "worker"},
      "trace_id" => "trace-1",
      "span_id" => "span-3",
      "actor" => "worker",
      "payload_hash" => "hash_2",
      "created_at" => "2024-01-01T00:02:00Z"
    },
    %{
      "event_id" => 3,
      "stream_id" => "capability.calls",
      "version" => 1,
      "type" => "capability.called",
      "payload" => %{"receipt_hash" => "", "actor" => "worker"},
      "trace_id" => "trace-1",
      "span_id" => "span-4",
      "actor" => "worker",
      "payload_hash" => "hash_3",
      "created_at" => "2024-01-01T00:03:00Z"
    },
    %{
      "event_id" => 4,
      "stream_id" => "escalation:esc-1",
      "version" => 0,
      "type" => "escalation.opened",
      "payload" => %{
        "escalation_id" => "esc-1",
        "task_id" => @test_task_id,
        "packet" => %{
          "question" => "Resume?",
          "options" => ["resume", "close"],
          "recommendation" => "resume",
          "summary" => "Test",
          "spec_links" => [["SPEC-H62", "§5"]],
          "task_links" => [@test_task_id],
          "evidence_hashes" => ["hash_1"],
          "diff_refs" => [],
          "paths_tried" => ["attempt 1"],
          "risk" => "high",
          "rollback" => "revert",
          "deadline" => "2024-01-02T00:00:00Z"
        }
      },
      "trace_id" => "trace-1",
      "span_id" => "span-5",
      "actor" => "system",
      "payload_hash" => "hash_4",
      "created_at" => "2024-01-01T00:04:00Z"
    }
  ]

  @fixed_seed_spans [
    %{
      "name" => "workshop.task",
      "trace_id" => "trace-1",
      "span_id" => "span-1",
      "parent_span_id" => nil,
      "start_time_ns" => 1_000_000_000,
      "end_time_ns" => 2_000_000_000,
      "attributes" => %{"workshop.task_id" => @test_task_id},
      "status" => :ok,
      "links" => [],
      "_dropped_count" => 0
    },
    %{
      "name" => "workshop.capability",
      "trace_id" => "trace-1",
      "span_id" => "span-2",
      "parent_span_id" => "span-1",
      "start_time_ns" => 1_100_000_000,
      "end_time_ns" => 1_500_000_000,
      "attributes" => %{"workshop.capability.name" => "repo.read_file"},
      "status" => :ok,
      "links" => [],
      "_dropped_count" => 0
    },
    %{
      "name" => "hkit.verify",
      "trace_id" => "trace-1",
      "span_id" => "span-3",
      "parent_span_id" => "span-1",
      "start_time_ns" => 1_600_000_000,
      "end_time_ns" => 1_900_000_000,
      "attributes" => %{"hkit.verdict" => "PASS"},
      "status" => :ok,
      "links" => [],
      "_dropped_count" => 0
    }
  ]

  # Property: recomputing from same events gives same source_digest and values
  test "recomputing from same events gives same source_digest and values" do
    # SPEC-H63:AC-3
    window = %{
      "start" => "2024-01-01T00:00:00Z",
      "end" => "2024-01-01T00:05:00Z"
    }

    result1 = Projection.compute(@fixed_seed_events, @fixed_seed_spans, window: window)
    result2 = Projection.compute(@fixed_seed_events, @fixed_seed_spans, window: window)

    assert result1 == result2

    # Check specific metrics have expected digests
    Enum.each(result1, fn m ->
      assert m["source_digest"] != ""
      assert String.length(m["source_digest"]) == 16
      assert m["definition_version"] == "1.0.0"
      assert m["window"] == window
    end)
  end

  # Tampered event → different digest
  test "tampered event produces different source_digest" do
    # SPEC-H63:AC-3
    window = %{
      "start" => "2024-01-01T00:00:00Z",
      "end" => "2024-01-01T00:05:00Z"
    }

    result1 = Projection.compute(@fixed_seed_events, @fixed_seed_spans, window: window)

    # Tamper: change receipt_hash on one capability call from "receipt-1" to ""
    tampered_events =
      Enum.map(@fixed_seed_events, fn e ->
        if e["event_id"] == 2 do
          Map.put(e, "payload", Map.put(e["payload"], "receipt_hash", ""))
        else
          e
        end
      end)

    result2 = Projection.compute(tampered_events, @fixed_seed_spans, window: window)

    # Find capability_receipt_coverage metric
    m1 = Enum.find(result1, &(&1["name"] == "capability_receipt_coverage"))
    m2 = Enum.find(result2, &(&1["name"] == "capability_receipt_coverage"))

    assert m1["source_digest"] != m2["source_digest"]
    assert m1["value"] != m2["value"]
  end

  # Low coverage → insufficient_data
  test "low coverage returns insufficient_data" do
    # SPEC-H63:AC-3
    # Empty events = no coverage for most metrics
    empty_events = []
    empty_spans = []

    window = %{
      "start" => "2024-01-01T00:00:00Z",
      "end" => "2024-01-01T00:05:00Z"
    }

    result = Projection.compute(empty_events, empty_spans, window: window)

    # Most metrics should be insufficient_data due to 0 coverage
    Enum.each(result, fn m ->
      if m["coverage"] < 0.95 do
        assert m["value"] == :insufficient_data, "Metric #{m["name"]} should be insufficient_data"
      end
    end)

    # task_success_rate has 0 coverage (no tasks created)
    task_success = Enum.find(result, &(&1["name"] == "task_success_rate"))
    assert task_success["value"] == :insufficient_data
    assert task_success["coverage"] == 0.0

    # span_ok_rate has 1.0 coverage (no expected spans = vacuously complete) but 0.0 value
    span_ok = Enum.find(result, &(&1["name"] == "span_ok_rate"))
    assert span_ok["value"] == 0.0
    assert span_ok["coverage"] == 1.0
  end

  # Dictionary has all required metrics with correct structure
  test "dictionary contains all MVP metrics with required fields" do
    # SPEC-H63:AC-4
    metrics = Dictionary.all()

    required_names = [
      "lost_ack_events",
      "capability_receipt_coverage",
      "escalation_packet_completeness",
      "task_success_rate",
      "span_ok_rate",
      "trace_coverage",
      "span_completeness",
      "time_to_first_signal_p95",
      "verified_change_rate",
      "code_mode_tokens_ratio"
    ]

    Enum.each(required_names, fn name ->
      metric = Dictionary.get(name)
      refute is_nil(metric), "Missing metric: #{name}"

      assert is_binary(metric.name)
      assert is_binary(metric.unit)
      assert is_binary(metric.numerator)
      assert is_binary(metric.denominator)
      assert is_binary(metric.source)
      assert is_float(metric.coverage_rule) or is_integer(metric.coverage_rule)
      assert is_binary(metric.owner)
      assert is_binary(metric.guardrail)
      assert is_binary(metric.definition_version)
      assert metric.definition_version == "1.0.0"
    end)

    # Verify span_ok_rate and task_success_rate are separate metrics
    assert Dictionary.get("span_ok_rate") != nil
    assert Dictionary.get("task_success_rate") != nil

    assert Dictionary.get("span_ok_rate").guardrail !=
             Dictionary.get("task_success_rate").guardrail
  end

  # Specific metric value checks for the fixture
  test "capability_receipt_coverage computes 0.5 with 1 of 2 receipts" do
    # SPEC-H63:AC-3, AC-4
    window = %{
      "start" => "2024-01-01T00:00:00Z",
      "end" => "2024-01-01T00:05:00Z"
    }

    result = Projection.compute(@fixed_seed_events, @fixed_seed_spans, window: window)

    metric = Enum.find(result, &(&1["name"] == "capability_receipt_coverage"))
    assert metric["value"] == 0.5
    assert metric["numerator"] == 1
    assert metric["denominator"] == 2
    assert metric["coverage"] == 1.0
  end

  test "escalation_packet_completeness computes 1.0 for complete packet" do
    # SPEC-H63:AC-3
    window = %{
      "start" => "2024-01-01T00:00:00Z",
      "end" => "2024-01-01T00:05:00Z"
    }

    result = Projection.compute(@fixed_seed_events, @fixed_seed_spans, window: window)

    metric = Enum.find(result, &(&1["name"] == "escalation_packet_completeness"))
    assert metric["value"] == 1.0
    assert metric["numerator"] == 1
    assert metric["denominator"] == 1
    assert metric["coverage"] == 1.0
  end

  test "span_ok_rate computes 1.0 when all spans ok" do
    # SPEC-H63:AC-4 — separate from task_success_rate
    window = %{
      "start" => "2024-01-01T00:00:00Z",
      "end" => "2024-01-01T00:05:00Z"
    }

    result = Projection.compute(@fixed_seed_events, @fixed_seed_spans, window: window)

    metric = Enum.find(result, &(&1["name"] == "span_ok_rate"))
    # 3 spans, all :ok, 3 expected names present
    assert metric["value"] == 1.0
    assert metric["coverage"] > 0.0
  end

  test "task_success_rate computes 1.0 when task done" do
    # SPEC-H63:AC-4 — separate from span_ok_rate
    window = %{
      "start" => "2024-01-01T00:00:00Z",
      "end" => "2024-01-01T00:05:00Z"
    }

    result = Projection.compute(@fixed_seed_events, @fixed_seed_spans, window: window)

    metric = Enum.find(result, &(&1["name"] == "task_success_rate"))
    assert metric["value"] == 1.0
    assert metric["numerator"] == 1
    assert metric["denominator"] == 1
    assert metric["coverage"] == 1.0
  end

  # Incomplete escalation packet → 0 completeness
  test "incomplete escalation packet returns 0 completeness" do
    # SPEC-H63:AC-3
    base_event = Enum.at(@fixed_seed_events, 4)

    incomplete_packet = %{
      "question" => "Resume?",
      "options" => ["resume", "close"],
      "recommendation" => "resume",
      "summary" => "Test",
      "spec_links" => [],
      "task_links" => [],
      "evidence_hashes" => [],
      "diff_refs" => [],
      "paths_tried" => [],
      "risk" => "high",
      "rollback" => "revert",
      "deadline" => "2024-01-02T00:00:00Z"
    }

    incomplete_event =
      [
        Map.put(
          base_event,
          "payload",
          Map.put(base_event["payload"], "packet", incomplete_packet)
        )
      ] ++ Enum.slice(@fixed_seed_events, 0, 4)

    window = %{
      "start" => "2024-01-01T00:00:00Z",
      "end" => "2024-01-01T00:05:00Z"
    }

    result = Projection.compute(incomplete_event, @fixed_seed_spans, window: window)

    metric = Enum.find(result, &(&1["name"] == "escalation_packet_completeness"))
    assert metric["value"] == 0.0
    assert metric["numerator"] == 0
    assert metric["denominator"] == 1
  end
end
