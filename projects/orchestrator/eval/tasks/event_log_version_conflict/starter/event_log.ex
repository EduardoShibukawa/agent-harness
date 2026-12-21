defmodule EvalTask.EventLogVersionConflict do
  @moduledoc "Agent must implement append_safe/6 here."

  @spec append_safe(
          stream_id :: String.t(),
          expected_version :: non_neg_integer(),
          type :: String.t(),
          payload :: map(),
          meta :: map(),
          log_name :: atom()
        ) ::
          {:ok, map()} | {:error, :version_conflict | :redactor_unavailable}
  def append_safe(_stream_id, _expected_version, _type, _payload, _meta, _log_name) do
    {:error, :not_implemented}
  end
end