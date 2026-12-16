defmodule Workshop.Trace.ContextTest do
  use ExUnit.Case

  alias Workshop.Trace.Context

  # SPEC-H63:AC-1 — Trace context propagation and correlation
  # SPEC-H63:AC-2 — Attribute policy (no forbidden content in context)

  @trace_id_32 String.duplicate("a", 32)
  @span_id_16 String.duplicate("b", 16)
  @traceparent_32_16 "00-#{@trace_id_32}-#{@span_id_16}-01"

  describe "new/0" do
    test "generates valid trace_id (32 hex) and span_id (16 hex)" do
      ctx = Context.new()

      assert String.match?(ctx.trace_id, ~r/^[0-9a-f]{32}$/)
      assert String.match?(ctx.span_id, ~r/^[0-9a-f]{16}$/)
      assert ctx.traceparent == "00-#{ctx.trace_id}-#{ctx.span_id}-01"
    end

    test "generates unique trace_ids on each call" do
      ctx1 = Context.new()
      ctx2 = Context.new()

      refute ctx1.trace_id == ctx2.trace_id
      refute ctx1.span_id == ctx2.span_id
    end
  end

  describe "child_span/1" do
    test "creates new span_id with same trace_id" do
      ctx = Context.new()
      child = Context.child_span(ctx.trace_id)

      assert child.span_id != ctx.span_id
      assert String.match?(child.span_id, ~r/^[0-9a-f]{16}$/)
      assert child.traceparent == "00-#{ctx.trace_id}-#{child.span_id}-01"
    end
  end

  describe "parse/1 and traceparent round-trip" do
    # SPEC-H63:AC-1 — traceparent round-trip
    test "parses valid traceparent and round-trips" do
      ctx = Context.new()
      {:ok, parsed} = Context.parse(ctx.traceparent)

      assert parsed.trace_id == ctx.trace_id
      assert parsed.span_id == ctx.span_id
      assert parsed.version == "00"
      assert parsed.flags == "01"
    end

    test "rejects malformed traceparent" do
      assert {:error, _} = Context.parse("invalid")
      assert {:error, _} = Context.parse("00-only-two-parts")
      # non-hex
      assert {:error, _} =
               Context.parse(
                 "00-" <> String.duplicate("g", 32) <> "-" <> String.duplicate("h", 16) <> "-01"
               )
    end

    test "rejects wrong hex lengths" do
      short_trace =
        "00-" <> String.duplicate("a", 30) <> "-" <> String.duplicate("b", 16) <> "-01"

      short_span = "00-" <> String.duplicate("a", 32) <> "-" <> String.duplicate("b", 14) <> "-01"

      long_flags =
        "00-" <> String.duplicate("a", 32) <> "-" <> String.duplicate("b", 16) <> "-0123"

      assert {:error, _} = Context.parse(short_trace)
      assert {:error, _} = Context.parse(short_span)
      assert {:error, _} = Context.parse(long_flags)
    end
  end

  describe "link_previous/2" do
    # SPEC-H63:AC-1 — retry span links
    test "creates link to previous attempt" do
      link = Context.link_previous(@trace_id_32, @span_id_16)

      assert link.trace_id == @trace_id_32
      assert link.span_id == @span_id_16
    end

    test "two attempts produce two trace_ids with a link" do
      attempt1 = Context.new()
      attempt2 = Context.new()
      link = Context.link_previous(attempt1.trace_id, attempt1.span_id)

      assert attempt1.trace_id != attempt2.trace_id
      assert link.trace_id == attempt1.trace_id
      assert link.span_id == attempt1.span_id
    end
  end

  describe "env/1" do
    # SPEC-H63:AC-1 — TRACEPARENT/TRACESTATE for Port
    test "returns TRACEPARENT and TRACESTATE pairs" do
      traceparent = @traceparent_32_16
      env = Context.env(traceparent)

      assert Enum.any?(env, &Map.has_key?(&1, "TRACEPARENT"))
      assert Enum.any?(env, &Map.has_key?(&1, "TRACESTATE"))

      tp = Enum.find(env, &Map.has_key?(&1, "TRACEPARENT"))["TRACEPARENT"]
      assert tp == traceparent
    end

    test "includes orcaagent/orcawt/orcarun when set" do
      with_env("ORCA_AGENT", "pi", "ORCA_WORKTREE", ".", "ORCA_RUN_ID", "run_123", fn ->
        traceparent = @traceparent_32_16
        env = Context.env(traceparent)

        ts = Enum.find(env, &Map.has_key?(&1, "TRACESTATE"))["TRACESTATE"]
        assert String.contains?(ts, "orcaagent=pi")
        assert String.contains?(ts, "orcawt=.")
        assert String.contains?(ts, "orcarun=run_123")
      end)
    end

    test "omits unset orca vars" do
      with_env("ORCA_AGENT", nil, "ORCA_WORKTREE", nil, "ORCA_RUN_ID", nil, fn ->
        traceparent = @traceparent_32_16
        env = Context.env(traceparent)

        ts = Enum.find(env, &Map.has_key?(&1, "TRACESTATE"))["TRACESTATE"]
        assert ts == ""
      end)
    end
  end

  describe "extract_from_env/0" do
    test "extracts trace_id and span_id from TRACEPARENT env" do
      traceparent = @traceparent_32_16

      with_env("TRACEPARENT", traceparent, fn ->
        assert {:ok, %{trace_id: trace_id, span_id: span_id}} = Context.extract_from_env()
        assert trace_id == @trace_id_32
        assert span_id == @span_id_16
      end)
    end

    test "returns :not_found when TRACEPARENT not set" do
      with_env("TRACEPARENT", nil, fn ->
        assert :not_found = Context.extract_from_env()
      end)
    end

    test "returns :not_found for invalid TRACEPARENT" do
      with_env("TRACEPARENT", "invalid", fn ->
        assert :not_found = Context.extract_from_env()
      end)
    end
  end

  # Fixed-seed property check for entropy
  describe "entropy property" do
    test "trace_id and span_id have sufficient entropy (fixed seed)" do
      # Generate 1000 IDs and check for collisions (birthday bound: expect ~0 for 128/64 bits)
      ids = for _ <- 1..1000, do: Context.new()
      trace_ids = Enum.map(ids, & &1.trace_id)
      span_ids = Enum.map(ids, & &1.span_id)

      assert length(Enum.uniq(trace_ids)) == 1000
      assert length(Enum.uniq(span_ids)) == 1000
    end
  end

  # Helper to temporarily set env vars
  defp with_env(key1, val1, key2, val2, key3, val3, fun) do
    orig1 = System.get_env(key1)
    orig2 = System.get_env(key2)
    orig3 = System.get_env(key3)

    if val1, do: System.put_env(key1, val1), else: System.delete_env(key1)
    if val2, do: System.put_env(key2, val2), else: System.delete_env(key2)
    if val3, do: System.put_env(key3, val3), else: System.delete_env(key3)

    try do
      fun.()
    after
      if orig1, do: System.put_env(key1, orig1), else: System.delete_env(key1)
      if orig2, do: System.put_env(key2, orig2), else: System.delete_env(key2)
      if orig3, do: System.put_env(key3, orig3), else: System.delete_env(key3)
    end
  end

  defp with_env(key, val, fun) do
    orig = System.get_env(key)
    if val, do: System.put_env(key, val), else: System.delete_env(key)

    try do
      fun.()
    after
      if orig, do: System.put_env(key, orig), else: System.delete_env(key)
    end
  end
end
