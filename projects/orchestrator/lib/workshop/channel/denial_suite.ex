defmodule Workshop.Channel.DenialSuite do
  @moduledoc """
  Executes the frozen denial suite from the pinned trusted tree only (SPEC-H67 T06 / AC-10).

  `run/2` runs `mix test test/workshop/sandbox/denial_test.exs` in `ctx.pinned_repo` via
  MuonTrap (process-group kill) with a minimal allowlisted environment and the registry job's
  wall timeout. It returns `{:ok, receipt}` and never raises on a non-zero exit; a timeout is
  a FAIL receipt. PASS requires exit 0, the `9 tests, 0 failures` summary, and at least nine
  `branch=seatbelt` lines.
  """

  alias Workshop.Channel.TrustedTree

  @denial_test "test/workshop/sandbox/denial_test.exs"
  @allowlist ["PATH", "HOME", "USER", "LANG", "LC_ALL", "TMPDIR", "TERM"]
  @passing_summary "9 tests, 0 failures"
  @seatbelt_marker "branch=seatbelt"
  @required_seatbelt 9
  @default_timeout_ms 120_000

  @spec run(map(), map()) :: {:ok, map()}
  def run(_job, ctx) do
    repo = Map.fetch!(ctx, :pinned_repo)
    mix = Map.get(ctx, :mix_bin, "mix")
    timeout_ms = Map.get(ctx, :timeout_ms) || @default_timeout_ms

    {output, status} =
      MuonTrap.cmd("env", ["-i" | env_args(ctx)] ++ [mix, "test", @denial_test],
        cd: repo,
        timeout: timeout_ms,
        stderr_to_stdout: true
      )

    {:ok, receipt(repo, output, status)}
  end

  defp receipt(repo, output, status) do
    passed =
      status == 0 and String.contains?(output, @passing_summary) and
        branch_count(output) >= @required_seatbelt

    Map.merge(provenance(repo), %{
      "verdict" => if(passed, do: "PASS", else: "FAIL"),
      "tests_run" => tests_run(output),
      "seatbelt_branch" => branch_count(output)
    })
  end

  # Reuses T03's pin so the receipt carries the same git_sha/tree_hash the broker trusted.
  defp provenance(repo) do
    case TrustedTree.pin(repo) do
      {:ok, pin} -> %{"git_sha" => pin.git_sha, "tree_hash" => pin.tree_hash}
      _error -> %{}
    end
  end

  defp env_args(ctx) do
    allowed =
      for name <- @allowlist, value = System.get_env(name), value != nil, do: "#{name}=#{value}"

    traced =
      for {name, key} <- [{"TRACEPARENT", :traceparent}, {"TRACESTATE", :tracestate}],
          value = Map.get(ctx, key),
          value != nil,
          do: "#{name}=#{value}"

    allowed ++ traced
  end

  defp branch_count(output), do: length(String.split(output, @seatbelt_marker)) - 1

  defp tests_run(output) do
    case Regex.run(~r/(\d+) tests, \d+ failures/, output) do
      [_, count] -> String.to_integer(count)
      _none -> 0
    end
  end
end
