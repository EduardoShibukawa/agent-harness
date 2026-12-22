defmodule Workshop.Intake.Queue do
  @moduledoc "Persist approved INTENTs; idempotent pickup."

  @spec enqueue(String.t(), map()) :: :ok | {:error, term()}
  def enqueue(path, intent) when is_binary(path) and is_map(intent) do
    intent =
      case redact(intent) do
        {:ok, r} -> r
        {:error, _} -> intent
      end

    items = read(path)

    if Enum.any?(items, &same_intent?(&1, intent)) do
      :ok
    else
      write(path, items ++ [intent])
    end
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

  @spec list(String.t()) :: [map()]
  def list(path) when is_binary(path), do: read(path)

  @spec next_approved(String.t()) :: {:ok, map()} | {:error, :empty}
  def next_approved(path) when is_binary(path) do
    case read(path)
         |> Enum.find(&(&1["status"] == "approved" and not Map.get(&1, "picked", false))) do
      nil -> {:error, :empty}
      intent -> {:ok, intent}
    end
  end

  @spec mark_picked(String.t(), String.t()) :: :ok | {:error, term()}
  def mark_picked(path, id) when is_binary(path) and is_binary(id) do
    items = read(path)

    updated =
      Enum.map(items, fn i -> if i["id"] == id, do: Map.put(i, "picked", true), else: i end)

    write(path, updated)
  end

  defp same_intent?(a, b), do: a["id"] != nil and a["id"] == b["id"]

  defp read(path) do
    case File.read(path) do
      {:ok, body} ->
        body |> String.split("\n", trim: true) |> Enum.map(&JSON.decode!/1)

      {:error, :enoent} ->
        []

      {:error, _} ->
        []
    end
  end

  defp write(path, items) do
    File.mkdir_p!(Path.dirname(path))
    content = items |> Enum.map(&JSON.encode!/1) |> Enum.join("\n")
    File.write(path, content <> if(content == "", do: "", else: "\n"))
  end
end
