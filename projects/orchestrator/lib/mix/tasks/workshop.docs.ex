defmodule Mix.Tasks.Workshop.Docs do
  @moduledoc """
  mix workshop.docs --files path1,path2 [--repo .] [--json] — docs role checks (SPEC-H65 §4).

  Reads the changed files and `docs/INDEX.md` from the repo, calls `Workshop.Verify.DocsCheck`
  and prints `{verdict, docs_only, findings}` as JSON. Exits 0 on PASS, 1 on FAIL, 2 on bad
  input. No network, no writes. Tucupi is consumed elsewhere via CLI/MCP only (AC-7).
  """
  use Mix.Task
  @requirements ["app.start"]
  @shortdoc "Check changed docs (frontmatter, INDEX, links, stale markers)"

  alias Workshop.Verify.DocsCheck

  @switches [files: :string, repo: :string, json: :boolean]
  @ignored_dirs ~w(deps _build node_modules .git .storage)

  @impl Mix.Task
  def run(args) do
    {opts, _rest, _invalid} = OptionParser.parse(args, strict: @switches)
    {exit_code, output} = evaluate(opts)
    IO.puts(output)
    if exit_code != 0, do: System.halt(exit_code)
  end

  # Returns `{exit_code, json}` without halting (0 PASS, 1 FAIL, 2 bad input), testable.
  @spec evaluate(keyword()) :: {0 | 1 | 2, String.t()}
  def evaluate(opts) do
    with {:ok, paths} <- files(Keyword.get(opts, :files)),
         repo = Keyword.get(opts, :repo, "."),
         {:ok, index} <- read(Path.join(repo, "docs/INDEX.md")),
         {:ok, changed} <- read_files(repo, paths) do
      case DocsCheck.check(changed, index, existing_paths(repo)) do
        {:ok, %{docs_only: docs_only}} ->
          {0, JSON.encode!(%{verdict: "PASS", docs_only: docs_only, findings: []})}

        {:error, findings} ->
          {1, JSON.encode!(%{verdict: "FAIL", docs_only: false, findings: findings})}
      end
    else
      {:error, message} -> {2, JSON.encode!(%{verdict: "ERROR", error: message})}
    end
  end

  defp files(nil), do: {:error, "missing --files path1,path2"}

  defp files(list) do
    case list |> String.split(",") |> Enum.map(&String.trim/1) |> Enum.reject(&(&1 == "")) do
      [] -> {:error, "--files must name at least one path"}
      paths -> {:ok, paths}
    end
  end

  defp read_files(repo, paths) do
    Enum.reduce_while(paths, [], fn path, acc ->
      case read(Path.join(repo, path)) do
        {:ok, content} -> {:cont, [%{path: path, content: content} | acc]}
        {:error, _message} = error -> {:halt, error}
      end
    end)
    |> case do
      {:error, _} = error -> error
      acc -> {:ok, Enum.reverse(acc)}
    end
  end

  defp read(path) do
    case File.read(path) do
      {:ok, body} -> {:ok, body}
      {:error, reason} -> {:error, "cannot read #{path}: #{inspect(reason)}"}
    end
  end

  defp existing_paths(repo) do
    repo
    |> Path.join("**")
    |> Path.wildcard(match_dot: false)
    |> Enum.map(&Path.relative_to(&1, repo))
    |> Enum.reject(fn path -> path |> Path.split() |> Enum.any?(&(&1 in @ignored_dirs)) end)
    |> MapSet.new()
  end
end
