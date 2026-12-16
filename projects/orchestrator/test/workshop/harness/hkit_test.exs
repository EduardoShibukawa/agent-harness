defmodule Workshop.Harness.HkitTest do
  use ExUnit.Case

  alias Workshop.Harness.Hkit

  @f_pass """
  #!/usr/bin/env elixir
  defmodule F do
    def main(a) do
      case a do
        ["verify", "--diff", "--ratchet", "--layer", "all", "--repo", w] ->
          r = %{verdict: "PASS", tree_hash: g(w), timestamp: DateTime.utc_now() |> DateTime.to_iso8601()}
          p = Path.join([w, ".storage", "harness", "r_" <> Integer.to_string(:rand.uniform(1_000_000)) <> ".json"])
          File.mkdir_p!(Path.dirname(p))
          File.write!(p, JSON.encode!(r))
          IO.puts(JSON.encode!(%{verdict: "PASS", receipt_path: p}))
          System.halt(0)
        _ ->
          IO.puts("bad: " <> inspect(a))
          System.halt(2)
      end
    end

    defp g(w) do
      case System.cmd("git", ["rev-parse", "HEAD"], cd: w) do
        {h, 0} -> String.trim(h)
        _ -> "h"
      end
    end
  end
  F.main(System.argv())
  """

  @f_fail """
  #!/usr/bin/env elixir
  IO.puts(JSON.encode!(%{verdict: "FAIL", receipt_path: ""}))
  System.halt(1)
  """

  @f_timeout """
  #!/usr/bin/env elixir
  :timer.sleep(10_000)
  System.halt(0)
  """

  @f_stale """
  #!/usr/bin/env elixir
  r = %{verdict: "PASS", tree_hash: "0" |> String.duplicate(40), timestamp: DateTime.utc_now() |> DateTime.to_iso8601()}
  w = Enum.at(System.argv(), 6)
  p = Path.join([w, ".storage", "harness", "s.json"])
  File.mkdir_p!(Path.dirname(p))
  File.write!(p, JSON.encode!(r))
  IO.puts(JSON.encode!(%{verdict: "PASS", receipt_path: p}))
  System.halt(0)
  """

  @f_noreceipt """
  #!/usr/bin/env elixir
  IO.puts(JSON.encode!(%{verdict: "PASS"}))
  System.halt(0)
  """

  @f_badjson """
  #!/usr/bin/env elixir
  IO.puts("not json")
  System.halt(0)
  """

  setup do
    tmp = System.tmp_dir!()
    wt = Path.join([tmp, "wt_#{:rand.uniform()}"])
    File.mkdir_p!(wt)

    System.cmd("git", ["init"], cd: wt)
    System.cmd("git", ["config", "user.email", "t@t.com"], cd: wt)
    System.cmd("git", ["config", "user.name", "T"], cd: wt)
    File.write!(Path.join([wt, "R.md"]), "# T\n")
    System.cmd("git", ["add", "."], cd: wt)
    System.cmd("git", ["commit", "-m", "i"], cd: wt)

    fakes = %{
      pass: @f_pass,
      fail: @f_fail,
      timeout: @f_timeout,
      stale: @f_stale,
      noreceipt: @f_noreceipt,
      badjson: @f_badjson
    }

    paths =
      Enum.reduce(fakes, %{}, fn {k, v}, acc ->
        p = Path.join([tmp, "f_#{k}.exs"])
        File.write!(p, v)
        File.chmod!(p, 0o755)
        Map.put(acc, k, p)
      end)

    on_exit(fn ->
      File.rm_rf!(wt)
      Enum.each(paths, fn {_, p} -> File.rm!(p) end)
    end)

    Map.put(paths, :wt, wt)
  end

  # SPEC-H62:AC-5 — capability API with receipts
  test "PASS verdict with receipt", %{wt: w, pass: p} do
    ctx = %{
      "traceparent" =>
        "00-#{:crypto.strong_rand_bytes(16) |> Base.encode16(case: :lower)}-#{:crypto.strong_rand_bytes(8) |> Base.encode16(case: :lower)}-01"
    }

    assert {:ok, %{verdict: "PASS", receipt: r, tree_hash: h}} =
             Hkit.run(w, [hkit_bin: p, timeout_ms: 10_000], ctx)

    assert r["verdict"] == "PASS" and r["tree_hash"] == h and String.length(h) == 40
  end

  # SPEC-H62:AC-6 — deterministic gates + receipts
  test("FAIL verdict", %{wt: w, fail: f},
    do:
      assert(
        {:error, {:non_zero_exit, 1, _}} = Hkit.run(w, [hkit_bin: f, timeout_ms: 5_000], %{})
      )
  )

  # SPEC-H62:AC-5 — process-group kill on timeout
  test("timeout kills process group", %{wt: w, timeout: t},
    do: assert({:error, :timeout} = Hkit.run(w, [hkit_bin: t, timeout_ms: 100], %{}))
  )

  # SPEC-H62:AC-6 — stale receipt rejected
  test("stale receipt rejected", %{wt: w, stale: s},
    do:
      assert({:error, {:stale_receipt, _}} = Hkit.run(w, [hkit_bin: s, timeout_ms: 10_000], %{}))
  )

  # SPEC-H62:AC-5 — missing receipt_path
  test("missing receipt_path", %{wt: w, noreceipt: n},
    do:
      assert({:error, {:missing_receipt, _}} = Hkit.run(w, [hkit_bin: n, timeout_ms: 5_000], %{}))
  )

  # SPEC-H62:AC-6 — invalid JSON
  test("invalid JSON", %{wt: w, badjson: b},
    do: assert({:error, {:invalid_json, _}} = Hkit.run(w, [hkit_bin: b, timeout_ms: 5_000], %{}))
  )

  # Integration: real hkit runs without crash
  @tag :integration
  test "real hkit verify runs", %{wt: w} do
    hkit = "~/.local/bin/hkit" |> Path.expand()

    if File.exists?(hkit) do
      assert match?({:error, _}, Hkit.run(w, [hkit_bin: hkit, timeout_ms: 10_000], %{}))
    else
      :ok
    end
  end
end
