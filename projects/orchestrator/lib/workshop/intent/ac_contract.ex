defmodule Workshop.Intent.AcContract do
  @moduledoc "AC validation against schema. Rejects unknown keys. Pure function."

  @req ~w(id statement kind given when then recipe oracle evidence risk_class milestone independent_verifier)
  @kind ~w(api_contract cli ux judge schema docs trace sandbox ci perf)
  @risk ~w(low medium high critical)
  @ms ~w(MVP V1 V2)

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
      (Enum.reject(@req, &Map.has_key?(ac, &1)) |> Enum.map(&"missing: #{&1}")) ++
        (Map.keys(ac) |> Enum.reject(&(&1 in @req)) |> Enum.map(&"unknown: #{&1}")) ++
        chk(ac["id"], "id", &(&1 =~ ~r/^AC-\d+$/), "pattern") ++
        chk(ac["statement"], "statement", &(&1 != ""), "non-empty") ++
        chk(ac["kind"], "kind", &(&1 in @kind), "enum") ++
        chk(ac["given"], "given", &(&1 != ""), "non-empty") ++
        chk(ac["when"], "when", &(&1 != ""), "non-empty") ++
        chk(ac["then"], "then", &(&1 != ""), "non-empty") ++
        chk(ac["recipe"], "recipe", &(&1 != ""), "non-empty") ++
        chk(ac["oracle"], "oracle", &(&1 != ""), "non-empty") ++
        chk(ac["evidence"], "evidence", &(&1 != ""), "non-empty") ++
        chk(ac["risk_class"], "risk_class", &(&1 in @risk), "enum") ++
        chk(ac["milestone"], "milestone", &(&1 in @ms), "enum") ++
        chk(ac["independent_verifier"], "independent_verifier", &(&1 != ""), "non-empty")

    if errs == [], do: {:ok, ac}, else: {:error, :validation_failed, errs}
  end

  defp chk(nil, n, _, _), do: ["#{n}: required"]
  defp chk(v, n, f, m) when is_binary(v), do: if(f.(v), do: [], else: ["#{n}: #{m}"])
  defp chk(_, n, _, _), do: ["#{n}: string required"]
end
