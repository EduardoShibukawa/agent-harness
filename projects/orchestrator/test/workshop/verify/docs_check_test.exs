defmodule Workshop.Verify.DocsCheckTest do
  use ExUnit.Case, async: true
  use ExUnitProperties

  alias Mix.Tasks.Workshop.Docs
  alias Workshop.Verify.DocsCheck

  @index """
  ## 2. Decisions
  - [ADR-H01](adr/ADR-H01-rust.md)
  ## 3. Specs
  | [SPEC-H65](specs/SPEC-H65-risk.md) |
  ## 5. Reports
  - [decision](reports/2026-12-16-decision.md)
  """
  @spec_doc "---\ntype: Spec\nid: SPEC-H65\ntitle: T\n---\nbody\n"
  @spec_path "docs/specs/SPEC-H65-risk.md"
  @report_path "docs/reports/2026-12-16-decision.md"

  defp doc(path, content), do: %{path: path, content: content}
  defp verify(files, index \\ @index, existing \\ []), do: DocsCheck.check(files, index, existing)

  # SPEC-H66:AC-2 — docs recipe: links, frontmatter and staleness checks.
  test "each rule fails with its HG-DOCS code and a worded finding (# SPEC-H65:AC-6)" do
    cases = [
      {"HG-DOCS-FRONTMATTER", [doc(@spec_path, "body\n")], @index, []},
      {"HG-DOCS-INDEX", [doc("docs/specs/SPEC-H99-new.md", @spec_doc)], @index, []},
      {"HG-DOCS-DANGLING", [doc(@report_path, "[x](missing.md)\n")], @index, []},
      {"HG-DOCS-STALE", [doc(@report_path, "STALE: later\n")], @index, []}
    ]

    for {rule, files, index, existing} <- cases do
      assert {:error, findings} = verify(files, index, existing)
      assert rule in Enum.map(findings, & &1.rule)
      assert Enum.all?(findings, &(&1.path != nil and String.trim(&1.message) != ""))
    end
  end

  # SPEC-H66:AC-7 — docs recipe: links, frontmatter, staleness findings.
  test "URLs, anchors, code fences and a named STALE path are ignored (# SPEC-H65:AC-6)" do
    body = "[a](https://x)\n[b](#sec)\n```\n[c](nope.md)\n```\nSTALE: docs/tasks/x.md\n"
    assert {:ok, %{docs_only: true}} = verify([doc(@report_path, body)])
  end

  test "valid spec passes; docs_only follows the low-risk table (# SPEC-H65:AC-6)" do
    assert {:ok, %{docs_only: false}} = verify([doc(@spec_path, @spec_doc)])
    assert {:ok, %{docs_only: true}} = verify([doc(@report_path, "")])
    assert {:ok, %{docs_only: false}} = verify([doc("crates/hkit-core/src/lib.rs", "")])
    refute DocsCheck.docs_only?([doc("docs/adr/ADR-H01.md", "")])
    refute DocsCheck.docs_only?([])
  end

  @low ~w(docs/reports/a.md docs/best-practices/b.md docs/tasks/c.md docs/INDEX.md README.md docs/apps/hkit/tasks/T01.md docs/apps/foo/tasks/T02.md)
  @not_low ~w(docs/specs/s.md docs/adr/a.md AGENTS.md mise.toml schemas/x.json crates/a.rs docs/apps/hkit/specs/SPEC-H79.md docs/apps/foo/specs/SPEC-XXX.md)

  property "docs_only matches the low-risk path table" do
    check all(
            paths <- list_of(member_of(@low ++ @not_low), max_length: 5),
            initial_seed: 42,
            max_runs: 40
          ) do
      expected = paths != [] and Enum.all?(paths, &(&1 in @low))
      assert DocsCheck.docs_only?(Enum.map(paths, &doc(&1, ""))) == expected
    end
  end

  # SPEC-H79 — docs/apps/<app>/specs/ requires frontmatter and INDEX, docs/apps/<app>/tasks/ is low-risk
  test "frontmatter and INDEX required for docs/apps/*/specs/" do
    apps_spec = "docs/apps/hkit/specs/SPEC-H79-new.md"
    # Missing frontmatter
    assert {:error, findings} = verify([doc(apps_spec, "body\n")])
    assert "HG-DOCS-FRONTMATTER" in Enum.map(findings, & &1.rule)
    # Missing INDEX entry
    assert {:error, findings} = verify([doc(apps_spec, @spec_doc)])
    assert "HG-DOCS-INDEX" in Enum.map(findings, & &1.rule)
    # Valid passes
    index_with_apps = @index <> "\n| [SPEC-H79-new](apps/hkit/specs/SPEC-H79-new.md) |"
    assert {:ok, %{docs_only: false}} = verify([doc(apps_spec, @spec_doc)], index_with_apps)
  end

  test "docs_only is true for docs/apps/*/tasks/ paths" do
    assert {:ok, %{docs_only: true}} = verify([doc("docs/apps/hkit/tasks/T01.md", "")])
    assert {:ok, %{docs_only: true}} = verify([doc("docs/apps/foo/tasks/T02.md", "")])
  end

  test "glob prefix matches literally: a dot in the prefix is not a regex wildcard" do
    refute DocsCheck.docs_only?([doc("docs/appsXspecs/foo.md", "")])
    assert {:ok, %{docs_only: true}} = verify([doc("docs/apps/foo/tasks/T01.md", "")])
  end

  test "mix task exits 0 on PASS, 1 on FAIL and 2 on bad input (# SPEC-H65:AC-6)" do
    repo = write_repo(%{"docs/INDEX.md" => "reports/x.md", "docs/reports/x.md" => ""})
    assert {0, pass} = Docs.evaluate(files: "docs/reports/x.md", repo: repo)
    assert JSON.decode!(pass)["verdict"] == "PASS"

    File.write!(Path.join(repo, "docs/reports/x.md"), "STALE: nope\n")
    assert {1, fail} = Docs.evaluate(files: "docs/reports/x.md", repo: repo)
    assert [%{"rule" => "HG-DOCS-STALE"}] = JSON.decode!(fail)["findings"]

    assert {2, _} = Docs.evaluate(files: "docs/reports/missing.md", repo: repo)
    assert {2, _} = Docs.evaluate(files: "", repo: repo)
  end

  defp write_repo(files) do
    dir = Path.join(System.tmp_dir!(), "workshop_docs_#{:erlang.unique_integer([:positive])}")
    for {path, content} <- files, do: File.write!(mkdir(Path.join(dir, path)), content)
    on_exit(fn -> File.rm_rf!(dir) end)
    dir
  end

  defp mkdir(path) do
    File.mkdir_p!(Path.dirname(path))
    path
  end
end
