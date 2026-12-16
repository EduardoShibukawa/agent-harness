defmodule Workshop.Application do
  @moduledoc """
  Workshop application with supervision tree.
  Vertical slices add their own children under `lib/workshop/<slice>/`.
  """

  use Application

  @impl true
  def start(_type, _args) do
    children = [
      Workshop.State.EventLog
    ]

    Supervisor.start_link(children, strategy: :one_for_one, name: Workshop.Supervisor)
  end
end
