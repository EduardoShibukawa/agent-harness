defmodule Workshop.Memory.Bundle do
  @moduledoc "OKF bundle: markdown + YAML frontmatter."

  @required_keys [
    :type,
    :title,
    :description,
    :resource,
    :tags,
    :timestamp,
    :scope,
    :trace_id,
    :status,
    :generated
  ]

  @spec render(map()) :: String.t()
  def render(attrs) when is_map(attrs) do
    fm =
      Enum.map(@required_keys, fn k ->
        val = Map.get(attrs, k) || Map.get(attrs, to_string(k))
        "#{k}: #{format(val)}"
      end)

    body = Map.get(attrs, :body, Map.get(attrs, "body", ""))
    "---\n" <> Enum.join(fm, "\n") <> "\n---\n\n" <> body <> "\n"
  end

  @spec parse(String.t()) :: {:ok, map()} | {:error, term()}
  def parse(text) when is_binary(text) do
    case String.split(text, "---", parts: 3) do
      ["", fm, body] ->
        case parse_frontmatter(String.trim(fm)) do
          {:ok, attrs} -> {:ok, Map.put(attrs, :body, String.trim(body))}
          err -> err
        end

      _ ->
        {:error, :malformed_bundle}
    end
  end

  defp parse_frontmatter(fm) do
    attrs =
      fm
      |> String.split("\n", trim: true)
      |> Enum.reduce(%{}, fn line, acc ->
        case String.split(line, ":", parts: 2) do
          [k, v] -> Map.put(acc, String.to_atom(String.trim(k)), String.trim(v))
          _ -> acc
        end
      end)

    if Enum.all?(@required_keys, &Map.has_key?(attrs, &1)) do
      {:ok, attrs}
    else
      {:error, :missing_required_keys}
    end
  end

  defp format(nil), do: "null"
  defp format(v) when is_list(v), do: "[" <> Enum.map_join(v, ", ", &to_string/1) <> "]"
  defp format(v), do: to_string(v)
end

EOF
