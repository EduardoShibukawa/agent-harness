defmodule Workshop.Capabilities.Repo do
  @moduledoc """
  Read-only repository capabilities.
  Symlinks are rejected entirely (MVP scope).
  """

  @max_search_hits 100
  @max_file_bytes 1_048_576

  def read_file(worktree, version, args) do
    with {:ok, path} <- safe_path(worktree, args),
         {:ok, content} <- read_regular_file(path) do
      {:ok, content, "read_file_v#{version}"}
    else
      {:error, :scope_denied} -> {:error, :SCOPE_DENIED, "path escapes the worktree"}
      {:error, :not_found} -> {:error, :INVALID_ARGS, "file not found"}
      {:error, :too_large} -> {:error, :INVALID_ARGS, "file larger than 1 MiB"}
      {:error, e} -> {:error, :INTERNAL, inspect(e)}
    end
  end

  def write_file(worktree, version, args) do
    requested = Map.get(args, "path")
    content = Map.get(args, "content", "")

    cond do
      is_nil(requested) or requested == "" ->
        {:error, :INVALID_ARGS, "path is required"}

      not is_binary(content) ->
        {:error, :INVALID_ARGS, "content must be a string"}

      String.starts_with?(requested, "/") ->
        {:error, :SCOPE_DENIED, "path escapes the worktree"}

      String.contains?(requested, "..") ->
        {:error, :SCOPE_DENIED, "path escapes the worktree"}

      true ->
        full_path = Path.join([worktree, requested])
        components = Path.split(requested)

        case Enum.reduce_while(components, worktree, fn comp, acc ->
               path_so_far = Path.join([acc, comp])

               case File.lstat(path_so_far) do
                 {:ok, %File.Stat{type: :symlink}} ->
                   {:halt, :symlink}

                 _ ->
                   {:cont, path_so_far}
               end
             end) do
          :symlink ->
            {:error, :SCOPE_DENIED, "path escapes the worktree"}

          _ ->
            File.mkdir_p!(Path.dirname(full_path))

            case File.write(full_path, content) do
              :ok ->
                {:ok, %{path: requested, bytes: byte_size(content)}, "write_file_v#{version}"}

              {:error, reason} ->
                {:error, :INTERNAL, inspect(reason)}
            end
        end
    end
  end

  def terminal(worktree, version, args) do
    command = Map.get(args, "command", "")
    timeout = Map.get(args, "timeout_ms") || 30_000

    if String.trim(command) == "" do
      {:error, :INVALID_ARGS, "command is required"}
    else
      task =
        Task.async(fn ->
          System.cmd("sh", ["-c", command], cd: worktree, stderr_to_stdout: true)
        end)

      case Task.yield(task, timeout) do
        {:ok, {output, 0}} ->
          {:ok, %{output: String.slice(output, 0, 8_000), exit_code: 0}, "terminal_v#{version}"}

        {:ok, {output, code}} ->
          {:ok, %{output: String.slice(output, 0, 8_000), exit_code: code},
           "terminal_v#{version}"}

        nil ->
          Task.shutdown(task, :brutal_kill)
          {:error, :TIMEOUT, "command timed out after #{timeout}ms"}
      end
    end
  end

  def search(worktree, args) do
    query = Map.get(args, "query", "")
    max_results = min(Map.get(args, "max_results", 50), @max_search_hits)

    if String.trim(query) == "" do
      {:error, :INVALID_ARGS, "query is empty"}
    else
      grep(worktree, query, max_results)
    end
  end

  def task_get(_worktree, args, log) do
    task_id = Map.get(args, "task_id")

    if is_nil(task_id) or task_id == "" do
      {:error, :INVALID_ARGS, "task_id is required"}
    else
      case Workshop.State.EventLog.read_stream(task_id, log) do
        {:ok, events} ->
          if events == [] do
            {:error, :INVALID_ARGS, "unknown task"}
          else
            {:ok, %{task_id: task_id, events: length(events), last_type: List.last(events).type},
             "task_get_v1"}
          end

        _ ->
          {:error, :INVALID_ARGS, "unknown task"}
      end
    end
  end

  defp safe_path(worktree, args) do
    requested = Map.get(args, "path")

    cond do
      is_nil(requested) or requested == "" ->
        {:error, :not_found}

      String.starts_with?(requested, "/") ->
        {:error, :scope_denied}

      String.contains?(requested, "..") ->
        {:error, :scope_denied}

      true ->
        # Walk every component from worktree root, reject any symlink
        full_path = Path.join([worktree, requested])
        components = Path.split(requested)

        # Use reduce_while to accumulate path and check for symlinks
        case Enum.reduce_while(components, worktree, fn comp, acc ->
               path_so_far = Path.join([acc, comp])

               case File.lstat(path_so_far) do
                 {:ok, %File.Stat{type: :symlink}} ->
                   {:halt, :symlink}

                 _ ->
                   {:cont, path_so_far}
               end
             end) do
          :symlink ->
            {:error, :scope_denied}

          _ ->
            # All components are not symlinks, check the final path
            case File.stat(full_path) do
              {:ok, %File.Stat{type: :regular, size: size}} when size <= @max_file_bytes ->
                {:ok, full_path}

              {:ok, %File.Stat{size: size}} when size > @max_file_bytes ->
                {:error, :too_large}

              _ ->
                {:error, :not_found}
            end
        end
    end
  end

  defp read_regular_file(path) do
    case File.read(path) do
      {:ok, content} ->
        {:ok, %{content: content, path: path, size: byte_size(content)}}

      e ->
        e
    end
  end

  defp grep(worktree, query, max_results) do
    case System.cmd("grep", ["-r", "-n", "-I", "-F", "-e", query, "--", "."],
           cd: worktree,
           stderr_to_stdout: true
         ) do
      {output, 0} ->
        {:ok,
         output
         |> String.split("\n", trim: true)
         |> Enum.take(max_results)
         |> Enum.map(fn line ->
           [file, line_num_str | rest] = String.split(line, ":", parts: 3)

           %{
             file: file,
             line: String.to_integer(line_num_str),
             match: String.slice(Enum.join(rest, ":"), 0, 200)
           }
         end), "search_v1"}

      {_, 1} ->
        {:ok, [], "search_v1"}

      {output, code} ->
        {:error, {:grep_failed, code, output}}
    end
  end
end
