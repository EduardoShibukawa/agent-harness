defmodule Workshop.Capabilities.Envelope do
  @moduledoc """
  Capability call envelope (request/response) per round-4 Q8 decision.

  Request:  %{id: binary(), cap: binary(), v: non_neg_integer(), args: map(), idempotency_key: binary() | nil}
  Response: %{id: binary(), ok: true, result: term(), receipt: binary()} |
            %{id: binary(), ok: false, error: %{code: binary(), message: binary(), retryable: boolean(), hint: binary() | nil}}

  Error codes: CAP_UNKNOWN, CAP_VERSION, SCOPE_DENIED, INVALID_ARGS, TIMEOUT,
               HARNESS_FAILED, SANDBOX_DENIED, INTERNAL
  """

  @error_codes [
    :CAP_UNKNOWN,
    :CAP_VERSION,
    :SCOPE_DENIED,
    :INVALID_ARGS,
    :TIMEOUT,
    :HARNESS_FAILED,
    :SANDBOX_DENIED,
    :INTERNAL
  ]

  @type error_code ::
          :CAP_UNKNOWN
          | :CAP_VERSION
          | :SCOPE_DENIED
          | :INVALID_ARGS
          | :TIMEOUT
          | :HARNESS_FAILED
          | :SANDBOX_DENIED
          | :INTERNAL

  @type request :: %{
          id: String.t(),
          cap: String.t(),
          v: non_neg_integer(),
          args: map(),
          idempotency_key: String.t() | nil
        }

  @type response_ok :: %{
          id: String.t(),
          ok: true,
          result: term(),
          receipt: String.t()
        }

  @type response_error :: %{
          id: String.t(),
          ok: false,
          error: %{
            code: error_code(),
            message: String.t(),
            retryable: boolean(),
            hint: String.t() | nil
          }
        }

  @type response :: response_ok() | response_error()

  @spec valid_error_code?(atom()) :: boolean()
  def valid_error_code?(code), do: code in @error_codes

  @spec decode_request(map()) :: {:ok, request()} | {:error, {:invalid_request, String.t()}}
  def decode_request(%{"id" => id, "cap" => cap, "v" => v, "args" => args} = map)
      when is_binary(id) and is_binary(cap) and is_integer(v) and v >= 0 and is_map(args) do
    idempotency_key = Map.get(map, "idempotency_key")
    {:ok, %{id: id, cap: cap, v: v, args: args, idempotency_key: idempotency_key}}
  end

  def decode_request(_), do: {:error, {:invalid_request, "missing or invalid required fields"}}

  @spec encode_ok(String.t(), term(), String.t()) :: response_ok()
  def encode_ok(id, result, receipt) do
    %{
      id: id,
      ok: true,
      result: result,
      receipt: receipt
    }
  end

  @spec encode_error(String.t(), error_code(), String.t(), boolean(), String.t() | nil) ::
          response_error()
  def encode_error(id, code, message, retryable, hint \\ nil) do
    %{
      id: id,
      ok: false,
      error: %{
        code: Atom.to_string(code),
        message: message,
        retryable: retryable,
        hint: hint
      }
    }
  end

  @spec error_response(String.t(), error_code(), String.t(), boolean(), String.t() | nil) ::
          response_error()
  def error_response(id, code, message, retryable, hint \\ nil) do
    encode_error(id, code, message, retryable, hint)
  end

  @spec validate_args(map(), map()) :: :ok | {:error, {:invalid_args, String.t()}}
  def validate_args(args, schema) do
    # Reject unknown keys
    unknown_keys = Map.keys(args) -- Map.keys(schema)

    if unknown_keys != [] do
      {:error, {:invalid_args, "unknown keys: #{inspect(unknown_keys)}"}}
    else
      # Validate known keys against schema types
      validate_schema_keys(Map.keys(schema), args, schema)
    end
  end

  defp validate_schema_keys([], _args, _schema), do: :ok

  defp validate_schema_keys([key | rest], args, schema) do
    expected_type = Map.get(schema, key)
    actual_value = Map.get(args, key)

    case {expected_type, actual_value} do
      {:string, v} when is_binary(v) ->
        validate_schema_keys(rest, args, schema)

      {:integer, v} when is_integer(v) ->
        validate_schema_keys(rest, args, schema)

      {:boolean, v} when is_boolean(v) ->
        validate_schema_keys(rest, args, schema)

      {:map, v} when is_map(v) ->
        validate_schema_keys(rest, args, schema)

      {:list, v} when is_list(v) ->
        validate_schema_keys(rest, args, schema)

      # optional keys allowed to be missing
      {_expected, nil} ->
        validate_schema_keys(rest, args, schema)

      {expected, _actual} ->
        {:error, {:invalid_args, "key '#{key}' expected #{expected}"}}
    end
  end
end
