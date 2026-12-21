defmodule Workshop.Trace.ContextTest do
  use ExUnit.Case
  alias Workshop.Trace.Context

  # SPEC-H63:AC-1
  # SPEC-H63:AC-2

  @tp "00-" <> String.duplicate("a", 32) <> "-" <> String.duplicate("b", 16) <> "-01"

  test "new/0 generates valid 32/16 hex IDs and traceparent" do
    ctx = Context.new()
    assert String.match?(ctx.trace_id, ~r/^[0-9a-f]{32}$/)
    assert String.match?(ctx.span_id, ~r/^[0-9a-f]{16}$/)
    assert ctx.traceparent == "00-#{ctx.trace_id}-#{ctx.span_id}-01"
  end

  test "new/0 produces unique IDs per call" do
    refute Context.new().trace_id == Context.new().trace_id
  end

  test "parse/1 round-trips valid traceparent" do
    ctx = Context.new()
    {:ok, p} = Context.parse(ctx.traceparent)

    assert p.trace_id == ctx.trace_id and p.span_id == ctx.span_id and p.version == "00" and
             p.flags == "01"
  end

  test "parse/1 rejects invalid", do: assert({:error, _} = Context.parse("invalid"))
  test "parse/1 rejects two parts", do: assert({:error, _} = Context.parse("00-only-two-parts"))

  test "parse/1 rejects non-hex",
    do:
      assert(
        {:error, _} =
          Context.parse(
            "00-" <> String.duplicate("g", 32) <> "-" <> String.duplicate("h", 16) <> "-01"
          )
      )

  test "parse/1 rejects short tid",
    do:
      assert(
        {:error, _} =
          Context.parse(
            "00-" <> String.duplicate("a", 30) <> "-" <> String.duplicate("b", 16) <> "-01"
          )
      )

  test "parse/1 rejects short sid",
    do:
      assert(
        {:error, _} =
          Context.parse(
            "00-" <> String.duplicate("a", 32) <> "-" <> String.duplicate("b", 14) <> "-01"
          )
      )

  test "parse/1 rejects long flags",
    do:
      assert(
        {:error, _} =
          Context.parse(
            "00-" <> String.duplicate("a", 32) <> "-" <> String.duplicate("b", 16) <> "-0123"
          )
      )

  test "link_previous/2 creates link" do
    tid = String.duplicate("a", 32)
    sid = String.duplicate("b", 16)
    link = Context.link_previous(tid, sid)
    assert link.trace_id == tid and link.span_id == sid
  end

  test "two attempts -> distinct trace_ids with link" do
    a1 = Context.new()
    a2 = Context.new()
    link = Context.link_previous(a1.trace_id, a1.span_id)
    assert a1.trace_id != a2.trace_id and link.trace_id == a1.trace_id
  end

  test "env/1 returns TRACEPARENT and TRACESTATE" do
    env = Context.env(@tp)
    assert Enum.find(env, &Map.has_key?(&1, "TRACEPARENT"))["TRACEPARENT"] == @tp
    assert Map.has_key?(Enum.find(env, &Map.has_key?(&1, "TRACESTATE")), "TRACESTATE")
  end

  test "env/1 includes orca vars when set" do
    with_env("ORCA_AGENT", "pi", "ORCA_WORKTREE", ".", "ORCA_RUN_ID", "run_123", fn ->
      ts = Enum.find(Context.env(@tp), &Map.has_key?(&1, "TRACESTATE"))["TRACESTATE"]
      assert String.contains?(ts, "orcaagent=pi") and String.contains?(ts, "orcawt=.")
    end)
  end

  test "env/1 omits unset orca vars" do
    with_env("ORCA_AGENT", nil, "ORCA_WORKTREE", nil, "ORCA_RUN_ID", nil, fn ->
      assert Enum.find(Context.env(@tp), &Map.has_key?(&1, "TRACESTATE"))["TRACESTATE"] == ""
    end)
  end

  defp with_env(k1, v1, k2, v2, k3, v3, fun) do
    o1 = System.get_env(k1)
    o2 = System.get_env(k2)
    o3 = System.get_env(k3)
    if v1, do: System.put_env(k1, v1), else: System.delete_env(k1)
    if v2, do: System.put_env(k2, v2), else: System.delete_env(k2)
    if v3, do: System.put_env(k3, v3), else: System.delete_env(k3)

    try do
      fun.()
    after
      if o1, do: System.put_env(k1, o1), else: System.delete_env(k1)
      if o2, do: System.put_env(k2, o2), else: System.delete_env(k2)
      if o3, do: System.put_env(k3, o3), else: System.delete_env(k3)
    end
  end
end
