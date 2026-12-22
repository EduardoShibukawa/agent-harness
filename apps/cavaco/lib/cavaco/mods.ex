defmodule Cavaco.Mods do
  @moduledoc """
  In-memory guard/mod bus keyed by a caller-provided scope.
  """

  @type result :: {:ok, term()} | {:rewrite, term()} | {:halt, term()} | {:deny, String.t()}

  defp guards_key(scope), do: {__MODULE__, :guards, scope}
  defp mods_key(scope), do: {__MODULE__, :mods, scope}

  @spec add_guard(term(), function()) :: {:ok, term()}
  def add_guard(scope, guard_fn) do
    unless is_function(guard_fn, 1) do
      raise ArgumentError, "Guard must be a function of 1 argument"
    end

    current = Process.get(guards_key(scope), [])
    Process.put(guards_key(scope), current ++ [guard_fn])
    {:ok, scope}
  end

  @spec add_mod(term(), function()) :: {:ok, term()}
  def add_mod(scope, mod_fn) do
    unless is_function(mod_fn, 1) do
      raise ArgumentError, "Mod must be a function of 1 argument"
    end

    current = Process.get(mods_key(scope), [])
    Process.put(mods_key(scope), current ++ [mod_fn])
    {:ok, scope}
  end

  @spec run(term(), term()) :: result()
  def run(scope, args) do
    guards = Process.get(guards_key(scope), [])
    mods = Process.get(mods_key(scope), [])

    case run_guards(guards, args) do
      {:deny, reason} -> {:deny, reason}
      {:ok, approved} -> run_mods(mods, approved)
    end
  end

  defp run_guards([], args), do: {:ok, args}

  defp run_guards([guard_fn | rest], args) do
    try do
      case guard_fn.(args) do
        {:ok, new_args} -> run_guards(rest, new_args)
        {:deny, reason} -> {:deny, reason}
        other -> {:deny, "guard returned unexpected format: #{inspect(other)}"}
      end
    rescue
      e ->
        :logger.error("Mods guard crashed: #{Exception.message(e)}")
        run_guards(rest, args)
    end
  end

  defp run_mods([], args), do: {:ok, args}

  defp run_mods([mod_fn | rest], args) do
    try do
      case mod_fn.(args) do
        {:ok, value} -> run_mods(rest, value)
        {:rewrite, value} -> run_mods(rest, value)
        {:halt, value} -> {:halt, value}
        _other -> run_mods(rest, args)
      end
    rescue
      e ->
        :logger.error("Mods mod crashed: #{Exception.message(e)}")
        run_mods(rest, args)
    end
  end
end
