defmodule Workshop.MixProject do
  use Mix.Project

  def project do
    [
      app: :workshop,
      version: "0.1.0",
      elixir: "~> 1.20",
      elixirc_options: [warnings_as_errors: true],
      start_permanent: Mix.env() == :prod,
      deps: deps()
    ]
  end

  def application do
    [
      extra_applications: [:logger],
      mod: {Workshop.Application, []}
    ]
  end

  defp deps do
    [
      {:exqlite, "~> 0.19.0"},
      {:jason, "~> 1.4"}
    ]
  end
end
