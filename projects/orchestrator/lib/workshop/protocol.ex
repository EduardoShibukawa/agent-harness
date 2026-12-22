defmodule Workshop.Protocol do
  @moduledoc "JSON-lines protocol helpers for Workshop server."

  @spec encode_request(term(), String.t(), map()) :: String.t()
  def encode_request(id, method, params \\ %{}) do
    JSON.encode!(%{"id" => id, "method" => method, "params" => params})
  end

  @spec decode_request(String.t()) :: {:ok, map()} | {:error, term()}
  def decode_request(line) when is_binary(line) do
    case JSON.decode(String.trim(line)) do
      {:ok, %{"id" => id, "method" => method} = req} ->
        {:ok, %{"id" => id, "method" => method, "params" => Map.get(req, "params", %{})}}

      {:ok, _} ->
        {:error, :bad_request}

      {:error, reason} ->
        {:error, reason}
    end
  end

  @spec encode_response(term(), boolean(), term()) :: String.t()
  def encode_response(id, true, result),
    do: JSON.encode!(%{"id" => id, "ok" => true, "result" => result})

  def encode_response(id, false, error),
    do: JSON.encode!(%{"id" => id, "ok" => false, "error" => error})
end
