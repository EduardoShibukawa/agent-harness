defmodule Cavaco.Protocol do
  @moduledoc """
  JSON-lines protocol helpers for the agent-first API (SPEC-H73 T05).

  Request shape:  `%{"id" => id, "method" => method, "params" => params}`
  Response shape: `%{"id" => id, "ok" => boolean, "result" => ... | "error" => code}`
  """

  @methods ~w(submit status inbox stream answer cancel)

  @spec methods() :: [String.t()]
  def methods, do: @methods

  @spec valid_method?(term()) :: boolean()
  def valid_method?(method) when is_binary(method), do: method in @methods
  def valid_method?(_), do: false

  @spec encode_request(term(), String.t(), map()) :: String.t()
  def encode_request(id, method, params \\ %{}) do
    JSON.encode!(%{"id" => id, "method" => method, "params" => params})
  end

  @spec decode_request(String.t()) :: {:ok, map()} | {:error, term()}
  def decode_request(line) when is_binary(line) do
    case JSON.decode(String.trim(line)) do
      {:ok, %{"id" => id, "method" => method} = req} ->
        params = Map.get(req, "params", %{})
        {:ok, %{"id" => id, "method" => method, "params" => params}}

      {:ok, _} ->
        {:error, :bad_request}

      {:error, reason} ->
        {:error, reason}
    end
  end

  @spec encode_response(term(), boolean(), term()) :: String.t()
  def encode_response(id, true, result) do
    JSON.encode!(%{"id" => id, "ok" => true, "result" => result})
  end

  def encode_response(id, false, error) do
    JSON.encode!(%{"id" => id, "ok" => false, "error" => error})
  end

  @spec decode_response(String.t()) :: {:ok, map()} | {:error, term()}
  def decode_response(line) when is_binary(line) do
    case JSON.decode(String.trim(line)) do
      {:ok, %{"id" => _id, "ok" => _ok} = resp} -> {:ok, resp}
      {:ok, _} -> {:error, :bad_response}
      {:error, reason} -> {:error, reason}
    end
  end
end
