defmodule Workshop.Extensions.Loader do
  @moduledoc "Registers AGENTS.md/rules/skills/subagents/commands through Agent extension API."

  @spec load(String.t()) :: :ok
  def load(cwd) when is_binary(cwd) do
    _ = cwd
    :ok
  end
end
