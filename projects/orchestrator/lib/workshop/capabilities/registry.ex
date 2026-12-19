defmodule Workshop.Capabilities.Registry do
  @moduledoc """
  Capability registry with a single public entry point: call/2.
  """

  alias Workshop.Capabilities.{Envelope, Repo, Receipt}
  alias Workshop.Harness.Hkit

  @type scope :: :read | :write | :exec
  @type capability :: %{
          name: String.t(),
          v: non_neg_integer(),
          scope: scope(),
          args_schema: map(),
          timeout_ms: non_neg_integer(),
          side_effects: boolean()
        }
  @type ctx :: %{
          worktree: String.t(),
          actor: String.t(),
          task_id: String.t(),
          event_log: atom() | pid()
        }

  @capabilities %{
    "shell.terminal" => %{
      name: "shell.terminal",
      v: 1,
      scope: :exec,
      args_schema: %{"command" => :string, "timeout_ms" => :integer},
      timeout_ms: 60_000,
      side_effects: true
    },
    "repo.write_file" => %{
      name: "repo.write_file",
      v: 1,
      scope: :write,
      args_schema: %{"path" => :string, "content" => :string},
      timeout_ms: 5_000,
      side_effects: true
    },
    "repo.read_file" => %{
      name: "repo.read_file",
      v: 1,
      scope: :read,
      args_schema: %{"path" => :string},
      timeout_ms: 5_000,
      side_effects: false
    },
    "repo.search" => %{
      name: "repo.search",
      v: 1,
      scope: :read,
      args_schema: %{"query" => :string, "max_results" => :integer},
      timeout_ms: 10_000,
      side_effects: false
    },
    "state.task_get" => %{
      name: "state.task_get",
      v: 1,
      scope: :read,
      args_schema: %{"task_id" => :string},
      timeout_ms: 5_000,
      side_effects: false
    },
    "harness.verify" => %{
      name: "harness.verify",
      v: 1,
      scope: :exec,
      args_schema: %{},
      timeout_ms: 120_000,
      side_effects: false
    },
    "harness.fast_check" => %{
      name: "harness.fast_check",
      v: 1,
      scope: :exec,
      args_schema: %{"files" => :list},
      timeout_ms: 60_000,
      side_effects: false
    }
  }

  def get(name, version) do
    case Map.get(@capabilities, name) do
      nil -> {:error, :CAP_UNKNOWN}
      cap when cap.v == version -> {:ok, cap}
      _ -> {:error, :CAP_VERSION}
    end
  end

  def validate_args(capability, args), do: Envelope.validate_args(args, capability.args_schema)

  @spec call(map(), ctx()) :: Envelope.response()
  def call(request, ctx) do
    case Envelope.decode_request(request) do
      {:ok, decoded} ->
        call_decoded(decoded, ctx)

      {:error, {:invalid_request, msg}} ->
        err(request["id"], request["cap"] || "", request["v"] || 0, :INVALID_ARGS, msg, ctx)
    end
  end

  defp call_decoded(request, ctx) do
    case get(request.cap, request.v) do
      {:ok, capability} ->
        case validate_args(capability, request.args) do
          :ok ->
            case dispatch(capability, request.args, ctx) do
              {:ok, result} ->
                case Receipt.maybe_store_artifact(result, ctx.worktree) do
                  {:ok, {stored, artifact_hash}} ->
                    Receipt.log_call(
                      ctx.event_log,
                      ctx.actor,
                      ctx.task_id,
                      capability.name,
                      capability.v,
                      request.args,
                      :ok,
                      artifact_hash || ""
                    )

                    Envelope.encode_ok(request.id, stored, artifact_hash || "")

                  {:error, e} ->
                    err(
                      request.id,
                      capability.name,
                      capability.v,
                      :INTERNAL,
                      "artifact storage failed: #{inspect(e)}",
                      ctx
                    )
                end

              {:error, {:dispatch_error, code, msg}} ->
                err(
                  request.id,
                  capability.name,
                  capability.v,
                  code,
                  msg,
                  ctx,
                  code in [:TIMEOUT, :HARNESS_FAILED]
                )
            end

          {:error, {:invalid_args, msg}} ->
            err(request.id, capability.name, capability.v, :INVALID_ARGS, msg, ctx)
        end

      {:error, :CAP_UNKNOWN} ->
        err(request.id, request.cap, request.v, :CAP_UNKNOWN, "unknown capability", ctx)

      {:error, :CAP_VERSION} ->
        err(
          request.id,
          request.cap,
          request.v,
          :CAP_VERSION,
          "capability version not supported",
          ctx
        )
    end
  end

  defp dispatch(capability, args, ctx) do
    case capability.name do
      "shell.terminal" ->
        wrap(Repo.terminal(ctx.worktree, capability.v, args))

      "repo.write_file" ->
        wrap(Repo.write_file(ctx.worktree, capability.v, args))

      "repo.read_file" ->
        wrap(Repo.read_file(ctx.worktree, capability.v, args))

      "repo.search" ->
        wrap(Repo.search(ctx.worktree, args))

      "state.task_get" ->
        wrap(Repo.task_get(ctx.worktree, args, ctx.event_log))

      "harness.verify" ->
        trace_ctx =
          %{}
          |> Map.put("traceparent", ctx["traceparent"] || System.get_env("TRACEPARENT"))
          |> Map.put("tracestate", ctx["tracestate"] || System.get_env("TRACESTATE"))

        wrap_verify(Hkit.run(ctx.worktree, [], trace_ctx))

      "harness.fast_check" ->
        # Pass full context including actor, task_id, event_log, and trace ids
        full_ctx =
          Map.put(ctx, "traceparent", ctx["traceparent"] || System.get_env("TRACEPARENT"))
          |> Map.put("tracestate", ctx["tracestate"] || System.get_env("TRACESTATE"))

        case Workshop.Harness.FastCheck.run(args["files"], full_ctx) do
          {:error, {:invalid_args, msg}} ->
            {:error, {:dispatch_error, :INVALID_ARGS, msg}}

          result ->
            wrap_fast_check(result)
        end

      _ ->
        {:error, {:dispatch_error, :CAP_UNKNOWN, "unknown capability"}}
    end
  end

  defp wrap({:ok, result, _}), do: {:ok, result}
  defp wrap({:error, code, msg}), do: {:error, {:dispatch_error, code, msg}}

  defp wrap_fast_check(result) do
    {:ok, result}
  end

  defp wrap_verify({:ok, result}), do: {:ok, result}

  defp wrap_verify({:error, :timeout}),
    do: {:error, {:dispatch_error, :TIMEOUT, "hkit verify timed out"}}

  defp wrap_verify({:error, {:non_zero_exit, code, out}}) do
    # Non-zero exit with parseable FAIL verdict = FAIL result (ok: true)
    case JSON.decode(out) do
      {:ok, %{"verdict" => "FAIL"}} ->
        {:ok,
         %{verdict: "FAIL", receipt_hash: "", working_tree_hash: "", git_sha: "", tests_run: 0}}

      _ ->
        {:error,
         {:dispatch_error, :HARNESS_FAILED,
          "hkit verify exited with #{code}: #{String.slice(out, 0, 500)}"}}
    end
  end

  defp wrap_verify({:error, {:invalid_json, msg}}),
    do: {:error, {:dispatch_error, :HARNESS_FAILED, "hkit verify invalid JSON: #{msg}"}}

  defp wrap_verify({:error, {:missing_receipt, msg}}),
    do: {:error, {:dispatch_error, :HARNESS_FAILED, "hkit verify missing receipt: #{msg}"}}

  defp wrap_verify({:error, {:stale_receipt, msg}}),
    do: {:error, {:dispatch_error, :HARNESS_FAILED, "hkit verify stale receipt: #{msg}"}}

  defp wrap_verify({:error, {:zero_tests_executed, msg}}),
    do: {:error, {:dispatch_error, :HARNESS_FAILED, "hkit verify #{msg}"}}

  defp err(id, cap_name, cap_version, code, msg, ctx, retryable \\ false) do
    task_id = Map.get(ctx, :task_id, "unknown")

    Receipt.log_call(
      ctx.event_log,
      ctx.actor,
      task_id,
      cap_name,
      cap_version,
      %{},
      {:error, msg},
      ""
    )

    Envelope.encode_error(id, code, msg, retryable, nil)
  end
end
