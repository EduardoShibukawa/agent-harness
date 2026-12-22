defmodule Cavaco.Context.Subagents do
  @moduledoc "Loads .agent/agents/*.md and .agents/agents/*.md (Claude/Antigravity style frontmatter)."

  @spec dirs(String.t()) :: [String.t()]
  def dirs(cwd) when is_binary(cwd) do
    base = Path.expand(cwd)

    [Path.join(base, ".agent/agents"), Path.join(base, ".agents/agents")]
    |> Enum.filter(&File.dir?/1)
  end

  @spec list(String.t()) :: [String.t()]
  def list(cwd) when is_binary(cwd) do
    cwd
    |> dirs()
    |> Enum.flat_map(fn dir ->
      dir
      |> File.ls!()
      |> Enum.filter(&String.ends_with?(&1, ".md"))
      |> Enum.map(&Path.join(dir, &1))
    end)
    |> Enum.sort()
  end

  @spec parse(String.t()) :: map()
  def parse(path) when is_binary(path) do
    body = File.read!(path)
    {front, rest} = split_frontmatter(body)

    fields = parse_frontmatter(front)

    %{
      "name" => Map.get(fields, "name", Path.basename(path, ".md")),
      "description" => Map.get(fields, "description", ""),
      "tools" => Map.get(fields, "tools"),
      "model" => Map.get(fields, "model"),
      "path" => path,
      "body" => rest
    }
  end

  @spec load(String.t()) :: [map()]
  def load(cwd) when is_binary(cwd) do
    cwd |> list() |> Enum.map(&parse/1)
  end

  defp split_frontmatter(body) do
    case String.split(body, "---", parts: 3) do
      ["", front, rest] -> {front, String.trim_leading(rest, "\n")}
      _ -> {"", body}
    end
  end

  defp parse_frontmatter(front) do
    front
    |> String.split("\n", trim: true)
    |> Enum.reduce(%{}, fn line, acc ->
      case String.split(line, ":", parts: 2) do
        [key, value] -> Map.put(acc, String.trim(key), String.trim(value))
        _ -> acc
      end
    end)
  end

  # aliases
  def all(cwd), do: load(cwd)
  def collect(cwd), do: load(cwd)
  def discover(cwd), do: list(cwd)
  def find(cwd), do: list(cwd)
  def walk(cwd), do: list(cwd)
end
