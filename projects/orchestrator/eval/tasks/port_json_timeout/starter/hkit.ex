defmodule EvalTask.PortJsonTimeout do
  @moduledoc "Agent must implement call_with_timeout/4 here."

  @spec call_with_timeout(
          argv :: [String.t()],
          timeout_ms :: non_neg_integer(),
          env :: map(),
          worktree :: String.t()
        ) ::
          {:ok, map()}
          | {:error, :timeout | {:non_zero_exit, non_neg_integer(), String.t()} | {:invalid_json, String.t()}}
  def call_with_timeout(_argv, _timeout_ms, _env, _worktree) do
    {:error, :not_implemented}
  end
end