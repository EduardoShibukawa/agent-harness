defmodule Cavaco.Memory do
  @moduledoc "Per-workdir notes file (simple memory)."

  @spec path(String.t()) :: String.t()
  def path(cwd) when is_binary(cwd), do: Path.join(cwd, ".agent/memory.md")

  @spec read(String.t()) :: String.t()
  def read(cwd) when is_binary(cwd) do
    p = path(cwd)
    if File.exists?(p), do: File.read!(p), else: ""
  end

  @spec append(String.t(), String.t()) :: :ok | {:error, term()}
  def append(cwd, note) when is_binary(cwd) and is_binary(note) do
    p = path(cwd)
    File.mkdir_p!(Path.dirname(p))
    File.write(p, read(cwd) <> "\n" <> note <> "\n", [:append])
  end

  @spec clear(String.t()) :: :ok
  def clear(cwd) when is_binary(cwd) do
    p = path(cwd)
    if File.exists?(p), do: File.rm!(p)
    :ok
  end
end
