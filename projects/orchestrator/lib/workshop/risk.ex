defmodule Workshop.Risk do
  @moduledoc "Deterministic risk classification (SPEC-H65)."

  @secret_paths [
    "secrets",
    "auth",
    "payments",
    "migrations",
    ".github/",
    "schemas/",
    "crates/hkit-core/",
    "harness.yaml",
    "docs/specs/",
    "docs/adr/",
    "VISION_AND_MVP.md",
    "AGENTS.md",
    "CONVENTIONS.md",
    "mise.toml"
  ]

  @spec classify([String.t()]) :: :critical | :high | :medium | :low
  def classify([]), do: :high

  def classify(paths) when is_list(paths) do
    cond do
      Enum.any?(paths, &contains_any?(&1, @secret_paths)) -> :critical
      Enum.any?(paths, &String.contains?(&1, "lib/workshop")) -> :high
      Enum.any?(paths, &(&1 == "mix.exs" or &1 == "mix.lock")) -> :high
      Enum.all?(paths, &(String.contains?(&1, "docs") or String.contains?(&1, "test"))) -> :low
      true -> :medium
    end
  end

  defp contains_any?(path, patterns) do
    Enum.any?(patterns, &String.contains?(path, &1))
  end
end
