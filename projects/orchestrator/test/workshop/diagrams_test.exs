defmodule Workshop.Plan.DiagramsTest do
  # SPEC-H76:AC-4
  use ExUnit.Case, async: true

  alias Workshop.Plan.Diagrams

  @schema_path "../../../../schemas/spec_diagram.schema.json"
  @external_resource @schema_path
  @schema JSON.decode!(File.read!(Path.join(__DIR__, @schema_path)))

  @valid """
  # SPEC-TEST — Sample

  ## Macro flow (INTENT)

  ```mermaid
  flowchart TD
    owner --> agent
  ```

  ## Flows

  ### Flow: checkout

  ```mermaid
  flowchart LR
    cart --> pay
  ```

  ## Architecture

  ```mermaid
  architecture-beta
    group api(cloud)[API]
  ```

  ## Why

  Trade-offs: monolith over microservices because the team is small.
  """

  defp codes(result), do: Diagrams.findings(result) |> Enum.map(& &1.code) |> Enum.sort()

  defp find(result, code), do: result |> Diagrams.findings() |> Enum.filter(&(&1.code == code))

  test "valid spec passes and parses diagrams, flows and why" do
    assert {:ok, doc} = Diagrams.validate(@valid)
    {:ok, parsed} = Diagrams.parse(@valid)
    assert {:ok, ^doc} = Diagrams.validate(parsed)
    assert Enum.map(doc.diagrams, & &1.kind) == [:macro, :flow, :architecture]

    assert Enum.map(doc.diagrams, & &1.title) == [
             "Macro flow (INTENT)",
             "Flow: checkout",
             "Architecture"
           ]

    assert doc.diagrams |> Enum.all?(& &1.closed?)
    assert [%{name: "checkout"}] = doc.flows
    assert [%{title: "Why", body: body}] = doc.whys
    assert body =~ "monolith"
  end

  test "missing macro diagram fails closed" do
    md = String.replace(@valid, ~r/## Macro flow.*?```\n/s, "")
    assert codes(Diagrams.validate(md)) == [:macro_missing]
  end

  test "missing flow diagram for a declared flow" do
    md = String.replace(@valid, "flowchart LR\n  cart --> pay\n", "")
    assert :missing_flow in codes(Diagrams.validate(md))
    assert [%{message: message}] = find(Diagrams.validate(md), :missing_flow)
    assert message =~ "checkout"
  end

  test "missing architecture diagram" do
    md = String.replace(@valid, ~r/## Architecture.*?```\n/s, "")
    assert :architecture_missing in codes(Diagrams.validate(md))
  end

  test "missing WHY block" do
    md = String.replace(@valid, ~r/## Why\n.*\z/s, "")
    assert :missing_why in codes(Diagrams.validate(md))
  end

  test "empty WHY block still fails" do
    md = String.replace(@valid, ~r/## Why\n.*\z/s, "## Why\n\n")
    assert :missing_why in codes(Diagrams.validate(md))
  end

  test "empty mermaid body reports the fence line" do
    md = String.replace(@valid, "flowchart TD\n  owner --> agent\n", "")
    assert [%{line: line, message: message}] = find(Diagrams.validate(md), :empty_mermaid)
    assert message =~ "empty"
    assert Enum.at(String.split(@valid, "\n"), line - 1) =~ "```mermaid"
  end

  test "malformed mermaid reports the first content line" do
    md = String.replace(@valid, "flowchart TD\n  owner --> agent\n", "this is not mermaid\n")
    assert [%{line: line}] = find(Diagrams.validate(md), :malformed_mermaid)
    assert Enum.at(String.split(md, "\n"), line - 1) == "this is not mermaid"
  end

  test "diagram without a heading lacks a title" do
    md = """
    Some intro paragraph.

    ```mermaid
    flowchart TD
      a --> b
    ```
    """

    assert :missing_title in codes(Diagrams.validate(md))
  end

  test "unclosed fence fails closed" do
    md = """
    ## Macro flow (INTENT)

    ```mermaid
    flowchart TD
      a --> b
    """

    assert :unclosed_fence in codes(Diagrams.validate(md))
  end

  test "findings carry path and line from the source document" do
    result = Diagrams.validate(@valid, path: "docs/specs/sample.md")
    assert Diagrams.findings(result) == []
    md = String.replace(@valid, ~r/## Why\n.*\z/s, "")

    assert [%{path: "docs/specs/sample.md", line: 1}] =
             find(Diagrams.validate(md, path: "docs/specs/sample.md"), :missing_why)
  end

  test "to_record builds a schema-conformant record" do
    {:ok, doc} = Diagrams.parse(@valid, path: "docs/specs/sample.md")
    diagram = hd(doc.diagrams)
    why = hd(doc.whys).body
    trace_id = String.duplicate("a", 32)

    assert {:ok, record} =
             Diagrams.to_record(diagram,
               trace_id: trace_id,
               path: "docs/specs/sample.md",
               why: why
             )

    props = @schema["properties"]

    for key <- @schema["required"] do
      assert Map.has_key?(record, key), "missing required key: #{key}"
    end

    assert Map.keys(record) -- Map.keys(props) == []
    assert record["kind"] in props["kind"]["enum"]
    assert record["kind"] == "macro"
    assert record["title"] == "Macro flow (INTENT)"
    assert record["mermaid"] =~ "flowchart TD"
    assert record["why"] == why
    assert record["source"]["path"] == "docs/specs/sample.md"
    assert record["source"]["line"] == diagram.line
    assert Regex.match?(Regex.compile!(props["trace_id"]["pattern"]), record["trace_id"])
  end

  test "to_record fails closed without trace_id, path or title" do
    {:ok, doc} = Diagrams.parse(@valid)
    diagram = hd(doc.diagrams)

    assert {:error, :missing_trace_id} = Diagrams.to_record(diagram, path: "p.md")

    assert {:error, :missing_path} =
             Diagrams.to_record(diagram, trace_id: String.duplicate("b", 32))

    untitled = %{diagram | title: nil}

    assert {:error, :missing_title} =
             Diagrams.to_record(untitled, trace_id: String.duplicate("c", 32), path: "p.md")
  end

  test "findings/1 extracts findings from both result shapes" do
    assert Diagrams.findings({:ok, :doc}) == []
    assert Diagrams.findings({:error, [%{code: :macro_missing}]}) == [%{code: :macro_missing}]
  end
end
