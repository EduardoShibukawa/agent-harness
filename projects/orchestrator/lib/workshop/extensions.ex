defmodule Workshop.Extensions do
  @moduledoc "Minimal extension hook registry. Extensions can wrap or replace core behavior."

  use GenServer

  def start_link(opts \\ []) do
    GenServer.start_link(__MODULE__, opts, name: __MODULE__)
  end

  def register(event, fun) when is_function(fun, 1) do
    GenServer.call(__MODULE__, {:register, event, fun})
  end

  def hooks(event) do
    GenServer.call(__MODULE__, {:hooks, event})
  end

  def run(event, value) do
    case Process.whereis(__MODULE__) do
      nil ->
        value

      _pid ->
        hooks = hooks(event)

        Enum.reduce_while(hooks, value, fn hook, acc ->
          case hook.(acc) do
            {:halt, v} -> {:halt, v}
            v -> {:cont, v}
          end
        end)
    end
  rescue
    _ -> value
  end

  def load(dir) do
    if File.dir?(dir) do
      dir
      |> File.ls!()
      |> Enum.filter(&String.ends_with?(&1, ".exs"))
      |> Enum.sort()
      |> Enum.each(fn f ->
        Code.eval_file(Path.join(dir, f))
      end)
    end

    :ok
  end

  @impl true
  def init(_opts) do
    {:ok, %{hooks: %{}}}
  end

  @impl true
  def handle_call({:register, event, fun}, _from, state) do
    hooks = Map.update(state.hooks, event, [fun], fn hs -> hs ++ [fun] end)
    {:reply, :ok, %{state | hooks: hooks}}
  end

  @impl true
  def handle_call({:hooks, event}, _from, state) do
    {:reply, Map.get(state.hooks, event, []), state}
  end
end
