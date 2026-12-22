defmodule Workshop.Inbox.Store do
  @moduledoc "Durable redacted append/read store for inbox."

  @spec append(String.t(), map()) :: :ok | {:error, term()}
  def append(path, entry) when is_binary(path) and is_map(entry) do
    entry =
      case redact(entry) do
        {:ok, r} -> r
        {:error, _} -> entry
      end

    File.mkdir_p!(Path.dirname(path))
    File.write(path, JSON.encode!(entry) <> "\n", [:append])
  end

  defp redact(entry) do
    try do
      Workshop.State.Redactor.redact(entry)
    rescue
      _ -> {:error, :redactor_unavailable}
    catch
      _, _ -> {:error, :redactor_unavailable}
    end
  end

  @spec read(String.t()) :: {:ok, [map()]} | {:error, term()}
  def read(path) when is_binary(path) do
    case File.read(path) do
      {:ok, body} -> {:ok, body |> String.split("\n", trim: true) |> Enum.map(&JSON.decode!/1)}
      {:error, :enoent} -> {:ok, []}
      {:error, reason} -> {:error, reason}
    end
  end

  @spec list(String.t(), String.t() | nil) :: {:ok, [map()], String.t() | nil}
  def list(path, cursor \\ nil) when is_binary(path) do
    with {:ok, items} <- read(path) do
      filtered =
        case cursor do
          nil -> items
          c -> Enum.drop_while(items, fn i -> i["id"] != c end) |> Enum.drop(1)
        end

      next_cursor =
        List.last(filtered)
        |> case do
          nil -> nil
          i -> i["id"]
        end

      {:ok, filtered, next_cursor}
    end
  end

  @spec find(String.t(), String.t()) :: {:ok, map()} | {:error, :not_found}
  def find(path, id) when is_binary(path) and is_binary(id) do
    with {:ok, items} <- read(path) do
      case Enum.find(items, &(&1["id"] == id)) do
        nil -> {:error, :not_found}
        item -> {:ok, item}
      end
    end
  end

  @spec update(String.t(), String.t(), map()) :: :ok | {:error, term()}
  def update(path, id, patch) when is_binary(path) and is_binary(id) and is_map(patch) do
    with {:ok, items} <- read(path) do
      updated = Enum.map(items, fn i -> if i["id"] == id, do: Map.merge(i, patch), else: i end)

      File.write(
        path,
        Enum.map_join(updated, "\n", &JSON.encode!/1) <> if(updated == [], do: "", else: "\n")
      )
    end
  end
end
