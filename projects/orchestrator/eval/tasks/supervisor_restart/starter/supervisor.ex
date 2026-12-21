defmodule EvalTask.SupervisorRestart do
  @moduledoc "Agent must implement recover_task/3 here."

  @spec recover_task(
          task_id :: String.t(),
          event_log_name :: atom(),
          meta :: map()
        ) ::
          {:ok, map()} | {:error, :not_found | :projection_error}
  def recover_task(_task_id, _event_log_name, _meta) do
    {:error, :not_implemented}
  end
end