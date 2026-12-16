defmodule Workshop.Capabilities.Envelope do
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
  @type response_ok :: %{id: String.t(), ok: true, result: term(), receipt: String.t()}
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

  def decode_request(%{"id" => id, "cap" => cap, "v" => v, "args" => args} = m)
      when is_binary(id) and is_binary(cap) and is_integer(v) and v >= 0 and is_map(args) do
    {:ok, %{id: id, cap: cap, v: v, args: args, idempotency_key: Map.get(m, "idempotency_key")}}
  end

  def decode_request(_), do: {:error, {:invalid_request, "invalid request"}}

  def encode_ok(id, result, receipt), do: %{id: id, ok: true, result: result, receipt: receipt}

  def encode_error(id, code, msg, retryable, hint \\ nil),
    do: %{
      id: id,
      ok: false,
      error: %{code: Atom.to_string(code), message: msg, retryable: retryable, hint: hint}
    }

  def validate_args(args, schema) do
    unknown = Map.keys(args) -- Map.keys(schema)

    if unknown != [],
      do: {:error, {:invalid_args, "unknown: #{inspect(unknown)}"}},
      else: validate_keys(Map.keys(schema), args, schema)
  end

  defp validate_keys([], _a, _s), do: :ok

  defp validate_keys([k | r], a, s) do
    case {Map.get(s, k), Map.get(a, k)} do
      {:string, v} when is_binary(v) -> validate_keys(r, a, s)
      {:integer, v} when is_integer(v) -> validate_keys(r, a, s)
      {:boolean, v} when is_boolean(v) -> validate_keys(r, a, s)
      {:map, v} when is_map(v) -> validate_keys(r, a, s)
      {:list, v} when is_list(v) -> validate_keys(r, a, s)
      {_, nil} -> validate_keys(r, a, s)
      {e, _} -> {:error, {:invalid_args, "key '#{k}' expected #{e}"}}
    end
  end
end
