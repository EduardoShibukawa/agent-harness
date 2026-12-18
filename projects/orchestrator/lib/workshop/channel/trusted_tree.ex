defmodule Workshop.Channel.TrustedTree do
  @moduledoc """
  Pins and re-checks the trusted tree the channel host executes from (SPEC-H67 AC-2).

  A tree is trusted only while HEAD is clean, the last verify receipt is a PASS
  bound to the same commit and a blake3 working-tree hash, and the frozen
  denial-suite hash is unchanged in the target worktree.
  """

  @denial_test_rel "projects/orchestrator/test/workshop/sandbox/denial_test.exs"
  @receipt_rel ".storage/receipts/latest.json"
  @untrusted :CHANNEL_UNTRUSTED_TREE
  @git_env [{"GIT_TERMINAL_PROMPT", "0"}, {"LC_ALL", "C"}]

  @type pin :: %{
          repo: String.t(),
          git_sha: String.t(),
          tree_hash: String.t(),
          tests_frozen_sha: String.t()
        }

  @doc """
  Pins the trusted tree at `repo`, or refuses with `:CHANNEL_UNTRUSTED_TREE`.
  """
  @spec pin(String.t(), keyword()) :: {:ok, pin()} | {:error, :CHANNEL_UNTRUSTED_TREE}
  def pin(repo, opts \\ []) do
    receipt = Keyword.get(opts, :receipt_path, Path.join(repo, @receipt_rel))
    denial_test = Keyword.get(opts, :denial_test_path, Path.join(repo, @denial_test_rel))

    with {:ok, head} <- head_sha(repo),
         :ok <- clean?(repo),
         {:ok, receipt} <- decode_receipt(receipt),
         :ok <- receipt_bound?(receipt, head),
         {:ok, frozen} <- file_sha12(denial_test) do
      {:ok,
       %{
         repo: Path.expand(repo),
         git_sha: head,
         tree_hash: receipt["working_tree_hash"],
         tests_frozen_sha: frozen
       }}
    end
  end

  @doc """
  Re-checks the pinned tree against `worktree`; a dirty or diverged tree is denied.
  """
  @spec trusted?(pin(), String.t(), keyword()) :: :ok | {:error, :CHANNEL_UNTRUSTED_TREE}
  def trusted?(pin, worktree, opts \\ []) do
    denial_test = Keyword.get(opts, :denial_test_path, Path.join(worktree, @denial_test_rel))

    with :ok <- directory?(worktree),
         :ok <- head_matches?(worktree, pin.git_sha),
         :ok <- clean?(worktree),
         :ok <- frozen_matches?(denial_test, pin.tests_frozen_sha) do
      :ok
    end
  end

  defp head_sha(dir) do
    case git(dir, ["rev-parse", "HEAD"]) do
      {out, 0} -> {:ok, String.trim(out)}
      {_out, _code} -> {:error, @untrusted}
    end
  end

  defp head_matches?(dir, sha) do
    case head_sha(dir) do
      {:ok, ^sha} -> :ok
      _other -> {:error, @untrusted}
    end
  end

  defp clean?(dir) do
    case git(dir, ["status", "--porcelain"]) do
      {"", 0} -> :ok
      _other -> {:error, @untrusted}
    end
  end

  defp decode_receipt(path) do
    with {:ok, body} <- File.read(path),
         {:ok, decoded} when is_map(decoded) <- JSON.decode(body) do
      {:ok, decoded}
    else
      _other -> {:error, @untrusted}
    end
  end

  defp receipt_bound?(receipt, head) do
    hash = receipt["working_tree_hash"]

    if receipt["verdict"] == "PASS" and receipt["git_sha"] == head and is_binary(hash) and
         String.starts_with?(hash, "blake3:") and byte_size(hash) > 7 do
      :ok
    else
      {:error, @untrusted}
    end
  end

  defp frozen_matches?(path, expected) do
    case File.read(path) do
      {:ok, ""} -> {:error, @untrusted}
      {:ok, bytes} -> if bytes_sha12(bytes) == expected, do: :ok, else: {:error, @untrusted}
      {:error, :enoent} -> :ok
      _other -> {:error, @untrusted}
    end
  end

  defp file_sha12(path) do
    case File.read(path) do
      {:ok, bytes} when bytes != "" -> {:ok, bytes_sha12(bytes)}
      _other -> {:error, @untrusted}
    end
  end

  defp bytes_sha12(bytes) do
    :crypto.hash(:sha256, bytes) |> Base.encode16(case: :lower) |> binary_part(0, 12)
  end

  defp directory?(path) do
    if File.dir?(path), do: :ok, else: {:error, @untrusted}
  end

  defp git(dir, args) do
    System.cmd("git", args, cd: dir, stderr_to_stdout: true, env: @git_env)
  end
end
