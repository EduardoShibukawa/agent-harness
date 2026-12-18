defmodule Workshop.Channel.Worktree do
  @moduledoc "Lists and resolves the registered worktree a channel job may run in (SPEC-H67 AC-3)."

  @denied :CHANNEL_WORKTREE_DENIED
  @task_id_pattern ~r/^[A-Za-z0-9._-]{1,64}$/
  @git_env [{"GIT_TERMINAL_PROMPT", "0"}, {"LC_ALL", "C"}]
  @bronze_roots ["~/.claude/projects", "~/.gemini/antigravity-cli/brain", "~/.pi/agent/sessions"]

  def list(repo) do
    case git(repo, ["worktree", "list", "--porcelain"]) do
      {out, 0} -> {:ok, parse(out)}
      _other -> {:error, @denied}
    end
  end

  def resolve(repo, task_id, _opts \\ []) do
    with true <- Regex.match?(@task_id_pattern, task_id),
         {:ok, worktrees} <- list(repo),
         [%{path: path, branch: branch}] <- Enum.filter(worktrees, &worktree_match?(&1, task_id)) do
      {:ok, %{path: path, branch: branch}}
    else
      _other -> {:error, @denied}
    end
  end

  def resolve_safe(repo, task_id, opts \\ []) do
    root = Keyword.get(opts, :worktree_root, Path.dirname(Path.expand(repo)))

    with {:ok, resolved} <- resolve(repo, task_id, opts),
         true <- safe_path?(resolved.path, root, Keyword.put(opts, :repo, repo)) do
      {:ok, resolved}
    else
      _other -> {:error, @denied}
    end
  end

  def safe_path?(path, repo_worktree_root, opts \\ []) do
    root = real_expand(repo_worktree_root)
    real = real_expand(path)
    under?(real, root) and registered_path?(real, opts) and not bronze?(real, opts)
  end

  defp parse(out) do
    for block <- String.split(out, "\n\n", trim: true) do
      fields =
        for line <- String.split(block, "\n", trim: true), do: String.split(line, " ", parts: 2)

      branch =
        Enum.find_value(fields, "", fn
          ["branch", value] -> String.replace_prefix(value, "refs/heads/", "")
          _other -> nil
        end)

      path = Enum.find_value(fields, fn ["worktree", value] -> value end)
      %{path: Path.expand(path), branch: branch, bare: Enum.any?(fields, &(hd(&1) == "bare"))}
    end
  end

  defp worktree_match?(worktree, task_id) do
    not worktree.bare and
      (Path.basename(worktree.path) == task_id or worktree.branch == task_id or
         String.ends_with?(worktree.branch, "/" <> task_id))
  end

  defp registered_path?(real, opts) do
    with repo when is_binary(repo) <- opts[:repo],
         {:ok, worktrees} <- list(repo) do
      Enum.any?(worktrees, &under?(real, real_expand(&1.path)))
    else
      _other -> false
    end
  end

  defp bronze?(real, opts) do
    roots = Keyword.get(opts, :bronze_roots, Enum.map(@bronze_roots, &Path.expand/1))
    Enum.any?(roots, &under?(real, real_expand(&1)))
  end

  defp under?(path, root) do
    path == root or String.starts_with?(path, String.trim_trailing(root, "/") <> "/")
  end

  # `pwd -P` resolves every symlink segment; a missing path keeps its expansion.
  defp real_expand(path) do
    expanded = Path.expand(path)

    if File.exists?(expanded) do
      case System.cmd("/bin/pwd", ["-P"], cd: expanded, stderr_to_stdout: true) do
        {real, 0} -> String.trim(real)
        _other -> expanded
      end
    else
      expanded
    end
  end

  defp git(repo, args),
    do: System.cmd("git", args, cd: repo, stderr_to_stdout: true, env: @git_env)
end
