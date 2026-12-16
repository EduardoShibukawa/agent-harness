defmodule Workshop.Trace.SpanTest do
  use ExUnit.Case
  alias Workshop.Trace.Span

  # SPEC-H63:AC-1, AC-2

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
    assert_raise ArgumentError, fn -> Span.validate_attributes(%{"x.y" => 1}) end
  end

  test "validate_attributes rejects prompt key" do
    assert_raise ArgumentError, fn -> Span.validate_attributes(%{"prompt" => "x"}) end
  end

  test "write_spans/2 writes OTLP JSON, file decodes, spans share trace_id" do
    s1 =
      Span.start(name: "a", trace_id: @tid_a)
      |> Span.finish(attributes: %{"workshop.task_id" => "t1"})

    s2 = Span.start(name: "b", trace_id: @tid_a, parent_span_id: s1.span_id) |> Span.finish()
    {:ok, _} = Span.write_spans([s1, s2], ".storage/o/t/a/trace.otlp.json")
    json = JSON.decode!(File.read!(".storage/o/t/a/trace.otlp.json"))
    rs = Enum.at(json["resourceSpans"], 0)

    assert Enum.find(rs["resource"]["attributes"], &(&1["key"] == "workshop.trace_id"))["value"][
             "stringValue"
           ] == @tid_a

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
end
