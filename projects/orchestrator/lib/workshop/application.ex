defmodule Workshop.Application do
  @moduledoc """
  Workshop application with supervision tree.
  Vertical slices add their own children under `lib/workshop/<slice>/`.
  """

  use Application

  @impl true
  def start(_type, _args) do
    children = [
      Workshop.State.Redactor,
      {Workshop.State.EventLog, redactor_name: Workshop.State.Redactor},
      Workshop.Extensions,
      {Workshop.Tasks.Supervisor, event_log: Workshop.State.EventLog}
    ]

    Supervisor.start_link(children, strategy: :one_for_one, name: Workshop.Supervisor)
  end
end
