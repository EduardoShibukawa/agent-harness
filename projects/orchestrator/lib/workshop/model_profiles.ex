defmodule Workshop.ModelProfiles do
  @moduledoc "Capability tier vs routing profile separation."

  @tiers [:frontier, :middle, :local]
  @profiles [:budget, :normal, :fast]

  @spec tiers() :: [atom()]
  def tiers, do: @tiers

  @spec profiles() :: [atom()]
  def profiles, do: @profiles

  @spec select(keyword()) :: %{tier: atom(), profile: atom(), model: String.t()}
  def select(opts \\ []) do
    tier = Keyword.get(opts, :tier, :local)
    profile = Keyword.get(opts, :profile, :budget)
    model = Keyword.get(opts, :model, "local")
    %{tier: tier, profile: profile, model: model}
  end
end
