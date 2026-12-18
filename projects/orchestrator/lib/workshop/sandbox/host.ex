defmodule Workshop.Sandbox.Host do
  @moduledoc """
  Host side of the code-mode sandbox.

  Validates script via `ScriptPolicy`, launches runner via RunnerClient with timeout,
  handles JSON-lines capability requests (read-scope only), returns compact result.
  """

  alias Workshop.Capabilities.{Envelope, Registry}
  alias Workshop.Sandbox.{RunnerClient, ScriptPolicy}

  @default_timeout_ms 30_000

  @type ctx :: %{
          worktree: String.t(),
          actor: String.t(),
          task_id: String.t(),
          event_log: atom() | pid(),
          traceparent: String.t() | nil,
          tracestate: String.t() | nil
        }

  @spec run_script(String.t(), ctx(), keyword()) ::
          {:ok, term()} | {:error, String.t()}
  def run_script(script_source, ctx, opts \\ []) do
    timeout_ms = Keyword.get(opts, :timeout_ms, @default_timeout_ms)
    on_spawn = Keyword.get(opts, :on_spawn)

    with :ok <- validate_script(script_source),
         {:ok, result} <-
           RunnerClient.run(script_source, ctx,
             sandbox_bin: Keyword.get(opts, :sandbox_bin),
             launcher: Keyword.get(opts, :launcher),
             timeout_ms: timeout_ms,
             traceparent: ctx.traceparent,
             tracestate: ctx.tracestate,
             on_spawn: on_spawn
           ) do
      # Unwrap envelope response: %{ok: true, result: actual_result}
      actual_result =
        if is_map(result) and result[:ok] == true and Map.has_key?(result, :result) do
          result[:result]
        else
          result
        end

      # Convert atom keys to string keys for test compatibility
      actual_result = Map.new(actual_result, fn {k, v} -> {Atom.to_string(k), v} end)
      {:ok, actual_result}
    else
      {:error, reason} -> {:error, reason}
    end
  end

  defp validate_script(source) do
    case ScriptPolicy.validate(source) do
      {:ok, _} -> :ok
      {:error, reason} -> {:error, "script validation failed: #{reason}"}
    end
  end

  @spec handle_request(map(), ctx()) :: {:ok, Envelope.response()} | {:error, String.t()}
  def handle_request(request, ctx) do
    case Envelope.decode_request(request) do
      {:ok, decoded} ->
        # Check scope - only :read capabilities allowed in code-mode
        case Registry.get(decoded.cap, decoded.v) do
          {:ok, capability} ->
            if capability.scope == :read do
              Registry.call(request, ctx)
            else
              {:ok,
               Envelope.encode_error(
                 decoded.id,
                 :SCOPE_DENIED,
                 "capability '#{decoded.cap}' scope '#{capability.scope}' not allowed in code-mode (read only)",
                 false,
                 nil
               )}
            end

          {:error, :CAP_UNKNOWN} ->
            {:ok,
             Envelope.encode_error(
               decoded.id,
               :CAP_UNKNOWN,
               "unknown capability",
               false,
               nil
             )}

          {:error, :CAP_VERSION} ->
            {:ok,
             Envelope.encode_error(
               decoded.id,
               :CAP_VERSION,
               "capability version not supported",
               false,
               nil
             )}
        end

      {:error, {:invalid_request, msg}} ->
        {:error, "invalid request: #{msg}"}
    end
  end
end
