defmodule Workshop.Capabilities.Registry do
  @moduledoc """
  Capability registry — pure functions for capability metadata and validation.

  Each capability declares:
    - name: binary() (e.g., "repo.read_file")
    - v: non_neg_integer() (major version)
    - scope: :read | :write | :exec
    - args_schema: map() (key -> type atom)
    - timeout_ms: non_neg_integer()
    - side_effects: boolean()

  Only :read scope capabilities exist in MVP.
  """

  alias Workshop.Capabilities.Envelope

  @type scope :: :read | :write | :exec

  @type capability :: %{
          name: String.t(),
          v: non_neg_integer(),
          scope: scope(),
          args_schema: map(),
          timeout_ms: non_neg_integer(),
          side_effects: boolean()
        }

  @capabilities %{
    "repo.read_file" => %{
      name: "repo.read_file",
      v: 1,
      scope: :read,
      args_schema: %{"path" => :string},
      timeout_ms: 5_000,
      side_effects: false
    },
    "repo.search" => %{
      name: "repo.search",
      v: 1,
      scope: :read,
      args_schema: %{"query" => :string, "max_results" => :integer},
      timeout_ms: 10_000,
      side_effects: false
    },
    "state.task_get" => %{
      name: "state.task_get",
      v: 1,
      scope: :read,
      args_schema: %{"task_id" => :string},
      timeout_ms: 5_000,
      side_effects: false
    }
  }

  @spec all() :: map()
  def all, do: @capabilities

  @spec get(String.t(), non_neg_integer()) ::
          {:ok, capability()} | {:error, Envelope.error_code()}
  def get(cap_name, version) do
    case Map.get(@capabilities, cap_name) do
      nil ->
        {:error, :CAP_UNKNOWN}

      cap when cap.v == version ->
        {:ok, cap}

      _ ->
        {:error, :CAP_VERSION}
    end
  end

  @spec validate_scope(capability(), scope()) :: :ok | {:error, Envelope.error_code()}
  def validate_scope(cap, required_scope) do
    if cap.scope == required_scope do
      :ok
    else
      {:error, :SCOPE_DENIED}
    end
  end

  @spec validate_args(capability(), map()) :: :ok | {:error, {:invalid_args, String.t()}}
  def validate_args(cap, args) do
    Envelope.validate_args(args, cap.args_schema)
  end

  @spec read_only_capabilities() :: [capability()]
  def read_only_capabilities do
    @capabilities
    |> Map.values()
    |> Enum.filter(&(&1.scope == :read))
  end

  @spec capability_names() :: [String.t()]
  def capability_names do
    Map.keys(@capabilities) |> Enum.sort()
  end
end
