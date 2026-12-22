defmodule WorkshopAgent.MixProject do
  use Mix.Project

  def project do
    [
      app: :workshop_agent,
      version: "0.1.0",
      elixir: "~> 1.20",
      elixirc_options: [warnings_as_errors: true, ignore_module_conflict: true],
      start_permanent: Mix.env() == :prod,
      deps: deps()
    ]
  end

  def application do
    [
      extra_applications: [:logger],
      mod: {Agent.Application, []}
    ]
  end

  # SPEC-H73:AC-1 — standalone app: no dependency on hkit or Workshop.
  defp deps do
    []
  end
end
