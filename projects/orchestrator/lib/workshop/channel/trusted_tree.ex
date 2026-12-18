defmodule Workshop.Channel.TrustedTree do
  @moduledoc "Pins and re-checks the trusted tree the channel host executes from (SPEC-H67 AC-2)."

  @denial_test_rel "projects/orchestrator/test/workshop/sandbox/denial_test.exs"
  @receipt_rel ".storage/receipts/latest.json"
  @untrusted :CHANNEL_UNTRUSTED_TREE
  @git_env [{"GIT_TERMINAL_PROMPT", "0"}, {"LC_ALL", "C"}]

  def pin(repo, opts \\ []) do
    denial = Keyword.get(opts, :denial_test_path, Path.join(repo, @denial_test_rel))
    receipt_path = Keyword.get(opts, :receipt_path, Path.join(repo, @receipt_rel))

    with {:ok, head} <- head_sha(repo),
         :ok <- clean?(repo),
         {:ok, body} <- File.read(receipt_path),
         {:ok, receipt} when is_map(receipt) <- JSON.decode(body),
         true <- receipt_ok?(receipt, head),
         {:ok, bytes} when bytes != "" <- File.read(denial) do
      {:ok,
       %{
         repo: Path.expand(repo),
         git_sha: head,
         tree_hash: receipt["working_tree_hash"],
         tests_frozen_sha: sha12(bytes)
       }}
    else
      _reason -> error()
    end
  end

  def trusted?(pin, worktree, opts \\ []) do
    denial = Keyword.get(opts, :denial_test_path, Path.join(worktree, @denial_test_rel))

    with true <- File.dir?(worktree),
         {:ok, head} <- head_sha(worktree),
         true <- head == pin.git_sha,
         :ok <- clean?(worktree),
         :ok <- frozen_matches?(denial, pin.tests_frozen_sha) do
      :ok
    else
      _reason -> error()
    end
  end

  defp head_sha(dir) do
    case git(dir, ["rev-parse", "HEAD"]) do
      {out, 0} -> {:ok, String.trim(out)}
      _other -> error()
    end
  end

  defp clean?(dir) do
    case git(dir, ["status", "--porcelain"]) do
      {"", 0} -> :ok
      _other -> error()
    end
  end

  defp receipt_ok?(receipt, head) do
    hash = receipt["working_tree_hash"]

    receipt["verdict"] == "PASS" and receipt["git_sha"] == head and is_binary(hash) and
      String.starts_with?(hash, "blake3:") and byte_size(hash) > 7
  end

  defp frozen_matches?(path, expected) do
    case File.read(path) do
      {:ok, bytes} -> if bytes != "" and sha12(bytes) == expected, do: :ok, else: error()
      {:error, :enoent} -> :ok
      _other -> error()
    end
  end

  defp sha12(bytes) do
    :crypto.hash(:sha256, bytes) |> Base.encode16(case: :lower) |> binary_part(0, 12)
  end

  defp error, do: {:error, @untrusted}
  defp git(dir, args), do: System.cmd("git", args, cd: dir, stderr_to_stdout: true, env: @git_env)
end
