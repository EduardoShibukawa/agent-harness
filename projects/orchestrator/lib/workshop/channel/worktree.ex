defmodule Workshop.Channel.Worktree do
  @moduledoc """
  Lists and resolves the registered worktree a channel job may run in (SPEC-H67 AC-3).

  Resolution is fail-closed: unknown, ambiguous, out-of-root, unregistered or
  Bronze-resolving paths are denied with `:CHANNEL_WORKTREE_DENIED`.
  """

  @denied :CHANNEL_WORKTREE_DENIED
  @task_id_pattern ~r/^[A-Za-z0-9._-]{1,64}$/
  @git_env [{"GIT_TERMINAL_PROMPT", "0"}, {"LC_ALL", "C"}]
  @bronze_roots ["~/.claude/projects", "~/.gemini/antigravity-cli/brain", "~/.pi/agent/sessions"]

  @type worktree :: %{path: String.t(), branch: String.t(), bare: boolean()}

  @spec list(String.t()) :: {:ok, [worktree()]} | {:error, :CHANNEL_WORKTREE_DENIED}
  def list(repo) do
    case System.cmd("git", ["worktree", "list", "--porcelain"],
           cd: repo,
           stderr_to_stdout: true,
           env: @git_env
         ) do
      {out, 0} -> {:ok, parse(out)}
      {_out, _code} -> {:error, @denied}
    end
  end

  @spec resolve(String.t(), String.t(), keyword()) ::
          {:ok, %{path: String.t(), branch: String.t()}} | {:error, :CHANNEL_WORKTREE_DENIED}
  def resolve(repo, task_id, _opts \\ []) do
    with true <- Regex.match?(@task_id_pattern, task_id),
         {:ok, worktrees} <- list(repo) do
      case worktrees |> Enum.reject(& &1.bare) |> Enum.filter(&worktree_match?(&1, task_id)) do
        [%{path: path, branch: branch}] -> {:ok, %{path: path, branch: branch}}
        _other -> {:error, @denied}
      end
    else
      _other -> {:error, @denied}
    end
  end

  @spec resolve_safe(String.t(), String.t(), keyword()) ::
          {:ok, %{path: String.t(), branch: String.t()}} | {:error, :CHANNEL_WORKTREE_DENIED}
  def resolve_safe(repo, task_id, opts \\ []) do
    root = Keyword.get(opts, :worktree_root, Path.dirname(Path.expand(repo)))

    with {:ok, resolved} <- resolve(repo, task_id, opts),
         true <- safe_path?(resolved.path, root, Keyword.put(opts, :repo, repo)) do
      {:ok, resolved}
    else
      _other -> {:error, @denied}
    end
  end

  @doc """
  True only when `path` is inside `repo_worktree_root`, belongs to a worktree
  registered in `opts[:repo]` (when given) and does not resolve to a Bronze root.
  """
  @spec safe_path?(String.t(), String.t(), keyword()) :: boolean()
  def safe_path?(path, repo_worktree_root, opts \\ []) do
    root = real_expand(repo_worktree_root)
    real = real_expand(path)

    under?(real, root) and registered_path?(real, opts) and not bronze?(real, opts)
  end

  defp parse(out) do
    out |> String.split("\n\n", trim: true) |> Enum.map(&parse_block/1)
  end

  defp parse_block(block) do
    fields =
      block
      |> String.split("\n", trim: true)
      |> Enum.map(fn line ->
        case String.split(line, " ", parts: 2) do
          [key, value] -> {key, value}
          [key] -> {key, ""}
        end
      end)

    branch =
      Enum.find_value(fields, "", fn
        {"branch", value} -> String.replace_prefix(value, "refs/heads/", "")
        _other -> nil
      end)

    path = Enum.find_value(fields, fn {key, value} -> if key == "worktree", do: value end)

    %{
      path: Path.expand(path),
      branch: branch,
      bare: Enum.any?(fields, fn {key, _value} -> key == "bare" end)
    }
  end

  defp worktree_match?(worktree, task_id) do
    Path.basename(worktree.path) == task_id or worktree.branch == task_id or
      String.ends_with?(worktree.branch, "/" <> task_id)
  end

  defp registered_path?(real, opts) do
    case Keyword.get(opts, :repo) do
      nil ->
        true

      repo ->
        case list(repo) do
          {:ok, worktrees} -> Enum.any?(worktrees, &under?(real, real_expand(&1.path)))
          _other -> false
        end
    end
  end

  defp bronze?(real, opts) do
    roots = Keyword.get(opts, :bronze_roots, Enum.map(@bronze_roots, &Path.expand/1))
    Enum.any?(roots, &under?(real, real_expand(&1)))
  end

  defp under?(path, root) do
    path == root or String.starts_with?(path, String.trim_trailing(root, "/") <> "/")
  end

  defp real_expand(path) do
    expanded = Path.expand(path)

    if File.exists?(expanded) do
      follow_links(expanded, 0)
    else
      expanded
    end
  end

  defp follow_links(path, depth) when depth > 32, do: path

  defp follow_links(path, depth) do
    case File.read_link(path) do
      {:ok, target} ->
        target =
          if Path.type(target) == :absolute,
            do: target,
            else: Path.expand(target, Path.dirname(path))

        follow_links(target, depth + 1)

      {:error, _reason} ->
        parent = Path.dirname(path)

        if parent == path do
          path
        else
          Path.join(follow_links(parent, depth + 1), Path.basename(path))
        end
    end
  end
end
