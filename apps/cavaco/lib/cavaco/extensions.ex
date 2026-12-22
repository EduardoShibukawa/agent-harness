defmodule Cavaco.Extensions do
  @moduledoc """
  In-memory extension bus keyed by a caller-provided scope (usually a module).
  Handlers are stored in the process dictionary for the duration of the scope.
  """

  @type event :: term()
  @type result :: {:ok, term()} | {:rewrite, term()} | {:halt, term()}

  defp key(scope, event), do: {__MODULE__, scope, event}

  @doc "Register a handler for an event. Returns {:ok, scope}."
  @spec register(term(), event(), keyword()) :: {:ok, term()}
  def register(scope, event, opts) do
    id = opts[:id]
    priority = Keyword.get(opts, :priority, 0)
    handler_fn = Keyword.get(opts, :call)

    unless is_function(handler_fn, 1) do
      raise ArgumentError, "Handler `call` must be a function of 1 argument"
    end

    unless is_binary(id) or is_atom(id) do
      raise ArgumentError, "Handler `id` must be a binary or atom"
    end

    existing = Process.get(key(scope, event), [])

    if Enum.any?(existing, fn
         {^id, _, _} -> true
         _ -> false
       end) do
      raise ArgumentError,
            "Handler id #{inspect(id)} already registered for event #{inspect(event)}"
    end

    new_handlers = existing ++ [{id, handler_fn, priority}]
    Process.put(key(scope, event), new_handlers)
    {:ok, scope}
  end

  @doc "Register handlers for multiple events."
  @spec register_many(term(), map()) :: {:ok, term()}
  def register_many(scope, events) do
    Enum.reduce(events, scope, fn {event, kwargs}, acc ->
      {:ok, _} = register(acc, event, kwargs)
      acc
    end)

    {:ok, scope}
  end

  @doc "Retrieve handlers for an event, sorted by priority (desc) then registration order."
  @spec handlers_for(term(), event()) :: [term()]
  def handlers_for(scope, event) do
    handlers = Process.get(key(scope, event), [])

    handlers
    |> Enum.group_by(fn {_id, _fn, prio} -> prio end)
    |> Enum.sort_by(fn {prio, _} -> prio end, :asc)
    |> Enum.flat_map(fn {_prio, group} -> group end)
  end

  @doc "Run all registered handlers for an event."
  @spec run(term(), event(), term()) :: result()
  def run(scope, event, args) do
    handlers = handlers_for(scope, event)
    run_handlers(handlers, args)
  end

  defp run_handlers([], args), do: {:ok, args}

  defp run_handlers([{_id, handler_fn, _priority} | rest], acc) do
    try do
      case handler_fn.(acc) do
        {:ok, value} -> run_handlers(rest, value)
        {:rewrite, value} -> run_handlers(rest, value)
        {:halt, value} -> {:halt, value}
        _other -> run_handlers(rest, acc)
      end
    rescue
      _e ->
        :logger.error("Extension handler crashed")
        run_handlers(rest, acc)
    end
  end
end
