defmodule Cavaco.Catalog do
  @moduledoc "Read-only local JSON catalog index."

  @spec read(String.t()) :: {:ok, [map()]} | {:error, term()}
  def read(path) when is_binary(path) do
    case File.read(path) do
      {:ok, body} ->
        case JSON.decode(body) do
          {:ok, %{"entries" => entries}} when is_list(entries) -> {:ok, entries}
          {:ok, entries} when is_list(entries) -> {:ok, entries}
          {:error, reason} -> {:error, reason}
        end

      {:error, reason} ->
        {:error, reason}
    end
  end
end
