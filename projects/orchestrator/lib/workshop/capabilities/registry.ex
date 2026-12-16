defmodule Workshop.Capabilities.Registry do
  alias Workshop.Capabilities.{Envelope, Repo, Receipt}

  @type scope :: :read | :write | :exec
  @type cap :: %{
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

  @caps %{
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
    }
  }

  def get(n, v) do
    case Map.get(@caps, n) do
      nil -> {:error, :CAP_UNKNOWN}
      c when c.v == v -> {:ok, c}
      _ -> {:error, :CAP_VERSION}
    end
  end

  def validate_args(c, a), do: Envelope.validate_args(a, c.args_schema)

  @spec call(map(), ctx()) :: Envelope.response()
  def call(r, ctx) do
    case Envelope.decode_request(r) do
      {:ok, q} ->
        call_dec(q, ctx)

      {:error, {:invalid_request, m}} ->
        err(r["id"], r["cap"] || "", r["v"] || 0, :INVALID_ARGS, m, ctx)
    end
  end

  defp call_dec(q, ctx) do
    case get(q.cap, q.v) do
      {:ok, c} ->
        case validate_args(c, q.args) do
          :ok ->
            case dispatch(c, q.args, ctx) do
              {:ok, res} ->
                case Receipt.maybe_store(res, ctx.worktree) do
                  {:ok, {s, h}} ->
                    Receipt.log(
                      ctx.event_log,
                      ctx.actor,
                      ctx.task_id,
                      c.name,
                      c.v,
                      q.args,
                      :ok,
                      h || ""
                    )

                    Envelope.encode_ok(q.id, s, h || "")

                  {:error, e} ->
                    err(q.id, c.name, c.v, :INTERNAL, "store: #{inspect(e)}", ctx)
                end

              {:error, {:dispatch_error, co, m}} ->
                err(q.id, c.name, c.v, co, m, ctx, co in [:TIMEOUT, :HARNESS_FAILED])
            end

          {:error, {:invalid_args, m}} ->
            err(q.id, c.name, c.v, :INVALID_ARGS, m, ctx)
        end

      {:error, :CAP_UNKNOWN} ->
        err(q.id, q.cap, q.v, :CAP_UNKNOWN, "unknown cap", ctx)

      {:error, :CAP_VERSION} ->
        err(q.id, q.cap, q.v, :CAP_VERSION, "bad version", ctx)
    end
  end

  defp dispatch(c, a, ctx) do
    case c.name do
      "repo.read_file" -> wrap(Repo.read_file(ctx.worktree, c.v, a))
      "repo.search" -> wrap(Repo.search(ctx.worktree, a))
      "state.task_get" -> wrap(Repo.task_get(ctx.worktree, a, ctx.event_log))
      _ -> {:error, {:dispatch_error, :CAP_UNKNOWN, "?"}}
    end
  end

  defp wrap({:ok, r, _}), do: {:ok, r}
  defp wrap({:error, c, m}), do: {:error, {:dispatch_error, c, m}}

  defp err(id, c, v, co, m, ctx, ret \\ false) do
    Receipt.log(ctx.event_log, "test", "t", c, v, %{}, {:error, m}, "")
    Envelope.encode_error(id, co, m, ret, nil)
  end
end
