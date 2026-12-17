#!/usr/bin/env elixir
# Fake hkit for testing - outputs PASS JSON and creates receipt

defmodule FakeHkit do
  def main(args) do
    repo = parse_repo(args)

    # Create receipt directory
    File.mkdir_p!(Path.join([repo, ".storage", "receipts"]))

    # Generate fake receipt
    receipt_hash = ("blake3:" <> :crypto.strong_rand_bytes(32)) |> Base.encode16(case: :lower)

    working_tree_hash =
      ("blake3:" <> :crypto.strong_rand_bytes(32)) |> Base.encode16(case: :lower)

    git_sha =
      System.cmd("git", ["rev-parse", "HEAD"], cd: repo, stderr_to_stdout: true)
      |> elem(0)
      |> String.trim()

    timestamp = DateTime.utc_now() |> DateTime.to_iso8601()
    epoch = DateTime.utc_now() |> DateTime.to_unix()

    receipt = %{
      receipt_id: "test-#{epoch}",
      git_sha: git_sha,
      working_tree_hash: working_tree_hash,
      receipt_hash: receipt_hash,
      verdict: "PASS",
      tests_run: 5,
      tests_passed: 5,
      tests_failed: 0,
      stacks_checked: ["elixir"],
      layers_checked: ["all"],
      ratchet_status: "passed",
      timestamp_utc: timestamp,
      epoch_secs: epoch,
      command: "hkit verify --format json --diff --ratchet --layer all --repo #{repo}",
      summary: "All checks passed",
      features_profile: %{}
    }

    File.write!(Path.join([repo, ".storage", "receipts", "latest.json"]), JSON.encode!(receipt))

    # Output PASS JSON to stdout
    IO.puts(
      JSON.encode!(%{receipt_hash: String.replace(receipt_hash, "blake3:", ""), verdict: "PASS"})
    )
  end

  defp parse_repo(args) do
    Enum.reduce_while(args, ".", fn arg, acc ->
      cond do
        arg == "--repo" ->
          {:cont, {:next, acc}}

        String.starts_with?(arg, "--repo=") ->
          {:halt, String.split(arg, "=") |> List.last()}

        true ->
          case acc do
            {:next, _} -> {:halt, arg}
            _ -> {:cont, acc}
          end
      end
    end)
    |> (fn
          {:next, _} -> "."
          {:halt, repo} -> repo
          repo -> repo
        end).()
  end
end

FakeHkit.main(System.argv())
