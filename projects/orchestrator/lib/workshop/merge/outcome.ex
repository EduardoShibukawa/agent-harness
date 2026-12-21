defmodule Workshop.Merge.Outcome do
  @moduledoc "Merge outcome record and 14-day observation window (SPEC-H64 AC-4)."
  alias Workshop.State.EventLog

  @required ~w(pr merge_sha merge_tree trace_id intent_id spec_id task_id risk_class checks decision)a
  @risk_classes ~w(low medium high critical)a
  @decisions ~w(merged reverted fix_forward)a
  @observation_days 14

  @type outcome :: map()

  @spec observation_window_days() :: pos_integer()
  def observation_window_days, do: @observation_days

  @spec new(map()) ::
          {:ok, outcome()}
          | {:error, {:missing_fields, [atom()]} | {:invalid, atom()} | :invalid}
  def new(params) when is_map(params) do
    missing = Enum.filter(@required, fn k -> blank?(Map.get(params, k)) end)
    risk = Map.get(params, :risk_class)
    decision = Map.get(params, :decision)
    checks = Map.get(params, :checks)

    cond do
      missing != [] ->
        {:error, {:missing_fields, missing}}

      risk not in @risk_classes ->
        {:error, {:invalid, :risk_class}}

      decision not in @decisions ->
        {:error, {:invalid, :decision}}

      not is_list(checks) or checks == [] ->
        {:error, {:invalid, :checks}}

      true ->
        {:ok,
         params
         |> Map.take(@required)
         |> Map.put(:observation_window_days, @observation_days)}
    end
  end

  def new(_), do: {:error, :invalid}

  @doc "Appends a merge.outcome event to the task stream."
  @spec record(outcome(), map(), atom() | pid()) :: {:ok, map()} | {:error, term()}
  def record(outcome, meta \\ %{}, event_log \\ EventLog) do
    stream = "task:" <> outcome.task_id

    with {:ok, events} <- EventLog.read_stream(stream, event_log) do
      EventLog.append(stream, length(events), "merge.outcome", outcome, meta, event_log)
    end
  end

  defp blank?(v), do: v in [nil, ""]
end
