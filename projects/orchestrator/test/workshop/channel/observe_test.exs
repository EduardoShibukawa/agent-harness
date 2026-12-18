defmodule Workshop.Channel.ObserveTest do
  use ExUnit.Case

  alias Workshop.Channel.Observe
  alias Workshop.Metrics.Dictionary
  alias Workshop.Trace.{Context, Span}

  # SPEC-H67:AC-11

  @trace %{trace_id: String.duplicate("a", 32), span_id: String.duplicate("b", 16)}

  @job %{
    job_kind: :sandbox_denial_suite,
    requester_role: "worker",
    queue_depth: 2,
    payload_hash: "sha256:abc"
  }

  test "start/2 parents to trace and keeps only allowlisted attributes" do
    span = Observe.start(@job, @trace)

    assert span.name == "workshop.channel"
    assert span.trace_id == @trace.trace_id
    assert span.parent_span_id == @trace.span_id
    assert span._dropped_count == 0
    assert %{dropped: 0} = Span.validate_attributes(span.attributes, strict: true)
    assert span.attributes["workshop.channel.job_kind"] == :sandbox_denial_suite
  end

  test "start/2 drops nil job attributes" do
    span = Observe.start(Map.put(@job, :queue_depth, nil), @trace)
    refute Map.has_key?(span.attributes, "workshop.channel.queue_depth")
  end

  test "an unlisted payload/script attribute is dropped, not stored" do
    result = Span.validate_attributes(%{"workshop.channel.payload" => "rm -rf /"}, strict: false)
    assert result.allowed == %{}
    assert result.dropped == 1
  end

  test "finish/2 marks :ok and records denial_reason when denied" do
    span = Observe.start(@job, @trace)

    ok = Observe.finish(span, %{status: :ok})
    assert ok.status == :ok
    assert ok.attributes["workshop.channel.status"] == "ok"
    refute Map.has_key?(ok.attributes, "workshop.channel.denial_reason")

    denied = Observe.finish(span, %{status: :denied, denial_reason: "CHANNEL_FULL"})
    assert denied.status == :error
    assert denied.attributes["workshop.channel.denial_reason"] == "CHANNEL_FULL"
    assert %{dropped: 0} = Span.validate_attributes(denied.attributes, strict: true)
  end

  test "child_context/1 yields a valid traceparent parented to the channel span" do
    span = Observe.start(@job, @trace)
    child = Observe.child_context(span)

    assert child.trace_id == span.trace_id
    assert child.parent_span_id == span.span_id
    assert {:ok, parsed} = Context.parse(child.traceparent)
    assert parsed.trace_id == span.trace_id
    assert parsed.span_id == span.span_id
  end

  test "event_payload/2 classifies denied and backpressure with allowlisted keys only" do
    denied = Observe.event_payload(@job, %{status: :denied, denial_reason: "CHANNEL_JOB_DENIED"})
    assert denied["type"] == "channel.denied"
    assert denied["payload"]["workshop.channel.denial_reason"] == "CHANNEL_JOB_DENIED"
    assert %{dropped: 0} = Span.validate_attributes(denied["payload"], strict: true)

    back = Observe.event_payload(@job, %{status: :ok})
    assert back["type"] == "channel.backpressure"
    refute Map.has_key?(back["payload"], "workshop.channel.denial_reason")
    refute Map.has_key?(back["payload"], "body")
  end

  test "dictionary gains exactly the two channel metrics with required fields" do
    names = Dictionary.all() |> Enum.map(& &1.name)
    assert length(names) == 12
    assert "channel_denied_count" in names and "channel_p95_ms" in names

    for name <- ["channel_denied_count", "channel_p95_ms"] do
      metric = Dictionary.get(name)
      refute is_nil(metric)
      assert metric.numerator != "" and metric.denominator != "" and metric.source != ""
      assert is_float(metric.coverage_rule)
      assert metric.definition_version == "1.0.0"
    end
  end
end
