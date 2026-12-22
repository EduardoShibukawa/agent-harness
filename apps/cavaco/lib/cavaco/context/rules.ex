defmodule Cavaco.Context.Rules do
  @moduledoc "Loads .agent/rules/*.md (and .agents/rules) with scope precedence."

  @spec dirs(String.t()) :: [String.t()]
  def dirs(cwd) when is_binary(cwd) do
    base = Path.expand(cwd)

    candidates = [
      Path.join(base, ".agent/rules"),
      Path.join(base, ".agents/rules")
    ]

    Enum.filter(candidates, &File.dir?/1)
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

  @spec load(String.t()) :: [{String.t(), String.t()}]
  def load(cwd) when is_binary(cwd) do
    cwd |> list() |> Enum.map(fn p -> {p, File.read!(p)} end)
  end

  # aliases
  def all(cwd), do: load(cwd)
  def collect(cwd), do: load(cwd)
  def discover(cwd), do: list(cwd)
  def find(cwd), do: list(cwd)
  def walk(cwd), do: list(cwd)
  def contents(cwd), do: cwd |> load() |> Enum.map(fn {_p, c} -> c end)
end
