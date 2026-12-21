defmodule Workshop.Eval.RecorderTest do
  use ExUnit.Case
  alias Workshop.Eval.Recorder
  alias Workshop.Trace.Span

  @tid String.duplicate("a", 32)
  @sid String.duplicate("b", 16)

  # SPEC-H63:AC-7 — evaluation results attach to traces/spans with validated IDs.
  test "attach/2 binds an eval record to a trace and span" do
    span = Span.start(name: "workshop.eval", trace_id: @tid)
    assert {:ok, attached} = Recorder.attach(%{task: "t", pass_at_1: false}, span)
    assert attached.trace_id == @tid and attached.span_id == span.span_id

    assert {:error, :invalid_trace_context} =
             Recorder.attach(%{}, %{trace_id: "bad", span_id: "bad"})
  end

  # SPEC-H63:AC-7 — failed traces become redacted eval dataset cases without content.
  test "dataset_case/2 redacts content and keeps only summary fields" do
    span =
      Span.start(
        name: "llm.call",
        trace_id: @tid,
        attributes: %{"gen_ai.response.content_length" => 10}
      )
      |> Span.finish(status: :error)

    rec = %{
      task: "t",
      pass_at_1: false,
      pass_at_repair: false,
      attempts: 2,
      tokens: 100,
      wall_ms: 50,
      trace_id: @tid,
      span_id: @sid,
      prompt: "secret"
    }

    c = Recorder.dataset_case(rec, [span])
    assert c["redacted"] == true and c["failed"] == true
    assert c["trace_id"] == @tid and c["metrics"]["pass_at_repair"] == false
    assert c["spans"] == [%{"name" => "llm.call", "status" => "error"}]
    refute Map.has_key?(c, "prompt")
    refute inspect(c) =~ "secret"
  end

  # SPEC-H63:AC-7 — trace mining returns compact span summaries only.
  test "mine/2 filters compact span summaries and defines guardrails" do
    ok = Span.start(name: "hkit.verify", trace_id: @tid) |> Span.finish(status: :ok)
    err = Span.start(name: "llm.call", trace_id: @tid) |> Span.finish(status: :error)
    rows = Recorder.mine([ok, err], status: :error)
    assert [%{name: "llm.call", status: :error}] = rows
    refute Map.has_key?(hd(rows), :attributes)
    assert Enum.any?(Recorder.guardrails(), &String.contains?(&1, "redacted"))
  end
end
