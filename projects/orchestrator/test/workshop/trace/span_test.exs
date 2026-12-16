defmodule Workshop.Trace.SpanTest do
  use ExUnit.Case

  alias Workshop.Trace.Span
  alias Workshop.Trace.Context

  # SPEC-H63:AC-1 — Spans carry trace_id/span_id, linked across attempts
  # SPEC-H63:AC-2 — Allowlist enforcement, forbidden keys dropped/counted, OTLP JSON output

  @trace_id_a String.duplicate("a", 32)
  @trace_id_b String.duplicate("b", 32)
  @trace_id_c String.duplicate("c", 32)
  @trace_id_d String.duplicate("d", 32)
  @span_id_b String.duplicate("b", 16)

  setup do
    # Clean up any test trace files
    on_exit(fn -> File.rm_rf!(".storage") end)
    :ok
  end

  describe "start/1" do
    test "creates span with required fields" do
      trace_id = @trace_id_a
      span = Span.start(name: "test.span", trace_id: trace_id)

      assert span.name == "test.span"
      assert span.kind == :internal
      assert span.trace_id == trace_id
      assert String.match?(span.span_id, ~r/^[0-9a-f]{16}$/)
      assert span.parent_span_id == nil
      assert span.start_time_ns > 0
      assert span.end_time_ns == nil
      assert span.status == :unset
      assert span.attributes == %{}
      assert span.links == []
      assert span.events == []
    end

    test "accepts parent_span_id and kind" do
      span =
        Span.start(
          name: "child",
          trace_id: @trace_id_a,
          parent_span_id: @span_id_b,
          kind: :client
        )

      assert span.parent_span_id == @span_id_b
      assert span.kind == :client
    end

    test "accepts initial attributes and links" do
      link =
        Context.link_previous(
          "prev" <> String.duplicate("a", 28),
          "prev" <> String.duplicate("b", 12)
        )

      span =
        Span.start(
          name: "test",
          trace_id: @trace_id_a,
          attributes: %{"workshop.task_id" => "task-1", "workshop.attempt" => 1},
          links: [link]
        )

      assert span.attributes["workshop.task_id"] == "task-1"
      assert span.attributes["workshop.attempt"] == 1
      assert length(span.links) == 1
      assert Enum.at(span.links, 0).trace_id == "prev" <> String.duplicate("a", 28)
    end
  end

  describe "finish/2" do
    test "sets end_time_ns and status" do
      span = Span.start(name: "test", trace_id: @trace_id_a)
      finished = Span.finish(span, status: :ok)

      assert finished.end_time_ns > 0
      assert finished.end_time_ns >= finished.start_time_ns
      assert finished.status == :ok
    end

    test "merges additional attributes" do
      span =
        Span.start(
          name: "test",
          trace_id: @trace_id_a,
          attributes: %{"workshop.task_id" => "task-1"}
        )

      finished =
        Span.finish(span,
          attributes: %{"workshop.attempt" => 2, "workshop.capability.name" => "repo.read_file"}
        )

      assert finished.attributes["workshop.task_id"] == "task-1"
      assert finished.attributes["workshop.attempt"] == 2
      assert finished.attributes["workshop.capability.name"] == "repo.read_file"
    end
  end

  describe "add_event/3" do
    test "adds event with timestamp and attributes" do
      span = Span.start(name: "test", trace_id: @trace_id_a)

      span =
        Span.add_event(
          span,
          "workshop.capability.call",
          %{"workshop.capability.name" => "repo.read_file"},
          123_000_000_000
        )

      assert length(span.events) == 1
      event = Enum.at(span.events, 0)
      assert event.name == "workshop.capability.call"
      assert event.timestamp_ns == 123_000_000_000
      assert event.attributes["workshop.capability.name"] == "repo.read_file"
    end
  end

  describe "put_attribute/3" do
    test "validates and adds allowed attribute" do
      span = Span.start(name: "test", trace_id: @trace_id_a)
      span = Span.put_attribute(span, "workshop.task_id", "task-42")

      assert span.attributes["workshop.task_id"] == "task-42"
    end

    test "rejects forbidden key in test mode" do
      span = Span.start(name: "test", trace_id: @trace_id_a)

      assert_raise ArgumentError, fn ->
        Span.put_attribute(span, "prompt", "secret prompt")
      end
    end

    test "rejects forbidden prefix in test mode" do
      span = Span.start(name: "test", trace_id: @trace_id_a)

      assert_raise ArgumentError, fn ->
        Span.put_attribute(span, "prompt.text", "secret")
      end
    end

    test "rejects key not in allowlist in test mode" do
      span = Span.start(name: "test", trace_id: @trace_id_a)

      assert_raise ArgumentError, fn ->
        Span.put_attribute(span, "custom.unknown.key", "value")
      end
    end

    test "allows allowlisted keys" do
      span = Span.start(name: "test", trace_id: @trace_id_a)

      allowed_keys = [
        "workshop.intent_id",
        "workshop.spec_id",
        "workshop.task_id",
        "orca.run_id",
        "orca.worktree",
        "gen_ai.system",
        "gen_ai.request.model",
        "hkit.version",
        "hkit.verdict",
        "hkit.tests_run",
        "hkit.tests_passed",
        "code.function",
        "code.namespace"
      ]

      for key <- allowed_keys do
        span = Span.put_attribute(span, key, "value")
        assert span.attributes[key] == "value"
      end
    end

    test "allows allowlisted prefixes" do
      span = Span.start(name: "test", trace_id: @trace_id_a)

      prefixed_keys = [
        "workshop.custom.metric",
        "orca.custom.field",
        "gen_ai.custom.attr",
        "hkit.custom.value",
        "code.custom.info",
        "resource.custom.data"
      ]

      for key <- prefixed_keys do
        span = Span.put_attribute(span, key, "value")
        assert span.attributes[key] == "value"
      end
    end
  end

  describe "attribute validation" do
    test "forbidden keys: prompt, completion, stdout, stderr, env, code" do
      span = Span.start(name: "test", trace_id: @trace_id_a)

      forbidden = ["prompt", "completion", "stdout", "stderr", "env", "code"]

      for key <- forbidden do
        assert_raise ArgumentError, fn ->
          Span.put_attribute(span, key, "value")
        end
      end
    end

    test "forbidden keys: secret, token, password, key, api_key, authorization" do
      span = Span.start(name: "test", trace_id: @trace_id_a)

      forbidden = ["secret", "token", "password", "key", "api_key", "authorization"]

      for key <- forbidden do
        assert_raise ArgumentError, fn ->
          Span.put_attribute(span, key, "value")
        end
      end
    end

    test "forbidden prefixes" do
      span = Span.start(name: "test", trace_id: @trace_id_a)

      forbidden_prefixes = [
        "prompt.",
        "completion.",
        "stdout.",
        "stderr.",
        "env.",
        "secret.",
        "token.",
        "password.",
        "key.",
        "api_key.",
        "authorization."
      ]

      for prefix <- forbidden_prefixes do
        assert_raise ArgumentError, fn ->
          Span.put_attribute(span, prefix <> "something", "value")
        end
      end
    end
  end

  describe "write_spans/2 and OTLP JSON" do
    # SPEC-H63:AC-2 — written file parses as JSON and spans share trace_id
    test "writes valid OTLP JSON to file" do
      trace_id = @trace_id_a

      span1 =
        Span.start(name: "workshop.task", trace_id: trace_id)
        |> Span.finish(
          status: :ok,
          attributes: %{"workshop.task_id" => "task-1", "workshop.attempt" => 1}
        )

      span2 =
        Span.start(name: "workshop.capability", trace_id: trace_id, parent_span_id: span1.span_id)
        |> Span.finish(status: :ok, attributes: %{"workshop.capability.name" => "repo.read_file"})

      dir = ".storage/orchestrator/traces/intent-1/task-1/attempt-1"
      path = Path.join(dir, "trace.otlp.json")

      {:ok, written_path} = Span.write_spans([span1, span2], path)
      assert written_path == path
      assert File.exists?(path)

      content = File.read!(path)
      json = Jason.decode!(content)

      # Verify OTLP structure
      assert json["resourceSpans"] != nil
      assert length(json["resourceSpans"]) == 1

      resource_span = Enum.at(json["resourceSpans"], 0)
      assert resource_span["resource"]["attributes"] != nil

      # Find trace_id in resource attributes
      trace_id_attr =
        Enum.find(resource_span["resource"]["attributes"], fn a ->
          a["key"] == "workshop.trace_id"
        end)

      assert trace_id_attr["value"]["stringValue"] == trace_id

      # Verify both spans present with same trace_id
      scope_spans = resource_span["scopeSpans"]
      all_spans = Enum.flat_map(scope_spans, & &1["spans"])
      assert length(all_spans) == 2

      for span <- all_spans do
        assert span["traceId"] == trace_id
        assert span["spanId"] != nil
        assert span["name"] != nil
      end
    end

    test "spans in same trace share trace_id" do
      trace_id = @trace_id_b

      spans =
        for i <- 1..3 do
          Span.start(name: "span-#{i}", trace_id: trace_id) |> Span.finish(status: :ok)
        end

      dir = ".storage/orchestrator/traces/intent-2/task-2/attempt-1"
      path = Path.join(dir, "trace.otlp.json")

      {:ok, _} = Span.write_spans(spans, path)
      content = File.read!(path)
      json = Jason.decode!(content)

      resource_span = Enum.at(json["resourceSpans"], 0)
      all_spans = Enum.flat_map(resource_span["scopeSpans"], & &1["spans"])

      for span <- all_spans do
        assert span["traceId"] == trace_id
      end
    end

    test "creates parent directory structure" do
      trace_id = @trace_id_c
      span = Span.start(name: "test", trace_id: trace_id) |> Span.finish(status: :ok)

      path = ".storage/orchestrator/traces/deep/nested/path/trace.otlp.json"
      {:ok, _} = Span.write_spans([span], path)

      assert File.exists?(path)
    end
  end

  describe "to_otlp_json/1" do
    test "produces valid JSON with correct structure" do
      trace_id = @trace_id_d

      span =
        Span.start(name: "workshop.task", trace_id: trace_id)
        |> Span.put_attribute("workshop.task_id", "task-1")
        |> Span.put_attribute("workshop.attempt", 1)
        |> Span.finish(status: :ok)

      json_str = Span.to_otlp_json([span])
      json = Jason.decode!(json_str)

      assert json["resourceSpans"] != nil
      rs = Enum.at(json["resourceSpans"], 0)
      assert rs["resource"]["attributes"] != nil
      assert rs["scopeSpans"] != nil
      assert length(rs["scopeSpans"]) == 1

      scope_span = Enum.at(rs["scopeSpans"], 0)
      otlp_span = Enum.at(scope_span["spans"], 0)
      assert otlp_span["name"] == "workshop.task"
      assert otlp_span["traceId"] == trace_id
      assert otlp_span["spanId"] == span.span_id
      # INTERNAL
      assert otlp_span["kind"] == 1
      # OK
      assert otlp_span["status"]["code"] == 1

      attrs = Enum.into(otlp_span["attributes"], %{}, fn a -> {a["key"], a["value"]} end)
      assert attrs["workshop.task_id"]["stringValue"] == "task-1"
      assert attrs["workshop.attempt"]["intValue"] == "1"
    end
  end

  describe "dropped attribute counting (production behavior)" do
    test "counts dropped forbidden attributes when not in test mode" do
      # Simulate production by passing raise_on_forbidden: false, test_mode: false
      result =
        Span.validate_attributes(%{"prompt" => "secret", "workshop.attempt" => 2},
          raise_on_forbidden: false,
          test_mode: false
        )

      assert result.allowed["workshop.attempt"] == 2
      assert !Map.has_key?(result.allowed, "prompt")
      assert result.dropped_count == 1
    end
  end
end
