defmodule Workshop.Channel.Broker do
  @moduledoc """
  Owner-run execution broker (SPEC-H67 T04): validate the request, consume the
  dispatch token, check the pinned tree, bound the open jobs, redact before
  persisting, run once, and replay accepted-but-unresulted work after a restart.
  """
  use GenServer
  alias Workshop.Channel.{Registry, Token, TrustedTree, Worktree}
  alias Workshop.State.{EventLog, Redactor}
  @queue_bound 5
  @msg_id_alphabet "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
  @default_executor {Workshop.Channel.DenialSuite, :run, 2}
  @spec start_link(keyword()) :: GenServer.on_start()
  def start_link(opts \\ []),
    do: GenServer.start_link(__MODULE__, opts, name: Keyword.get(opts, :name, __MODULE__))

  @spec submit(map(), String.t(), keyword()) :: {:ok, map()} | {:error, atom()}
  def submit(request, token, opts \\ []) do
    GenServer.call(
      Keyword.get(opts, :name, __MODULE__),
      {:submit, request, token, opts},
      Keyword.get(opts, :timeout, 180_000)
    )
  end

  @impl true
  def init(opts) do
    state = %{
      event_log: Keyword.get(opts, :event_log, EventLog),
      redactor: Keyword.get(opts, :redactor, Redactor),
      token_dir: Keyword.get(opts, :token_dir),
      repo: Keyword.get(opts, :repo),
      pin: pin(Keyword.get(opts, :repo)),
      worktrees_root: Keyword.get(opts, :worktrees_root),
      tree_check: Keyword.get(opts, :tree_check, :enforce),
      executor: executor(Keyword.get(opts, :executor)),
      open: MapSet.new(),
      results: %{},
      hashes: %{},
      by_idempotency: %{},
      waiters: %{}
    }

    {:ok, recover(state)}
  end

  @impl true
  def handle_call({:submit, request, token, opts}, from, state) do
    msg_id = mint_msg_id()

    with {:ok, job} <- validate(request),
         :ok <- consume_token(state, job, token, opts),
         {:ok, worktree} <- check_tree(state, job) do
      case idempotency(state, job) do
        {:duplicate, existing} -> reply_duplicate(state, existing, from)
        :ok -> enqueue(state, msg_id, job, worktree, request, from)
      end
    else
      {:deny, code, reason} ->
        deny(state, msg_id, reason)
        {:reply, {:error, code}, state}
    end
  end

  @impl true
  def handle_info({:job_done, msg_id, exec_result}, state) do
    if MapSet.member?(state.open, msg_id) do
      receipt = receipt(msg_id, Map.get(state.hashes, msg_id), exec_result)

      case append(msg_id, 1, "channel.result", receipt, state) do
        {:ok, _event} ->
          state = %{
            state
            | open: MapSet.delete(state.open, msg_id),
              hashes: Map.delete(state.hashes, msg_id),
              results: Map.put(state.results, msg_id, receipt)
          }

          {:noreply, reply_waiters(state, msg_id, {:ok, receipt})}

        {:error, _reason} ->
          {:noreply, reply_waiters(state, msg_id, {:error, :CHANNEL_REDACT_FAILED})}
      end
    else
      {:noreply, state}
    end
  end

  def handle_info(_message, state), do: {:noreply, state}
  # --- submit pipeline ---
  defp enqueue(state, msg_id, job, worktree, request, from) do
    cond do
      MapSet.size(state.open) >= @queue_bound ->
        deny(state, msg_id, "CHANNEL_FULL")
        {:reply, {:error, :CHANNEL_FULL}, state}

      true ->
        case redact(state, request, msg_id) do
          :redact_failed -> {:reply, {:error, :CHANNEL_REDACT_FAILED}, state}
          {:ok, redacted} -> persist_accepted(state, msg_id, job, worktree, redacted, from)
        end
    end
  end

  defp persist_accepted(state, msg_id, job, worktree, redacted, from) do
    case append(msg_id, 0, "channel.accepted", redacted, state) do
      {:ok, event} ->
        state = %{
          state
          | open: MapSet.put(state.open, msg_id),
            hashes: Map.put(state.hashes, msg_id, event.payload_hash),
            waiters: Map.put(state.waiters, msg_id, [from])
        }

        state = index_idempotency(state, job.idempotency_key, msg_id)
        run_async(state, msg_id, job, worktree)
        {:noreply, state}

      {:error, :redactor_unavailable} ->
        {:reply, {:error, :CHANNEL_REDACT_FAILED}, state}

      {:error, _reason} ->
        {:reply, {:error, :CHANNEL_INTERNAL}, state}
    end
  end

  defp validate(request) do
    case Registry.validate(request) do
      {:ok, job} ->
        case Registry.authorize(job.kind, job.role) do
          :ok -> {:ok, job}
          {:error, :CHANNEL_JOB_DENIED} -> {:deny, :CHANNEL_JOB_DENIED, "role not allowed"}
        end

      {:error, :CHANNEL_JOB_DENIED, reason} ->
        {:deny, :CHANNEL_JOB_DENIED, reason}
    end
  end

  defp consume_token(state, job, token, opts) do
    claims = %{task_id: job.task_id, role: to_string(job.role), kind: job.kind}
    token_opts = Keyword.merge([dir: state.token_dir], Keyword.drop(opts, [:name, :timeout]))

    case Token.consume(token, claims, token_opts) do
      :ok -> :ok
      {:error, code} -> {:deny, code, to_string(code)}
    end
  end

  defp check_tree(%{tree_check: :skip}, _job), do: {:ok, nil}

  defp check_tree(%{pin: {:ok, pin}, repo: repo, worktrees_root: root}, job) do
    with {:ok, %{path: path}} <- Worktree.resolve_safe(repo, job.task_id, worktree_root: root),
         :ok <- TrustedTree.trusted?(pin, path) do
      {:ok, path}
    else
      {:error, :CHANNEL_UNTRUSTED_TREE} -> {:deny, :CHANNEL_UNTRUSTED_TREE, "untrusted tree"}
      _other -> {:deny, :CHANNEL_WORKTREE_DENIED, "worktree not registered"}
    end
  end

  defp check_tree(_state, _job), do: {:deny, :CHANNEL_UNTRUSTED_TREE, "no trusted tree pin"}
  defp idempotency(_state, %{idempotency_key: nil}), do: :ok

  defp idempotency(state, job) do
    case Map.fetch(state.by_idempotency, job.idempotency_key) do
      {:ok, existing} -> {:duplicate, existing}
      :error -> :ok
    end
  end

  defp reply_duplicate(state, existing, from) do
    case Map.fetch(state.results, existing) do
      {:ok, receipt} ->
        {:reply, {:ok, receipt}, state}

      :error ->
        {:noreply, %{state | waiters: Map.update(state.waiters, existing, [from], &[from | &1])}}
    end
  end

  defp redact(state, request, msg_id) do
    try do
      case Redactor.redact(%{"request" => request, "msg_id" => msg_id}, state.redactor) do
        {:ok, redacted} -> {:ok, redacted}
        {:error, _reason} -> :redact_failed
      end
    catch
      :exit, _reason -> :redact_failed
    end
  end

  defp deny(state, msg_id, reason) do
    append(msg_id, 0, "channel.denied", %{"msg_id" => msg_id, "reason" => reason}, state)
  end

  defp append(msg_id, version, type, payload, state) do
    EventLog.append(
      "channel:" <> msg_id,
      version,
      type,
      payload,
      %{actor: "channel"},
      state.event_log
    )
  end

  # --- execution ---
  defp run_async(state, msg_id, job, worktree) do
    broker = self()
    executor = state.executor
    ctx = ctx(state, job, worktree, msg_id)
    spawn(fn -> send(broker, {:job_done, msg_id, execute(executor, job, ctx)}) end)
  end

  defp execute(nil, _job, _ctx), do: {:error, :executor_unavailable}

  defp execute(executor, job, ctx) do
    executor.(job, ctx)
  rescue
    error -> {:error, {:executor_raised, Exception.message(error)}}
  catch
    kind, reason -> {:error, {kind, reason}}
  end

  defp ctx(state, job, worktree, msg_id) do
    %{
      msg_id: msg_id,
      job_kind: job.kind,
      task_id: job.task_id,
      commit: job.commit,
      role: job.role,
      timeout_ms: job.job.timeout_ms,
      pinned_repo: state.repo,
      worktree: worktree
    }
  end

  defp executor(nil) do
    case Application.get_env(:workshop, :channel_executor, @default_executor) do
      fun when is_function(fun, 2) ->
        fun

      {module, function, 2} ->
        if Code.ensure_loaded?(module),
          do: fn job, ctx -> apply(module, function, [job, ctx]) end

      _other ->
        nil
    end
  end

  defp executor(fun) when is_function(fun, 2), do: fun

  defp receipt(msg_id, payload_hash, {:error, _reason}),
    do: receipt(msg_id, payload_hash, %{}, "error")

  defp receipt(msg_id, payload_hash, {:ok, result}),
    do: receipt(msg_id, payload_hash, result, "ok")

  defp receipt(msg_id, payload_hash, result, status) do
    %{
      "msg_id" => msg_id,
      "status" => status,
      "verdict" => Map.get(result, "verdict") || "FAIL",
      "tests_run" => Map.get(result, "tests_run") || 0,
      "git_sha" => Map.get(result, "git_sha"),
      "tree_hash" => Map.get(result, "tree_hash"),
      "payload_hash" => payload_hash
    }
  end

  defp reply_waiters(state, msg_id, reply) do
    for from <- Map.get(state.waiters, msg_id, []), do: GenServer.reply(from, reply)
    %{state | waiters: Map.delete(state.waiters, msg_id)}
  end

  defp index_idempotency(state, nil, _msg_id), do: state

  defp index_idempotency(state, key, msg_id) do
    %{state | by_idempotency: Map.put(state.by_idempotency, key, msg_id)}
  end

  # --- durability ---
  defp recover(state) do
    case EventLog.read_all(0, state.event_log) do
      {:ok, events} -> replay(state, events)
      {:error, _reason} -> state
    end
  end

  defp replay(state, events) do
    accepted =
      for event <- events, event.type == "channel.accepted", into: %{} do
        {event.payload["msg_id"], {event.payload["request"], event.payload_hash}}
      end

    results =
      for event <- events, event.type == "channel.result", into: %{} do
        {event.payload["msg_id"], event.payload}
      end

    state = %{state | results: results}

    Enum.reduce(accepted, state, fn {msg_id, {request, hash}}, acc ->
      if Map.has_key?(results, msg_id) do
        index_idempotency(acc, request["idempotency_key"], msg_id)
      else
        recover_one(acc, msg_id, request, hash)
      end
    end)
  end

  defp recover_one(state, msg_id, request, hash) do
    case validate(request) do
      {:ok, job} ->
        state = %{
          state
          | open: MapSet.put(state.open, msg_id),
            hashes: Map.put(state.hashes, msg_id, hash)
        }

        state = index_idempotency(state, job.idempotency_key, msg_id)
        run_async(state, msg_id, job, nil)
        state

      {:deny, _code, reason} ->
        append(msg_id, 1, "channel.result", receipt(msg_id, hash, {:error, reason}), state)
        state
    end
  end

  # --- helpers ---
  defp pin(nil), do: nil
  defp pin(repo), do: TrustedTree.pin(repo)

  defp mint_msg_id do
    for <<byte <- :crypto.strong_rand_bytes(26)>>, into: "" do
      <<:binary.at(@msg_id_alphabet, rem(byte, 32))>>
    end
  end
end
