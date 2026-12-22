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
      Enum.any?(paths, &secret_path?/1) -> :critical
      Enum.any?(paths, &String.contains?(&1, "lib/workshop")) -> :high
      Enum.any?(paths, &(&1 == "mix.exs" or &1 == "mix.lock")) -> :high
      Enum.all?(paths, &low_risk_path?/1) -> :low
      true -> :medium
    end
  end

  defp secret_path?(path) do
    # SPEC-H79: docs/apps/*/specs/** is critical
    if String.match?(path, ~r{docs/apps/[^/]+/specs(/|$)}) do
      true
    else
      contains_any?(path, @secret_paths)
    end
  end

  defp low_risk_path?(path) do
    # SPEC-H79: docs/apps/*/tasks/** is low-risk
    String.match?(path, ~r{docs/apps/[^/]+/tasks(/|$)}) or
      String.starts_with?(path, "docs/reports/") or
      String.starts_with?(path, "docs/best-practices/") or
      String.starts_with?(path, "docs/tasks/") or
      path == "docs/INDEX.md" or
      String.ends_with?(path, "README.md") or
      (String.contains?(path, "docs") or String.contains?(path, "test"))
  end

  defp contains_any?(path, patterns) do
    Enum.any?(patterns, &String.contains?(path, &1))
  end
end
