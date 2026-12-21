defmodule EvalTask.EscalationPacket do
  @moduledoc "Agent must implement validate/1 here."

  @spec validate(map()) :: :ok | {:error, [atom()]}
  def validate(_packet) do
    {:error, [:not_implemented]}
  end
end