defmodule Cavaco.MCP do
  @moduledoc "Minimal MCP stdio client (config + process lifecycle)."

  @spec start(map()) :: {:ok, pid()} | {:error, term()}
  def start(%{"command" => cmd} = config) do
    args = Map.get(config, "args", [])
    port = Port.open({:spawn_executable, System.find_executable(cmd)}, [:binary, args: args])

    {:ok, port}
  end

  def start(_), do: {:error, :missing_command}

  @spec stop(port() | pid()) :: :ok
  def stop(port) when is_port(port) do
    Port.close(port)
    :ok
  end

  def stop(_), do: :ok
end
