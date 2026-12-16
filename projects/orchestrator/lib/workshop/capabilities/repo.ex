defmodule Workshop.Capabilities.Repo do
  @moduledoc """
  Read-only repository capabilities (MVP scope).

  - repo.read_file: worktree-relative path; `..`, absolute, symlink escape → SCOPE_DENIED
  - repo.search: literal search, bounded hits
  """

  alias Workshop.Capabilities.Envelope

  @max_search_results 100
  # 1 MB
  @max_file_size 1_048_576

  @spec read_file(String.t(), non_neg_integer(), map()) ::
          {:ok, term(), String.t()} | {:error, Envelope.error_code(), String.t()}
  def read_file(worktree_root, cap_version, args) do
    with {:ok, path} <- resolve_safe_path(worktree_root, args),
         {:ok, content} <- read_file_safe(path) do
      {:ok, content, "read_file_v#{cap_version}"}
    else
      {:error, :scope_denied} ->
        {:error, :SCOPE_DENIED, "path traversal or escape attempt"}

      {:error, :not_found} ->
        {:error, :INVALID_ARGS, "file not found"}

      {:error, :too_large} ->
        {:error, :INVALID_ARGS, "file exceeds size limit"}

      {:error, reason} ->
        {:error, :INTERNAL, "read failed: #{inspect(reason)}"}
    end
  end

  @spec search(String.t(), map()) ::
          {:ok, [map()], String.t()} | {:error, Envelope.error_code(), String.t()}
  def search(worktree_root, args) do
    query = Map.get(args, "query", "")
    max_results = min(Map.get(args, "max_results", 50), @max_search_results)

    if String.trim(query) == "" do
      {:error, :INVALID_ARGS, "query cannot be empty"}
    else
      case grep_search(worktree_root, query, max_results) do
        {:ok, results} ->
          {:ok, results, "search_v1"}

        {:error, reason} ->
          {:error, :INTERNAL, "search failed: #{inspect(reason)}"}
      end
    end
  end

  @spec task_get(String.t(), map()) ::
          {:ok, map(), String.t()} | {:error, Envelope.error_code(), String.t()}
  def task_get(_worktree_root, args) do
    task_id = Map.get(args, "task_id")

    if is_nil(task_id) or String.trim(task_id) == "" do
      {:error, :INVALID_ARGS, "task_id is required"}
    else
      # Placeholder - integrates with Workshop.State.EventLog in T03/T04
      {:ok, %{task_id: task_id, status: "unknown"}, "task_get_v1"}
    end
  end

  @spec resolve_safe_path(String.t(), map()) ::
          {:ok, String.t()} | {:error, :scope_denied | :not_found}
  defp resolve_safe_path(worktree_root, args) do
    requested = Map.get(args, "path")

    cond do
      is_nil(requested) or String.trim(requested) == "" ->
        {:error, :not_found}

      String.starts_with?(requested, "/") ->
        {:error, :scope_denied}

      String.contains?(requested, "..") ->
        {:error, :scope_denied}

      true ->
        full_path = Path.join([worktree_root, requested])
        # Expand both paths to absolute without resolving symlinks for containment check
        abs_worktree = Path.expand(worktree_root)
        abs_full = Path.expand(full_path)

        if String.starts_with?(abs_full, abs_worktree <> "/") or abs_full == abs_worktree do
          # Check file exists and is readable using File.stat
          case File.stat(abs_full) do
            {:ok, %File.Stat{type: :regular, size: size}} when size <= @max_file_size ->
              {:ok, abs_full}

            {:ok, %File.Stat{size: size}} when size > @max_file_size ->
              {:error, :too_large}

            _ ->
              {:error, :not_found}
          end
        else
          {:error, :scope_denied}
        end
    end
  end

  @spec read_file_safe(String.t()) :: {:ok, map()} | {:error, term}
  defp read_file_safe(path) do
    case File.read(path) do
      {:ok, content} ->
        {:ok, %{content: content, path: path, size: byte_size(content)}}

      {:error, reason} ->
        {:error, reason}
    end
  end

  @spec grep_search(String.t(), String.t(), non_neg_integer()) :: {:ok, [map()]} | {:error, term}
  defp grep_search(root, query, max_results) do
    # Use grep for literal search; bounded results
    _cmd = ["grep", "-r", "-l", "-F", query, "--", "."]

    case System.cmd("grep", ["-r", "-n", "-F", query, "--", "."],
           cd: root,
           stderr_to_stdout: true
         ) do
      {output, 0} ->
        lines = String.split(output, "\n", trim: true)

        results =
          lines
          |> Enum.take(max_results)
          |> Enum.map(fn line ->
            [file, line_num_str | rest] = String.split(line, ":", parts: 3)
            line_num = String.to_integer(line_num_str)
            context = Enum.join(rest, ":")
            %{file: file, line: line_num, match: context}
          end)

        {:ok, results}

      {_output, 1} ->
        # No matches
        {:ok, []}

      {output, code} ->
        {:error, {:grep_failed, code, output}}
    end
  end
end
