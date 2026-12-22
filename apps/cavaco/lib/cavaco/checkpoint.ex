defmodule Cavaco.Checkpoint do
  @moduledoc "Git worktree snapshot ref + diff summary."

  @spec snapshot(String.t()) :: {:ok, String.t()} | {:error, term()}
  def snapshot(cwd) when is_binary(cwd) do
    case System.cmd("git", ["-C", cwd, "rev-parse", "HEAD"], stderr_to_stdout: true) do
      {sha, 0} -> {:ok, String.trim(sha)}
      {err, code} -> {:error, {code, err}}
    end
  end

  @spec diff_summary(String.t()) :: {:ok, String.t()} | {:error, term()}
  def diff_summary(cwd) when is_binary(cwd) do
    case System.cmd("git", ["-C", cwd, "diff", "--stat"], stderr_to_stdout: true) do
      {out, 0} -> {:ok, out}
      {err, code} -> {:error, {code, err}}
    end
  end
end
