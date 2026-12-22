defmodule Workshop.Verify.DocsCheck do
  @moduledoc """
  Pure documentation checks for the ADLC docs role (SPEC-H65 §4, AC-6).

  `check/3` reads only the changed files, `docs/INDEX.md` and the existing repo paths, and
  returns `{:ok, %{docs_only: boolean}}` or `{:error, [%{rule, path, message}]}` for the
  frontmatter, INDEX-row, dangling-link and unnamed-`STALE:` rules. No I/O and no Tucupi
  extractor/graph/drift (AC-7); `docs_only?/1` matches the low-risk docs tier.
  """

  @type file :: %{path: String.t(), content: String.t()}
  @type finding :: %{rule: String.t(), path: String.t(), message: String.t()}

  @frontmatter_prefixes ["docs/specs/", "docs/apps/*/specs/", "docs/adr/"]
  @indexed_prefixes ["docs/specs/", "docs/apps/*/specs/", "docs/adr/", "docs/reports/"]
  @low_risk_prefixes [
    "docs/reports/",
    "docs/best-practices/",
    "docs/tasks/",
    "docs/apps/*/tasks/"
  ]
  @frontmatter_keys ~w(type id title)
  @link_regex ~r/\[[^\]]*\]\(([^)]+)\)/

  @spec check([file()], String.t(), MapSet.t() | [String.t()]) ::
          {:ok, %{docs_only: boolean()}} | {:error, [finding()]}
  def check(files, index_content, existing_paths)
      when is_list(files) and is_binary(index_content) do
    existing = MapSet.new(existing_paths)

    case Enum.flat_map(files, &findings(&1, index_content, existing)) do
      [] -> {:ok, %{docs_only: docs_only?(files)}}
      findings -> {:error, findings}
    end
  end

  # True only when every changed path is non-policy docs (empty is not docs-only).
  @spec docs_only?([file()]) :: boolean()
  def docs_only?(files), do: files != [] and Enum.all?(files, &low_risk_path?/1)

  defp low_risk_path?(%{path: path}) do
    path == "docs/INDEX.md" or
      Enum.any?(@low_risk_prefixes, &prefixed_match?(path, &1)) or
      String.ends_with?(path, "README.md")
  end

  defp findings(file, index, existing) do
    [
      frontmatter_finding(file),
      index_finding(file.path, index),
      dangling_findings(file.path, file.content, existing),
      stale_finding(file.path, file.content)
    ]
    |> List.flatten()
    |> Enum.reject(&is_nil/1)
  end

  defp frontmatter_finding(%{path: path, content: content}) do
    if prefixed?(path, @frontmatter_prefixes) and not valid_frontmatter?(content) do
      finding("HG-DOCS-FRONTMATTER", path, "missing frontmatter with type, id and title")
    end
  end

  # Frontmatter is a leading `---` block whose body declares every required key.
  defp valid_frontmatter?(content) do
    case String.split(content, ~r/^---[ \t]*\r?$/m, parts: 3) do
      ["", block, _body] -> Enum.all?(@frontmatter_keys, &Regex.match?(~r/^#{&1}\s*:/m, block))
      _other -> false
    end
  end

  defp index_finding(path, index) do
    relative = String.replace_prefix(path, "docs/", "")

    if prefixed?(path, @indexed_prefixes) and not String.contains?(index, relative) do
      finding("HG-DOCS-INDEX", path, "no row for #{relative} in docs/INDEX.md")
    end
  end

  defp dangling_findings(path, content, existing) do
    for target <- relative_links(content), not existing?(path, target, existing) do
      finding("HG-DOCS-DANGLING", path, "relative link target not found: #{target}")
    end
  end

  defp relative_links(content) do
    @link_regex
    |> Regex.scan(outside_code_fences(content), capture: :all_but_first)
    |> List.flatten()
    |> Enum.map(fn target -> target |> String.split("#") |> hd() |> String.trim() end)
    |> Enum.reject(&(&1 == "" or external_link?(&1)))
  end

  defp external_link?(target) do
    String.starts_with?(target, ["/", "http://", "https://", "mailto:", "//"])
  end

  defp existing?(path, target, existing) do
    resolved =
      (Path.split(Path.dirname(path)) ++ Path.split(target))
      |> Enum.reduce([], fn
        ".", acc -> acc
        "..", [_ | acc] -> acc
        "..", [] -> []
        part, acc -> [part | acc]
      end)
      |> Enum.reverse()
      |> Path.join()

    MapSet.member?(existing, resolved)
  end

  defp stale_finding(path, content) do
    unnamed? =
      content
      |> outside_code_fences()
      |> String.split("\n")
      |> Enum.filter(&Regex.match?(~r/STALE:/, &1))
      |> Enum.any?(&(not Regex.match?(~r{[\w./-]+\.md\b}, &1)))

    if unnamed? do
      finding("HG-DOCS-STALE", path, "STALE marker names no follow-up task/report path")
    end
  end

  # Segments at even indices live outside ``` fences.
  defp outside_code_fences(content) do
    content |> String.split("```") |> Enum.take_every(2) |> Enum.join("\n")
  end

  defp prefixed?(path, prefixes), do: Enum.any?(prefixes, &prefixed_match?(path, &1))

  defp prefixed_match?(path, prefix) do
    if String.contains?(prefix, "*") do
      # Convert glob prefix to regex: * matches a single path segment; literals are escaped
      regex_str =
        prefix
        |> String.split("*")
        |> Enum.map_join("[^/]+", &Regex.escape/1)
        |> Kernel.<>("(.*)?$")

      Regex.match?(~r{^#{regex_str}}, path)
    else
      String.starts_with?(path, prefix)
    end
  end

  defp finding(rule, path, message), do: %{rule: rule, path: path, message: message}
end
