defmodule Workshop.Intent.AcContract do
  @moduledoc "AC validation against schema loaded from file. Rejects unknown keys (additionalProperties: false). Pure function."

  @dialyzer {:no_match, chk_pattern: 3}

  alias Path
  @schema_path "../../../../../schemas/ac_contract.schema.json"
  @external_resource @schema_path
  @schema_json File.read!(Path.join(__DIR__, @schema_path))
  @schema JSON.decode!(@schema_json)

  @required Enum.map(@schema["required"], & &1)
  @properties @schema["properties"]
  @additional_props @schema["additionalProperties"]

  @id_pattern Regex.compile!(@properties["id"]["pattern"])
  @min_length_1_fields @properties
                       |> Enum.filter(fn {_k, v} -> Map.get(v, "minLength") == 1 end)
                       |> Enum.map(fn {k, _v} -> k end)

  @kind_enum @properties["kind"]["enum"]
  @risk_enum @properties["risk_class"]["enum"]
  @ms_enum @properties["milestone"]["enum"]

  @spec validate(map()) :: {:ok, map()} | {:error, :validation_failed, [String.t()]}
  def validate(ac) when is_map(ac) do
    ac =
      Enum.into(ac, %{}, fn {k, v} ->
        key = if is_atom(k), do: Atom.to_string(k), else: k
        {key, v}
      end)

    validate_keys(ac)
  end

  @spec validate_list([map()]) :: {:ok, [map()]} | {:error, :validation_failed, [String.t()]}
  def validate_list(acs) do
    case Enum.split_with(Enum.map(acs, &validate/1), fn
           {:ok, _} -> true
           _ -> false
         end) do
      {oks, []} ->
        {:ok, Enum.map(oks, fn {:ok, a} -> a end)}

      {_, errs} ->
        {:error, :validation_failed,
         List.flatten(Enum.map(errs, fn {:error, :validation_failed, e} -> e end))}
    end
  end

  defp validate_keys(ac) do
    errs =
      (Enum.reject(@required, &Map.has_key?(ac, &1)) |> Enum.map(&"missing: #{&1}")) ++
        if @additional_props == false do
          Map.keys(ac) |> Enum.reject(&(&1 in @required)) |> Enum.map(&"unknown: #{&1}")
        else
          []
        end ++
        chk_pattern(ac["id"], "id", @id_pattern) ++
        Enum.flat_map(@min_length_1_fields, fn f -> chk_nonempty(ac[f], f) end) ++
        chk_enum(ac["kind"], "kind", @kind_enum) ++
        chk_enum(ac["risk_class"], "risk_class", @risk_enum) ++
        chk_enum(ac["milestone"], "milestone", @ms_enum)

    if Enum.empty?(errs), do: {:ok, ac}, else: {:error, :validation_failed, errs}
  end

  defp chk_pattern(v, n, pat) do
    cond do
      is_nil(v) ->
        ["#{n}: required"]

      is_binary(v) ->
        if Regex.match?(pat, v), do: [], else: ["#{n}: must match #{inspect(pat)}"]

      true ->
        ["#{n}: string required"]
    end
  end

  defp chk_nonempty(v, n) do
    cond do
      is_nil(v) -> ["#{n}: required"]
      is_binary(v) -> if(v != "", do: [], else: ["#{n}: non-empty required"])
      true -> ["#{n}: string required"]
    end
  end

  defp chk_enum(v, n, enum) do
    cond do
      is_nil(v) -> ["#{n}: required"]
      is_binary(v) -> if(v in enum, do: [], else: ["#{n}: must be one of #{inspect(enum)}"])
      true -> ["#{n}: string required"]
    end
  end
end
