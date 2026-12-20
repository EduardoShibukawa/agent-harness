defmodule Workshop.Trace.SpanTest do
  use ExUnit.Case
  alias Workshop.Trace.Span

  # SPEC-H63:AC-1
  # SPEC-H63:AC-2

  setup do
    on_exit(fn -> File.rm_rf!(".storage") end)
    :ok
  end

  @tid_a String.duplicate("a", 32)
  @tid_b String.duplicate("b", 32)
  @sid_b String.duplicate("b", 16)

  test "start/1 creates span with required fields" do
    s = Span.start(name: "t", trace_id: @tid_a)
    assert s.name == "t" and s.trace_id == @tid_a and s.status == :unset
    assert String.match?(s.span_id, ~r/^[0-9a-f]{16}$/)
  end

  test "start/1 accepts parent_span_id and attributes" do
    s =
      Span.start(
        name: "c",
        trace_id: @tid_a,
        parent_span_id: @sid_b,
        attributes: %{"workshop.task_id" => "t1"}
      )

    assert s.parent_span_id == @sid_b and s.attributes["workshop.task_id"] == "t1"
  end

  test "finish/2 sets end_time_ns and status" do
    s = Span.start(name: "x", trace_id: @tid_a) |> Span.finish(status: :ok)
    assert s.end_time_ns > 0 and s.status == :ok
  end

  test "validate_attributes rejects unknown key in test mode" do
    assert_raise ArgumentError, fn -> Span.validate_attributes(%{"x.y" => 1}, strict: true) end
  end

  test "validate_attributes rejects prompt key" do
    assert_raise ArgumentError, fn ->
      Span.validate_attributes(%{"prompt" => "x"}, strict: true)
    end
  end

  # SPEC-H63 §2.3: exact-key allowlist only - prefixes must not allow forbidden keys
  test "validate_attributes rejects gen_ai.prompt in test mode" do
    assert_raise ArgumentError, fn ->
      Span.validate_attributes(%{"gen_ai.prompt" => "x"}, strict: true)
    end
  end

  test "validate_attributes rejects gen_ai.completion in test mode" do
    assert_raise ArgumentError, fn ->
      Span.validate_attributes(%{"gen_ai.completion" => "x"}, strict: true)
    end
  end

  test "validate_attributes rejects workshop.stdout in test mode" do
    assert_raise ArgumentError, fn ->
      Span.validate_attributes(%{"workshop.stdout" => "x"}, strict: true)
    end
  end

  test "validate_attributes rejects hkit.env in test mode" do
    assert_raise ArgumentError, fn ->
      Span.validate_attributes(%{"hkit.env" => "x"}, strict: true)
    end
  end

  test "validate_attributes rejects code.code in test mode" do
    assert_raise ArgumentError, fn ->
      Span.validate_attributes(%{"code.code" => "x"}, strict: true)
    end
  end

  test "validate_attributes rejects resource.absolute in test mode" do
    assert_raise ArgumentError, fn ->
      Span.validate_attributes(%{"resource.absolute" => "x"}, strict: true)
    end
  end

  test "validate_attributes accepts exact allowlisted key: workshop.task_id" do
    result = Span.validate_attributes(%{"workshop.task_id" => "t1"})
    assert result.allowed["workshop.task_id"] == "t1"
    assert result.dropped == 0
  end

  test "validate_attributes drops string > 256 bytes and counts it" do
    long = String.duplicate("x", 300)
    result = Span.validate_attributes(%{"workshop.task_id" => long}, strict: false)
    assert result.allowed == %{}
    assert result.dropped == 1
  end

  test "write_spans/2 writes OTLP JSON, file decodes, spans share trace_id" do
    s1 =
      Span.start(name: "a", trace_id: @tid_a)
      |> Span.finish(attributes: %{"workshop.task_id" => "t1"})

    s2 = Span.start(name: "b", trace_id: @tid_a, parent_span_id: s1.span_id) |> Span.finish()
    {:ok, _} = Span.write_spans([s1, s2], ".storage/o/t/a/trace.otlp.json")
    json = JSON.decode!(File.read!(".storage/o/t/a/trace.otlp.json"))
    rs = Enum.at(json["resourceSpans"], 0)

    # workshop.trace_id resource attribute removed
    refute Enum.find(rs["resource"]["attributes"], &(&1["key"] == "workshop.trace_id"))

    all = Enum.flat_map(rs["scopeSpans"], & &1["spans"])
    assert Enum.all?(all, &(&1["traceId"] == @tid_a))
  end

  test "multiple spans in same trace share trace_id" do
    ss = for i <- 1..3, do: Span.start(name: "s#{i}", trace_id: @tid_b) |> Span.finish()
    {:ok, _} = Span.write_spans(ss, ".storage/o/t/b/trace.otlp.json")
    json = JSON.decode!(File.read!(".storage/o/t/b/trace.otlp.json"))

    assert Enum.all?(
             Enum.flat_map(Enum.at(json["resourceSpans"], 0)["scopeSpans"], & &1["spans"]),
             &(&1["traceId"] == @tid_b)
           )
  end

  test "write_spans/2 returns error tuple on write failure" do
    # Write to a directory that doesn't exist and can't be created
    {:error, _} = Span.write_spans([], "/invalid/path/trace.otlp.json")
  end

  test "OTLP shape: one scopeSpans per trace, not grouped by span name" do
    s1 = Span.start(name: "a", trace_id: @tid_a) |> Span.finish()
    s2 = Span.start(name: "b", trace_id: @tid_a) |> Span.finish()
    {:ok, _} = Span.write_spans([s1, s2], ".storage/o/t/c/trace.otlp.json")
    json = JSON.decode!(File.read!(".storage/o/t/c/trace.otlp.json"))

    rs = Enum.at(json["resourceSpans"], 0)
    scope_spans = rs["scopeSpans"]
    assert length(scope_spans) == 1
    spans = Enum.at(scope_spans, 0)["spans"]
    assert length(spans) == 2
  end
end
