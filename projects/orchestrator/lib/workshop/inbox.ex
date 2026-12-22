defmodule Workshop.Inbox do
  @moduledoc "Async decision inbox."

  @spec open(map()) :: map()
  def open(params) when is_map(params) do
    %{
      id: Map.get(params, "id", Map.get(params, :id)) || unique_id(),
      question: Map.get(params, "question", Map.get(params, :question)),
      options: Map.get(params, "options", Map.get(params, :options, [])),
      trace_id: Map.get(params, "trace_id", Map.get(params, :trace_id)),
      owner: Map.get(params, "owner", Map.get(params, :owner)),
      status: :open,
      answer: nil,
      expires_at: Map.get(params, "expires_at", Map.get(params, :expires_at))
    }
  end

  @spec answer(map(), term(), String.t()) :: {:ok, map()} | {:error, term()}
  def answer(%{status: :open, expires_at: exp, owner: req_owner} = req, choice, owner)
      when is_binary(owner) do
    if req_owner != nil and req_owner != owner do
      {:error, :unauthorized}
    else
      if expired?(exp) do
        {:error, :expired}
      else
        {:ok, %{req | status: :answered, answer: %{choice: choice, owner: owner}}}
      end
    end
  end

  def answer(%{status: :answered}, _choice, _owner), do: {:error, :already_answered}
  def answer(%{status: :cancelled}, _choice, _owner), do: {:error, :cancelled}
  def answer(%{status: :expired}, _choice, _owner), do: {:error, :expired}
  def answer(_, _, _), do: {:error, :unknown}

  @spec cancel(map(), String.t() | nil) :: {:ok, map()} | {:error, term()}
  def cancel(%{owner: req_owner} = req, actor \\ nil) do
    if req_owner != nil and actor != nil and req_owner != actor do
      {:error, :unauthorized}
    else
      {:ok, %{req | status: :cancelled}}
    end
  end

  @spec expire(map(), String.t() | nil) :: {:ok, map()} | {:error, term()}
  def expire(%{owner: req_owner} = req, actor \\ nil) do
    if req_owner != nil and actor != nil and req_owner != actor do
      {:error, :unauthorized}
    else
      {:ok, %{req | status: :expired}}
    end
  end

  defp expired?(nil), do: false

  defp expired?(exp) when is_binary(exp) do
    case DateTime.from_iso8601(exp) do
      {:ok, dt, _} -> DateTime.compare(DateTime.utc_now(), dt) == :gt
      _ -> false
    end
  end

  defp expired?(_), do: false

  defp unique_id do
    8 |> :crypto.strong_rand_bytes() |> Base.encode16(case: :lower)
  end
end
