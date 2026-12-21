# Batteries: file tools for the agent. Loaded from extensions/*.exs.
# Remove this file to run with only the terminal tool (a0lite style).

Workshop.Extensions.register(:tool_defs, fn tools ->
  tools ++
    [
      %{
        "type" => "function",
        "function" => %{
          "name" => "write_file",
          "description" => "Write a file in the worktree",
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
end)
