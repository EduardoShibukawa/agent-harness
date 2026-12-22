defmodule Agent.Application do
  @moduledoc """
  OTP application entry point for the standalone agent app.

  Boots an empty supervisor; core modules land in later SPEC-H73 tasks.
  """

  use Application

  @impl true
  def start(_type, _args) do
    # The stdlib ships its own `Agent.Server` module. Purge it so our
    # redefinition (lib/agent/server.ex) is the one loaded at runtime.
    :code.purge(Agent.Server)
    :code.delete(Agent.Server)
    Code.ensure_loaded(Agent.Server)

    Supervisor.start_link([], strategy: :one_for_one, name: Agent.Supervisor)
  end
end
