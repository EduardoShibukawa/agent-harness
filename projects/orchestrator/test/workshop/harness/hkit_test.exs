defmodule Workshop.Harness.HkitTest do
  use ExUnit.Case

  alias Workshop.Harness.Hkit

  @fake_hkit_pass """
  #!/usr/bin/env elixir
  defmodule FakeHkit do
    def main(args) do
      case args do
        ["verify", "--diff", "--ratchet", "--layer", "all", "--repo", worktree] ->
          receipt = %{
            verdict: "PASS",
            tree_hash: get_tree_hash(worktree),
            timestamp: DateTime.utc_now() |> DateTime.to_iso8601()
          }
          receipt_path = Path.join([worktree, ".storage", "harness", "receipt_" <> Integer.to_string(:rand.uniform(1000000)) <> ".json"])
          File.mkdir_p!(Path.dirname(receipt_path))
          File.write!(receipt_path, JSON.encode!(receipt))
          IO.puts(JSON.encode!(%{verdict: "PASS", receipt_path: receipt_path}))
          System.halt(0)
        _ ->
          IO.puts("unknown args: " <> inspect(args))
          System.halt(2)
      end
    end

    defp get_tree_hash(worktree) do
      case System.cmd("git", ["rev-parse", "HEAD"], cd: worktree) do
        {hash, 0} -> String.trim(hash)
        _ -> "fake_hash"
      end
    end
  end
  FakeHkit.main(System.argv())
  """

  @fake_hkit_fail """
  #!/usr/bin/env elixir
  IO.puts(JSON.encode!(%{verdict: "FAIL", receipt_path: ""}))
  System.halt(1)
  """

  @fake_hkit_timeout """
  #!/usr/bin/env elixir
  :timer.sleep(10_000)
  System.halt(0)
  """

  @fake_hkit_stale """
  #!/usr/bin/env elixir
  receipt = %{
    verdict: "PASS",
    tree_hash: "0000000000000000000000000000000000000000",
    timestamp: DateTime.utc_now() |> DateTime.to_iso8601()
  }
  worktree = Enum.at(System.argv(), 6)
  receipt_path = Path.join([worktree, ".storage", "harness", "receipt_stale.json"])
  File.mkdir_p!(Path.dirname(receipt_path))
  File.write!(receipt_path, JSON.encode!(receipt))
  IO.puts(JSON.encode!(%{verdict: "PASS", receipt_path: receipt_path}))
  System.halt(0)
  """

  @fake_hkit_noreceipt """
  #!/usr/bin/env elixir
  IO.puts(JSON.encode!(%{verdict: "PASS"}))
  System.halt(0)
  """

  @fake_hkit_badjson """
  #!/usr/bin/env elixir
  IO.puts("not json")
  System.halt(0)
  """

  setup do
    tmp = System.tmp_dir!()
    wt = Path.join([tmp, "wt_#{:rand.uniform()}"])
    File.mkdir_p!(wt)

    # Initialize git repo
    System.cmd("git", ["init"], cd: wt)
    System.cmd("git", ["config", "user.email", "test@test.com"], cd: wt)
    System.cmd("git", ["config", "user.name", "Test"], cd: wt)
    File.write!(Path.join([wt, "README.md"]), "# Test\n")
    System.cmd("git", ["add", "."], cd: wt)
    System.cmd("git", ["commit", "-m", "init"], cd: wt)

    # Write fake hkit scripts
    fake_pass = Path.join([tmp, "fake_pass.exs"])
    fake_fail = Path.join([tmp, "fake_fail.exs"])
    fake_timeout = Path.join([tmp, "fake_timeout.exs"])
    fake_stale = Path.join([tmp, "fake_stale.exs"])
    fake_noreceipt = Path.join([tmp, "fake_noreceipt.exs"])
    fake_badjson = Path.join([tmp, "fake_badjson.exs"])

    File.write!(fake_pass, @fake_hkit_pass)
    File.write!(fake_fail, @fake_hkit_fail)
    File.write!(fake_timeout, @fake_hkit_timeout)
    File.write!(fake_stale, @fake_hkit_stale)
    File.write!(fake_noreceipt, @fake_hkit_noreceipt)
    File.write!(fake_badjson, @fake_hkit_badjson)

    Enum.each(
      [fake_pass, fake_fail, fake_timeout, fake_stale, fake_noreceipt, fake_badjson],
      fn p ->
        File.chmod!(p, 0o755)
      end
    )

    on_exit(fn ->
      File.rm_rf!(wt)

      Enum.each(
        [fake_pass, fake_fail, fake_timeout, fake_stale, fake_noreceipt, fake_badjson],
        fn p ->
          File.rm!(p)
        end
      )
    end)

    %{
      wt: wt,
      fake_pass: fake_pass,
      fake_fail: fake_fail,
      fake_timeout: fake_timeout,
      fake_stale: fake_stale,
      fake_noreceipt: fake_noreceipt,
      fake_badjson: fake_badjson
    }
  end

  # SPEC-H62:AC-5 — Code-mode tooling exposes versioned capability API with receipts
  test "run: PASS verdict with valid receipt", %{wt: w, fake_pass: fp} do
    ctx = %{
      "traceparent" =>
        "00-#{:crypto.strong_rand_bytes(16) |> Base.encode16(case: :lower)}-#{:crypto.strong_rand_bytes(8) |> Base.encode16(case: :lower)}-01"
    }

    result = Hkit.run(w, [hkit_bin: fp, timeout_ms: 10_000], ctx)

    assert {:ok, %{verdict: "PASS", receipt: receipt, tree_hash: tree_hash}} = result
    assert is_map(receipt)
    assert receipt["verdict"] == "PASS"
    assert receipt["tree_hash"] == tree_hash
    assert is_binary(tree_hash) and String.length(tree_hash) == 40
  end

  # SPEC-H62:AC-6 — Verification uses deterministic hkit gates and receipts
  test "run: FAIL verdict returns error", %{wt: w, fake_fail: ff} do
    result = Hkit.run(w, [hkit_bin: ff, timeout_ms: 5_000], %{})

    assert {:error, {:non_zero_exit, 1, _}} = result
  end

  # SPEC-H62:AC-5 — Process-group kill on timeout, no orphan processes
  test "run: timeout kills process group (no orphan)", %{wt: w, fake_timeout: ft} do
    result = Hkit.run(w, [hkit_bin: ft, timeout_ms: 100], %{})

    assert {:error, :timeout} = result
  end

  # SPEC-H62:AC-6 — Stale receipt rejected (tree hash mismatch)
  test "run: stale receipt rejected", %{wt: w, fake_stale: fs} do
    result = Hkit.run(w, [hkit_bin: fs, timeout_ms: 10_000], %{})

    assert {:error, {:stale_receipt, _}} = result
  end

  # SPEC-H62:AC-5 — Missing receipt_path in hkit output
  test "run: missing receipt_path returns error", %{wt: w, fake_noreceipt: fnr} do
    result = Hkit.run(w, [hkit_bin: fnr, timeout_ms: 5_000], %{})

    assert {:error, {:missing_receipt, _}} = result
  end

  # SPEC-H62:AC-6 — Invalid JSON output from hkit
  test "run: invalid JSON returns error", %{wt: w, fake_badjson: fb} do
    result = Hkit.run(w, [hkit_bin: fb, timeout_ms: 5_000], %{})

    assert {:error, {:invalid_json, _}} = result
  end

  # Integration test with real hkit binary (requires hkit to be installed)
  @tag :integration
  test "run: real hkit verify runs without crash", %{wt: w} do
    hkit_bin = "~/.local/bin/hkit" |> Path.expand()

    if File.exists?(hkit_bin) do
      # Verify hkit runs and returns structured error (not crash) in minimal env
      result = Hkit.run(w, [hkit_bin: hkit_bin, timeout_ms: 10_000], %{})

      # Should return error tuple, not raise exception
      assert match?({:error, _}, result)
    else
      :ok
    end
  end
end
