defmodule Workshop.Intent.AcContract do
  @moduledoc """
  Acceptance Criterion contract validation against `schemas/ac_contract.schema.json`.

  Validates each AC object against the schema rules.
  Rejects unknown keys (additionalProperties: false in schema).
  Pure function — no model calls, no side effects.
  """

  @required_fields [
    "id",
    "statement",
    "kind",
    "given",
    "when",
    "then",
    "recipe",
    "oracle",
    "evidence",
    "risk_class",
    "milestone",
    "independent_verifier"
  ]

  @valid_kinds [
    "api_contract",
    "cli",
    "ux",
    "judge",
    "schema",
    "docs",
    "trace",
    "sandbox",
    "ci",
    "perf"
  ]

  @valid_risk_classes ["low", "medium", "high", "critical"]
  @valid_milestones ["MVP", "V1", "V2"]

  @spec validate(map()) :: {:ok, map()} | {:error, :validation_failed, [String.t()]}
  def validate(ac) when is_map(ac) do
    ac_string_keys =
      Enum.into(ac, %{}, fn {k, v} ->
        key = if is_atom(k), do: Atom.to_string(k), else: k
        {key, v}
      end)

    validate_string_keys(ac_string_keys)
  end

  @spec validate_string_keys(map()) :: {:ok, map()} | {:error, :validation_failed, [String.t()]}
  def validate_string_keys(ac) do
    errors = []

    # Check required fields present
    errors = errors ++ check_required_fields(ac)

    # Check no unknown keys (schema has additionalProperties: false)
    errors = errors ++ check_unknown_keys(ac)

    # Validate each field
    errors = errors ++ validate_id(ac["id"])
    errors = errors ++ validate_statement(ac["statement"])
    errors = errors ++ validate_kind(ac["kind"])
    errors = errors ++ validate_given_when_then(ac["given"], ac["when"], ac["then"])
    errors = errors ++ validate_recipe(ac["recipe"])
    errors = errors ++ validate_oracle(ac["oracle"])
    errors = errors ++ validate_evidence(ac["evidence"])
    errors = errors ++ validate_risk_class(ac["risk_class"])
    errors = errors ++ validate_milestone(ac["milestone"])
    errors = errors ++ validate_independent_verifier(ac["independent_verifier"])

    if errors == [] do
      {:ok, ac}
    else
      {:error, :validation_failed, errors}
    end
  end

  @spec validate_list([map()]) :: {:ok, [map()]} | {:error, :validation_failed, [String.t()]}
  def validate_list(acs) when is_list(acs) do
    results = Enum.map(acs, &validate/1)

    case Enum.split_with(results, fn
           {:ok, _} -> true
           _ -> false
         end) do
      {oks, []} ->
        {:ok, Enum.map(oks, fn {:ok, ac} -> ac end)}

      {_, errors} ->
        all_errors = Enum.flat_map(errors, fn {:error, :validation_failed, errs} -> errs end)
        {:error, :validation_failed, all_errors}
    end
  end

  defp check_required_fields(ac) do
    @required_fields
    |> Enum.filter(&(!Map.has_key?(ac, &1)))
    |> Enum.map(&"missing required field: #{&1}")
  end

  defp check_unknown_keys(ac) do
    known = MapSet.new(@required_fields)

    Map.keys(ac)
    |> Enum.filter(&(!MapSet.member?(known, &1)))
    |> Enum.map(&"unknown field: #{&1}")
  end

  defp validate_id(id) do
    cond do
      is_nil(id) -> ["id: required"]
      not is_binary(id) -> ["id: must be string"]
      not Regex.match?(~r/^AC-\d+$/, id) -> ["id: must match ^AC-\\d+$"]
      true -> []
    end
  end

  defp validate_statement(statement) do
    cond do
      is_nil(statement) -> ["statement: required"]
      not is_binary(statement) -> ["statement: must be string"]
      statement == "" -> ["statement: must be non-empty"]
      true -> []
    end
  end

  defp validate_kind(kind) do
    cond do
      is_nil(kind) -> ["kind: required"]
      not is_binary(kind) -> ["kind: must be string"]
      not Enum.member?(@valid_kinds, kind) -> ["kind: invalid value '#{kind}'"]
      true -> []
    end
  end

  defp validate_given_when_then(given, when_val, then_val) do
    errors = []
    errors = errors ++ validate_gwt_field(given, "given")
    errors = errors ++ validate_gwt_field(when_val, "when")
    errors = errors ++ validate_gwt_field(then_val, "then")
    errors
  end

  defp validate_gwt_field(value, field) do
    cond do
      is_nil(value) -> ["#{field}: required"]
      not is_binary(value) -> ["#{field}: must be string"]
      value == "" -> ["#{field}: must be non-empty"]
      true -> []
    end
  end

  defp validate_recipe(recipe) do
    cond do
      is_nil(recipe) -> ["recipe: required"]
      not is_binary(recipe) -> ["recipe: must be string"]
      recipe == "" -> ["recipe: must be non-empty"]
      true -> []
    end
  end

  defp validate_oracle(oracle) do
    cond do
      is_nil(oracle) -> ["oracle: required"]
      not is_binary(oracle) -> ["oracle: must be string"]
      oracle == "" -> ["oracle: must be non-empty"]
      true -> []
    end
  end

  defp validate_evidence(evidence) do
    cond do
      is_nil(evidence) -> ["evidence: required"]
      not is_binary(evidence) -> ["evidence: must be string"]
      evidence == "" -> ["evidence: must be non-empty"]
      true -> []
    end
  end

  defp validate_risk_class(risk_class) do
    cond do
      is_nil(risk_class) ->
        ["risk_class: required"]

      not is_binary(risk_class) ->
        ["risk_class: must be string"]

      not Enum.member?(@valid_risk_classes, risk_class) ->
        ["risk_class: invalid value '#{risk_class}'"]

      true ->
        []
    end
  end

  defp validate_milestone(milestone) do
    cond do
      is_nil(milestone) ->
        ["milestone: required"]

      not is_binary(milestone) ->
        ["milestone: must be string"]

      not Enum.member?(@valid_milestones, milestone) ->
        ["milestone: invalid value '#{milestone}'"]

      true ->
        []
    end
  end

  defp validate_independent_verifier(verifier) do
    cond do
      is_nil(verifier) -> ["independent_verifier: required"]
      not is_binary(verifier) -> ["independent_verifier: must be string"]
      verifier == "" -> ["independent_verifier: must be non-empty"]
      true -> []
    end
  end
end
