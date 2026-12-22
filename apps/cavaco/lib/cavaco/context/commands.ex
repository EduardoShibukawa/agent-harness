defmodule Cavaco.Context.Commands do
  @moduledoc "Loads .agent/commands/*.md (slash command / prompt templates)."

  @spec dirs(String.t()) :: [String.t()]
  def dirs(cwd) when is_binary(cwd) do
    base = Path.expand(cwd)

    [Path.join(base, ".agent/commands"), Path.join(base, ".agents/commands")]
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

  @spec load(String.t()) :: [{String.t(), String.t()}]
  def load(cwd) when is_binary(cwd) do
    cwd |> list() |> Enum.map(fn p -> {p, File.read!(p)} end)
  end

  def all(cwd), do: load(cwd)
  def collect(cwd), do: load(cwd)
  def discover(cwd), do: list(cwd)
  def find(cwd), do: list(cwd)
  def walk(cwd), do: list(cwd)
  def contents(cwd), do: cwd |> load() |> Enum.map(fn {_p, c} -> c end)
end
