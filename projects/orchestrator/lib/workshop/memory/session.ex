defmodule Workshop.Memory.Session do
  @moduledoc "Session memory lifecycle and compact preservation."

  alias Workshop.Memory

  @required_types ["contract", "decision", "task"]

  @spec capture(String.t(), map(), module()) :: :ok | {:error, term()}
  def capture(id, attrs, backend \\ Memory.Storage.FileBackend) do
    attrs = Map.put_new(attrs, :type, "session")
    Memory.store(:session, id, attrs, backend)
  end

  @spec list(module()) :: {:ok, [String.t()]} | {:error, term()}
  def list(backend \\ Memory.Storage.FileBackend) do
    Memory.list(:session, backend)
  end

  @spec required?(map()) :: boolean()
  def required?(%{type: t}) when is_binary(t), do: t in @required_types
  def required?(%{"type" => t}) when is_binary(t), do: t in @required_types
  def required?(_), do: false

  @spec compact_preserve([map()]) :: [map()]
  def compact_preserve(memories) when is_list(memories) do
    Enum.filter(memories, &required?/1)
  end

  @spec clear(String.t(), module()) :: :ok
  def clear(id, backend \\ Memory.Storage.FileBackend) do
    _ = backend

    case Memory.list(:session, backend) do
      {:ok, ids} ->
        Enum.each(ids, fn i ->
          if i == id, do: File.rm(Path.join([backend.root(:session), i <> ".md"]))
        end)

        :ok

      _ ->
        :ok
    end
  end
end

EOF
