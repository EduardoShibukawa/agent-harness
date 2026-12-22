defmodule Workshop.Intake.Align do
  @moduledoc "INTENT alignment conversation state."

  def approve(draft, owner, owners \\ [])

  @spec approve(map(), String.t(), [String.t()]) :: {:ok, map()} | {:error, term()}
  def approve(draft, owner, owners) when is_map(draft) and is_binary(owner) do
    if owners == [] or owner in owners do
      {:ok, Map.merge(draft, %{status: :approved, approved_by: owner})}
    else
      {:error, :not_owner}
    end
  end

  def approve(_draft, _owner, _owners), do: {:error, :invalid}

  @spec approved?(map()) :: boolean()
  def approved?(%{status: :approved}), do: true
  def approved?(_), do: false
end
