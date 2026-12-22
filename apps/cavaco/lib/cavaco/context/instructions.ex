defmodule Cavaco.Context.Instructions do
  @moduledoc "Walks up from a directory collecting AGENTS.md files (scope precedence)."

  @spec walk(String.t()) :: [String.t()]
  def walk(cwd) when is_binary(cwd) do
    cwd
    |> Path.expand()
    |> walk_up([])
  end

  defp walk_up(dir, acc) do
    candidate = Path.join(dir, "AGENTS.md")

    acc =
      if File.exists?(candidate) do
        [candidate | acc]
      else
        acc
      end

    parent = Path.dirname(dir)

    if parent == dir do
      Enum.reverse(acc)
    else
      walk_up(parent, acc)
    end
  end

  @spec load(String.t()) :: [{String.t(), String.t()}]
  def load(cwd) when is_binary(cwd) do
    cwd
    |> walk()
    |> Enum.map(fn path -> {path, File.read!(path)} end)
  end

  @spec contents(String.t()) :: [String.t()]
  def contents(cwd), do: cwd |> load() |> Enum.map(fn {_p, c} -> c end)

  # aliases
  def all(cwd), do: load(cwd)
  def collect(cwd), do: load(cwd)
  def discover(cwd), do: walk(cwd)
  def find(cwd), do: walk(cwd)
  def list(cwd), do: walk(cwd)
end
