defmodule Workshop.Harness.HkitTest do
  use ExUnit.Case

  alias Workshop.Harness.Hkit

  @fake_pass """
  #!/usr/bin/env elixir
  defmodule F do
    def main(a) do
      case a do
        ["verify","--diff","--ratchet","--layer","all","--repo",w]->
          sha = g(w)
          full_hash = "blake3:" <> (:crypto.strong_rand_bytes(32) |> Base.encode16(case: :lower))
          short_hash = String.slice(full_hash, 0, 18)
          r = %{
            receipt_id: "rcpt-test",
            git_sha: sha,
            working_tree_hash: full_hash,
            receipt_hash: full_hash,
            verdict: "PASS",
            tests_run: 10,
            tests_passed: 10,
            tests_failed: 0,
            stacks_checked: ["rust"],
            layers_checked: ["all"],
            ratchet_status: "PASS",
            timestamp_utc: DateTime.utc_now() |> DateTime.to_iso8601(),
            epoch_secs: DateTime.utc_now() |> DateTime.to_unix(),
            command: "test",
            summary: "test",
            features_profile: "test"
          }
          p = Path.join([w, ".storage", "receipts", "latest.json"])
          File.mkdir_p!(Path.dirname(p))
          File.write!(p, JSON.encode!(r))
          IO.puts(JSON.encode!(%{verdict: "PASS", receipt_hash: short_hash}))
          System.halt(0)
        _->IO.puts("bad: "<>inspect(a));System.halt(2)
      end
    end
    defp g(w) do
      case System.cmd("git",["rev-parse","HEAD"], cd: w) do
        {h,0}->String.trim(h)
        _->"h"
      end
    end
  end
  F.main(System.argv())
  """

  @fake_fail """
  #!/usr/bin/env elixir
  w = Enum.at(System.argv(), 6)
  sha = case System.cmd("git",["rev-parse","HEAD"], cd: w) do
    {h,0}->String.trim(h)
    _->"h"
  end
  full_hash = "blake3:" <> (:crypto.strong_rand_bytes(32) |> Base.encode16(case: :lower))
  short_hash = String.slice(full_hash, 0, 18)
  r = %{
    receipt_id: "rcpt-test",
    git_sha: sha,
    working_tree_hash: full_hash,
    receipt_hash: full_hash,
    verdict: "FAIL",
    tests_run: 10,
    tests_passed: 8,
    tests_failed: 2,
    stacks_checked: ["rust"],
    layers_checked: ["all"],
    ratchet_status: "FAIL",
    timestamp_utc: DateTime.utc_now() |> DateTime.to_iso8601(),
    epoch_secs: DateTime.utc_now() |> DateTime.to_unix(),
    command: "test",
    summary: "test",
    features_profile: "test"
  }
  p = Path.join([w, ".storage", "receipts", "latest.json"])
  File.mkdir_p!(Path.dirname(p))
  File.write!(p, JSON.encode!(r))
  IO.puts(JSON.encode!(%{verdict: "FAIL", receipt_hash: short_hash}))
  System.halt(1)
  """

  @fake_timeout """
  #!/usr/bin/env elixir
  :timer.sleep(10_000)
  System.halt(0)
  """

  @fake_stale_git_sha """
  #!/usr/bin/env elixir
  w = Enum.at(System.argv(), 6)
  full_hash = "blake3:" <> (:crypto.strong_rand_bytes(32) |> Base.encode16(case: :lower))
  short_hash = String.slice(full_hash, 0, 18)
  r = %{
    receipt_id: "rcpt-test",
    git_sha: "0000000000000000000000000000000000000000",
    working_tree_hash: full_hash,
    receipt_hash: full_hash,
    verdict: "PASS",
    tests_run: 10,
    tests_passed: 10,
    tests_failed: 0,
    stacks_checked: ["rust"],
    layers_checked: ["all"],
    ratchet_status: "PASS",
    timestamp_utc: DateTime.utc_now() |> DateTime.to_iso8601(),
    epoch_secs: DateTime.utc_now() |> DateTime.to_unix(),
    command: "test",
    summary: "test",
    features_profile: "test"
  }
  p = Path.join([w, ".storage", "receipts", "latest.json"])
  File.mkdir_p!(Path.dirname(p))
  File.write!(p, JSON.encode!(r))
  IO.puts(JSON.encode!(%{verdict: "PASS", receipt_hash: short_hash}))
  System.halt(0)
  """

  @fake_stale_epoch """
  #!/usr/bin/env elixir
  w = Enum.at(System.argv(), 6)
  sha = case System.cmd("git",["rev-parse","HEAD"], cd: w) do
    {h,0}->String.trim(h)
    _->"h"
  end
  full_hash = "blake3:" <> (:crypto.strong_rand_bytes(32) |> Base.encode16(case: :lower))
  short_hash = String.slice(full_hash, 0, 18)
  r = %{
    receipt_id: "rcpt-test",
    git_sha: sha,
    working_tree_hash: full_hash,
    receipt_hash: full_hash,
    verdict: "PASS",
    tests_run: 10,
    tests_passed: 10,
    tests_failed: 0,
    stacks_checked: ["rust"],
    layers_checked: ["all"],
    ratchet_status: "PASS",
    timestamp_utc: DateTime.utc_now() |> DateTime.to_iso8601(),
    epoch_secs: (DateTime.utc_now() |> DateTime.to_unix()) - 3600,
    command: "test",
    summary: "test",
    features_profile: "test"
  }
  p = Path.join([w, ".storage", "receipts", "latest.json"])
  File.mkdir_p!(Path.dirname(p))
  File.write!(p, JSON.encode!(r))
  IO.puts(JSON.encode!(%{verdict: "PASS", receipt_hash: short_hash}))
  System.halt(0)
  """

  @fake_zero_tests """
  #!/usr/bin/env elixir
  w = Enum.at(System.argv(), 6)
  sha = case System.cmd("git",["rev-parse","HEAD"], cd: w) do
    {h,0}->String.trim(h)
    _->"h"
  end
  full_hash = "blake3:" <> (:crypto.strong_rand_bytes(32) |> Base.encode16(case: :lower))
  short_hash = String.slice(full_hash, 0, 18)
  r = %{
    receipt_id: "rcpt-test",
    git_sha: sha,
    working_tree_hash: full_hash,
    receipt_hash: full_hash,
    verdict: "PASS",
    tests_run: 0,
    tests_passed: 0,
    tests_failed: 0,
    stacks_checked: [],
    layers_checked: ["all"],
    ratchet_status: "PASS",
    timestamp_utc: DateTime.utc_now() |> DateTime.to_iso8601(),
    epoch_secs: DateTime.utc_now() |> DateTime.to_unix(),
    command: "test",
    summary: "test",
    features_profile: "test"
  }
  p = Path.join([w, ".storage", "receipts", "latest.json"])
  File.mkdir_p!(Path.dirname(p))
  File.write!(p, JSON.encode!(r))
  IO.puts(JSON.encode!(%{verdict: "PASS", receipt_hash: short_hash}))
  System.halt(0)
  """

  @fake_mismatched_hash """
  #!/usr/bin/env elixir
  defmodule M do
    def main(a) do
      w = Enum.at(a, 6)
      sha = case System.cmd("git",["rev-parse","HEAD"], cd: w) do
        {h,0}->String.trim(h)
        _->"h"
      end
      full_hash = "blake3:" <> (:crypto.strong_rand_bytes(32) |> Base.encode16(case: :lower))
      other_hash = "blake3:" <> (:crypto.strong_rand_bytes(32) |> Base.encode16(case: :lower))
      other_short = String.slice(other_hash, 0, 18)
      r = %{
        receipt_id: "rcpt-test",
        git_sha: sha,
        working_tree_hash: full_hash,
        receipt_hash: full_hash,
        verdict: "PASS",
        tests_run: 10,
        tests_passed: 10,
        tests_failed: 0,
        stacks_checked: ["rust"],
        layers_checked: ["all"],
        ratchet_status: "PASS",
        timestamp_utc: DateTime.utc_now() |> DateTime.to_iso8601(),
        epoch_secs: DateTime.utc_now() |> DateTime.to_unix(),
        command: "test",
        summary: "test",
        features_profile: "test"
      }
      p = Path.join([w, ".storage", "receipts", "latest.json"])
      File.mkdir_p!(Path.dirname(p))
      File.write!(p, JSON.encode!(r))
      IO.puts(JSON.encode!(%{verdict: "PASS", receipt_hash: other_short}))
      System.halt(0)
    end
  end
  M.main(System.argv())
  """

  @fake_noreceipt """
  #!/usr/bin/env elixir
  IO.puts(JSON.encode!(%{verdict: "PASS", receipt_hash: "blake3:abcdef123456"}))
  System.halt(0)
  """

  @fake_badjson """
  #!/usr/bin/env elixir
  IO.puts("not json")
  System.halt(0)
  """

  @fake_env_leak """
  #!/usr/bin/env elixir
  leaked = System.get_env("FAKE_API_KEY")
  if leaked do
    IO.puts("LEAKED: " <> leaked)
    System.halt(2)
  else
    w = Enum.at(System.argv(), 6)
    sha = case System.cmd("git",["rev-parse","HEAD"], cd: w) do
      {h,0}->String.trim(h)
      _->"h"
    end
    full_hash = "blake3:" <> (:crypto.strong_rand_bytes(32) |> Base.encode16(case: :lower))
    short_hash = String.slice(full_hash, 0, 18)
    r = %{
      receipt_id: "rcpt-test",
      git_sha: sha,
      working_tree_hash: full_hash,
      receipt_hash: full_hash,
      verdict: "PASS",
      tests_run: 10,
      tests_passed: 10,
      tests_failed: 0,
      stacks_checked: ["rust"],
      layers_checked: ["all"],
      ratchet_status: "PASS",
      timestamp_utc: DateTime.utc_now() |> DateTime.to_iso8601(),
      epoch_secs: DateTime.utc_now() |> DateTime.to_unix(),
      command: "test",
      summary: "test",
      features_profile: "test"
    }
    p = Path.join([w, ".storage", "receipts", "latest.json"])
    File.mkdir_p!(Path.dirname(p))
    File.write!(p, JSON.encode!(r))
    IO.puts(JSON.encode!(%{verdict: "PASS", receipt_hash: short_hash}))
    System.halt(0)
  end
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
      pass: @fake_pass,
      fail: @fake_fail,
      timeout: @fake_timeout,
      stale_git_sha: @fake_stale_git_sha,
      stale_epoch: @fake_stale_epoch,
      zero_tests: @fake_zero_tests,
      mismatched_hash: @fake_mismatched_hash,
      noreceipt: @fake_noreceipt,
      badjson: @fake_badjson,
      env_leak: @fake_env_leak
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
  test "PASS verdict with valid receipt", %{wt: w, pass: p} do
    ctx = %{
      "traceparent" =>
        "00-#{:crypto.strong_rand_bytes(16) |> Base.encode16(case: :lower)}-#{:crypto.strong_rand_bytes(8) |> Base.encode16(case: :lower)}-01"
    }

    assert {:ok,
            %{
              verdict: "PASS",
              receipt_hash: rh,
              working_tree_hash: wth,
              git_sha: gs,
              tests_run: tr
            }} =
             Hkit.run(w, [hkit_bin: p, timeout_ms: 10_000], ctx)

    # receipt_hash is the full blake3 hash from latest.json
    assert String.starts_with?(rh, "blake3:")
    assert String.starts_with?(wth, "blake3:")
    assert String.length(gs) == 40
    assert tr > 0
  end

  # SPEC-H62:AC-6 — deterministic gates + receipts
  test "FAIL verdict returns ok with verdict FAIL", %{wt: w, fail: f} do
    assert {:ok, %{verdict: "FAIL"}} = Hkit.run(w, [hkit_bin: f, timeout_ms: 5_000], %{})
  end

  # SPEC-H62:AC-5 — process-group kill on timeout
  test "timeout kills process group", %{wt: w, timeout: t} do
    assert {:error, :timeout} = Hkit.run(w, [hkit_bin: t, timeout_ms: 100], %{})
  end

  # SPEC-H62:AC-6 — stale receipt rejected (wrong git_sha)
  test "stale receipt rejected: wrong git_sha", %{wt: w, stale_git_sha: s} do
    assert {:error, {:stale_receipt, _}} = Hkit.run(w, [hkit_bin: s, timeout_ms: 10_000], %{})
  end

  # SPEC-H62:AC-6 — stale receipt rejected (old epoch_secs)
  test "stale receipt rejected: old epoch_secs", %{wt: w, stale_epoch: s} do
    assert {:error, {:stale_receipt, _}} = Hkit.run(w, [hkit_bin: s, timeout_ms: 10_000], %{})
  end

  # SPEC-H62:AC-6 — 0 tests executed with PASS = HARNESS_FAILED
  test "zero tests executed with PASS -> HARNESS_FAILED", %{wt: w, zero_tests: z} do
    assert {:error, {:zero_tests_executed, _}} =
             Hkit.run(w, [hkit_bin: z, timeout_ms: 10_000], %{})
  end

  # SPEC-H62:AC-6 — receipt_hash mismatch
  test "receipt_hash mismatch -> stale_receipt", %{wt: w, mismatched_hash: m} do
    assert {:error, {:stale_receipt, _}} = Hkit.run(w, [hkit_bin: m, timeout_ms: 10_000], %{})
  end

  # SPEC-H62:AC-5 — missing latest.json
  test "missing latest.json -> missing_receipt", %{wt: w, noreceipt: n} do
    assert {:error, {:missing_receipt, _}} = Hkit.run(w, [hkit_bin: n, timeout_ms: 5_000], %{})
  end

  # SPEC-H62:AC-6 — invalid JSON
  test "invalid JSON -> invalid_json", %{wt: w, badjson: b} do
    assert {:error, {:invalid_json, _}} = Hkit.run(w, [hkit_bin: b, timeout_ms: 5_000], %{})
  end

  # SECURITY: env allowlist - FAKE_API_KEY must not leak to child
  test "env allowlist blocks FAKE_API_KEY leak", %{wt: w, env_leak: e} do
    System.put_env("FAKE_API_KEY", "canary-secret-value")

    try do
      result = Hkit.run(w, [hkit_bin: e, timeout_ms: 5_000], %{})
      assert match?({:ok, %{verdict: "PASS"}}, result)
    after
      System.delete_env("FAKE_API_KEY")
    end
  end

  # Integration: real hkit verify on tmp git repo with minimal harness.yaml
  @tag :integration
  test "real hkit verify runs and returns verdict + git_sha binding", %{wt: w} do
    hkit = "~/.local/bin/hkit" |> Path.expand()

    if File.exists?(hkit) do
      File.write!(Path.join([w, "harness.yaml"]), """
      version: 1
      project_name: test
      verify_commands:
        elixir:
          - mix test
      """)

      System.cmd("git", ["add", "harness.yaml"], cd: w)
      System.cmd("git", ["commit", "-m", "add harness.yaml"], cd: w)

      result = Hkit.run(w, [hkit_bin: hkit, timeout_ms: 60_000], %{})

      # Should either succeed with verdict+git_sha or fail gracefully with HARNESS_FAILED
      # (not crash with invalid_json). Minimal repo may not have required manifests.
      case result do
        {:ok, %{verdict: verdict}} when verdict in ["PASS", "FAIL"] ->
          :ok

        {:error, {:dispatch_error, :HARNESS_FAILED, _}} ->
          :ok

        other ->
          flunk("Unexpected result: " <> inspect(other))
      end

      case result do
        {:ok, %{git_sha: gs}} ->
          head = System.cmd("git", ["rev-parse", "HEAD"], cd: w) |> elem(0) |> String.trim()
          assert gs == head

        _ ->
          :ok
      end
    else
      :ok
    end
  end
end
