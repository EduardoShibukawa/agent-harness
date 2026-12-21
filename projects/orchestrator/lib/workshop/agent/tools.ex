defmodule Workshop.Agent.Tools do
  @moduledoc """
  Tool definitions and execution for `Workshop.Agent`.

  Tools are described as OpenAI function-calling schemas. Built-in tools are
  listed here; extensions can append more via the `:tool_defs` hook. Execution
  is dispatched by name, so new tools only need to be added to `execute/3`.
  """

  alias Workshop.Capabilities.Registry, as: CapRegistry

  @doc "Return the list of tool schemas for the given context."
  @spec list(map()) :: [map()]
  def list(ctx) do
    base = builtin_tools()

    base =
      if ctx.event_log != nil do
        base ++
          [
            %{
              "type" => "function",
              "function" => %{
                "name" => "task_get",
                "description" => "Get task events",
                "parameters" => %{
                  "type" => "object",
                  "properties" => %{"task_id" => %{"type" => "string"}},
                  "required" => ["task_id"]
                }
              }
            }
          ]
      else
        base
      end

    Workshop.Extensions.run(:tool_defs, base)
  end

  @doc "Execute a tool by name."
  @spec execute(String.t(), map(), map()) :: {:ok, term()} | {:error, term()}
  def execute(name, args, ctx) do
    case name do
      "terminal" -> terminal(args, ctx)
      "write_file" -> write_file(args, ctx)
      "edit_file" -> edit_file(args, ctx)
      "read_file" -> read_file(args, ctx)
      "search" -> search(args, ctx)
      "task_get" -> task_get(args, ctx)
      "verify" -> verify(ctx)
      "fast_check" -> fast_check(args, ctx)
      _ -> {:error, "unknown tool: #{name}"}
    end
  end

  defp builtin_tools do
    [
      %{
        "type" => "function",
        "function" => %{
          "name" => "terminal",
          "description" =>
            "Run a shell command in the worktree. Use only to run tests, not to explore.",
          "parameters" => %{
            "type" => "object",
            "properties" => %{
              "command" => %{"type" => "string"},
              "timeout_ms" => %{"type" => "integer"}
            },
            "required" => ["command"]
          }
        }
      },
      %{
        "type" => "function",
        "function" => %{
          "name" => "write_file",
          "description" =>
            "Overwrite the entire file in the worktree. Use edit_file for small changes.",
          "parameters" => %{
            "type" => "object",
            "properties" => %{
              "path" => %{"type" => "string"},
              "content" => %{"type" => "string"}
            },
            "required" => ["path", "content"]
          }
        }
      },
      %{
        "type" => "function",
        "function" => %{
          "name" => "edit_file",
          "description" => "Replace one exact occurrence of old text with new text in a file.",
          "parameters" => %{
            "type" => "object",
            "properties" => %{
              "path" => %{"type" => "string"},
              "old" => %{"type" => "string"},
              "new" => %{"type" => "string"}
            },
            "required" => ["path", "old", "new"]
          }
        }
      },
      %{
        "type" => "function",
        "function" => %{
          "name" => "read_file",
          "description" => "Read a file in the worktree",
          "parameters" => %{
            "type" => "object",
            "properties" => %{"path" => %{"type" => "string"}},
            "required" => ["path"]
          }
        }
      },
      %{
        "type" => "function",
        "function" => %{
          "name" => "search",
          "description" => "Search text in the worktree",
          "parameters" => %{
            "type" => "object",
            "properties" => %{
              "query" => %{"type" => "string"},
              "max_results" => %{"type" => "integer"}
            },
            "required" => ["query"]
          }
        }
      }
    ]
  end

  defp terminal(args, ctx) do
    command = to_string(args["command"] || "")

    if destructive_command?(command) do
      {:error, "blocked destructive command; restore/fix files with write_file instead"}
    else
      CapRegistry.call(
        %{
          "id" => "agent",
          "cap" => "shell.terminal",
          "v" => 1,
          "args" => %{"command" => command, "timeout_ms" => args["timeout_ms"]}
        },
        ctx
      )
    end
  end

  defp write_file(args, ctx) do
    path = to_string(args["path"] || "")
    content = to_string(args["content"] || "")
    root = Path.expand(ctx.worktree)
    full = Path.expand(path, root)

    if not String.starts_with?(full, root <> "/") do
      {:error, "path escapes the worktree"}
    else
      case File.stat(full) do
        {:ok, %{size: size}} when size > 500 and byte_size(content) * 2 < size ->
          {:error, "write_file would truncate the file; use edit_file for small edits"}

        _ ->
          CapRegistry.call(
            %{
              "id" => "agent",
              "cap" => "repo.write_file",
              "v" => 1,
              "args" => %{"path" => path, "content" => content}
            },
            ctx
          )
      end
    end
  end

  defp edit_file(args, ctx) do
    path = to_string(args["path"] || "")
    old = to_string(args["old"] || "")
    new = to_string(args["new"] || "")
    root = Path.expand(ctx.worktree)
    full = Path.expand(path, root)

    cond do
      old == "" ->
        {:error, "old text is empty"}

      not String.starts_with?(full, root <> "/") ->
        {:error, "path escapes the worktree"}

      true ->
        case File.read(full) do
          {:ok, content} ->
            case count_occurrences(content, old) do
              1 ->
                case File.write(full, String.replace(content, old, new, global: false)) do
                  :ok -> {:ok, %{path: path, bytes: byte_size(new)}}
                  {:error, e} -> {:error, "write failed: #{inspect(e)}"}
                end

              0 ->
                {:error, "old text not found"}

              _ ->
                {:error, "old text appears more than once; add more context"}
            end

          {:error, e} ->
            {:error, "read failed: #{inspect(e)}"}
        end
    end
  end

  defp read_file(args, ctx) do
    CapRegistry.call(
      %{
        "id" => "agent",
        "cap" => "repo.read_file",
        "v" => 1,
        "args" => %{"path" => args["path"]}
      },
      ctx
    )
  end

  defp search(args, ctx) do
    CapRegistry.call(
      %{
        "id" => "agent",
        "cap" => "repo.search",
        "v" => 1,
        "args" => %{"query" => args["query"], "max_results" => args["max_results"] || 50}
      },
      ctx
    )
  end

  defp task_get(args, ctx) do
    CapRegistry.call(
      %{
        "id" => "agent",
        "cap" => "state.task_get",
        "v" => 1,
        "args" => %{"task_id" => args["task_id"]}
      },
      ctx
    )
  end

  defp verify(ctx) do
    CapRegistry.call(%{"id" => "agent", "cap" => "harness.verify", "v" => 1, "args" => %{}}, ctx)
  end

  defp fast_check(args, ctx) do
    CapRegistry.call(
      %{
        "id" => "agent",
        "cap" => "harness.fast_check",
        "v" => 1,
        "args" => %{"files" => args["files"]}
      },
      ctx
    )
  end

  defp destructive_command?(command) do
    lower = String.downcase(command)

    String.contains?(lower, "git") and
      Enum.any?([" restore", " checkout", " reset"], fn bad ->
        String.contains?(lower, bad)
      end)
  end

  defp count_occurrences(text, pattern) do
    text
    |> String.split(pattern, trim: true)
    |> length()
    |> Kernel.-(1)
  end
end
