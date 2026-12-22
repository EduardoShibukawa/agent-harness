defmodule Workshop.Plan.Diagrams do
  @moduledoc """
  Pure parsing and validation of diagrams in a spec markdown document.

  SPEC-H76 T04 (AC-4). A compliant spec carries:

    * one macro-flow diagram for the INTENT,
    * at least one concrete flow diagram per flow the spec introduces,
    * an architecture diagram,
    * a short WHY/trade-offs block tied to the diagram(s).

  ## Contract

    * Diagrams are ```mermaid fenced blocks with a non-empty body.
    * The kind comes from the nearest preceding heading: text containing
      "macro" is `:macro`, "architecture" is `:architecture`, anything else
      is `:flow`. Without a heading the kind is inferred from the mermaid
      body (`architecture-beta`/`c4*` -> `:architecture`, else `:flow`).
    * The title is the heading text; a diagram without a heading has no title.
    * Flows are declared by headings like `### Flow: checkout`; each declared
      flow requires a flow diagram whose title contains the flow name.
    * WHY/trade-offs is a heading containing "why" or "trade-off(s)" with a
      non-empty body.

  Validation fails closed: `validate/2` returns `{:error, findings}` when a
  required diagram is missing, empty, malformed, or lacks a title/WHY.
  Parsing is pure; callers read files at the edge and pass the content in.
  """

  @type kind :: :macro | :flow | :architecture

  @type diagram :: %{
          kind: kind(),
          title: String.t() | nil,
          mermaid: String.t(),
          line: pos_integer(),
          content_line: pos_integer(),
          closed?: boolean()
        }

  @type finding :: %{
          code: atom(),
          message: String.t(),
          path: String.t() | nil,
          line: pos_integer() | nil
        }

  @type doc :: %{
          path: String.t() | nil,
          diagrams: [diagram()],
          flows: [%{name: String.t(), line: pos_integer()}],
          whys: [%{title: String.t(), body: String.t(), line: pos_integer()}]
        }

  @fence_open ~r/^\s*```\s*mermaid\s*$/
  @fence_close ~r/^\s*```\s*$/
  @heading Regex.compile!(~S|^(#{1,6})\s+(.+?)\s*$|)
  @flow_heading ~r/^flow\s*[:\-—]\s*(.+?)\s*$/i
  @why_heading ~r/\b(why|trade-?offs?)\b/i
  @mermaid_keyword ~r/^(graph|flowchart|sequenceDiagram|classDiagram|stateDiagram-v2|stateDiagram|erDiagram|journey|gantt|pie|mindmap|timeline|architecture-beta|c4\w*|block-beta|block|xychart-beta|xychart|gitGraph|quadrantChart|requirementDiagram|sankey-beta|sankey|packet-beta|packet|radar-beta|radar|treemap|wardley-beta|wardley|isosequence(?:Diagram)?)\b/i
  @inferred_architecture ~r/^\s*(architecture-beta|c4\w*)/im

  @doc "Parses a spec markdown document into diagrams, declared flows and WHY sections."
  @spec parse(binary(), keyword()) :: {:ok, doc()}
  def parse(markdown, opts \\ []) when is_binary(markdown) do
    state =
      scan(
        String.split(markdown, "\n"),
        %{
          diagrams: [],
          flows: [],
          whys: [],
          heading: nil,
          fence: nil,
          why_lines: nil,
          why_heading: nil
        },
        1
      )

    {:ok,
     %{
       path: Keyword.get(opts, :path),
       diagrams: Enum.reverse(state.diagrams),
       flows: Enum.reverse(state.flows),
       whys: Enum.reverse(state.whys)
     }}
  end

  @doc "Validates a parsed doc or a markdown string; fails closed with structured findings."
  @spec validate(doc() | binary(), keyword()) :: {:ok, doc()} | {:error, [finding()]}
  def validate(doc, opts \\ [])
  def validate(%{diagrams: diagrams} = doc, _opts) when is_list(diagrams), do: check(doc)

  def validate(markdown, opts) when is_binary(markdown) do
    {:ok, doc} = parse(markdown, opts)
    check(doc)
  end

  @doc "Extracts the finding list from a `validate/2` result."
  @spec findings({:ok, doc()} | {:error, [finding()]}) :: [finding()]
  def findings({:ok, _doc}), do: []
  def findings({:error, findings}), do: findings

  @doc "Builds a schema-shaped record (schemas/spec_diagram.schema.json) for a diagram."
  @spec to_record(diagram(), keyword()) :: {:ok, map()} | {:error, atom()}
  def to_record(diagram, opts \\ []) do
    with {:ok, trace_id} <- fetch_opt(opts, :trace_id, :missing_trace_id),
         {:ok, path} <- fetch_opt(opts, :path, :missing_path),
         {:ok, title} <- fetch_opt([title: diagram.title], :title, :missing_title) do
      record = %{
        "kind" => Atom.to_string(diagram.kind),
        "title" => title,
        "mermaid" => diagram.mermaid,
        "source" => %{"path" => path, "line" => diagram.line},
        "trace_id" => trace_id
      }

      case Keyword.get(opts, :why) do
        nil -> {:ok, record}
        why -> {:ok, Map.put(record, "why", why)}
      end
    end
  end

  defp fetch_opt(opts, key, error) do
    case Keyword.get(opts, key) do
      value when is_binary(value) and value != "" -> {:ok, value}
      _ -> {:error, error}
    end
  end

  defp scan([], state, _line_no) do
    state = flush_why(state)

    case state.fence do
      nil -> state
      fence -> %{state | fence: nil, diagrams: [build_diagram(fence, false) | state.diagrams]}
    end
  end

  defp scan([line | rest], state, line_no) do
    scan(rest, step(line, line_no, state), line_no + 1)
  end

  defp step(line, line_no, %{fence: fence} = state) when not is_nil(fence) do
    if Regex.match?(@fence_close, line) do
      %{state | fence: nil, diagrams: [build_diagram(fence, true) | state.diagrams]}
    else
      %{state | fence: %{fence | body: fence.body ++ [{line_no, line}]}}
    end
  end

  defp step(line, line_no, state) do
    cond do
      Regex.match?(@fence_open, line) ->
        Map.put(state, :fence, %{line: line_no, heading: state.heading, body: []})

      matches = Regex.run(@heading, line) ->
        text = matches |> Enum.fetch!(2) |> String.replace(~r/\s+#+\s*$/, "")
        state = flush_why(state)
        state = %{state | heading: {text, line_no}}

        cond do
          flow = Regex.run(@flow_heading, text) ->
            %{state | flows: [%{name: Enum.fetch!(flow, 1), line: line_no} | state.flows]}

          Regex.match?(@why_heading, text) ->
            %{state | why_lines: [], why_heading: {text, line_no}}

          true ->
            state
        end

      true ->
        if state.why_lines != nil do
          %{state | why_lines: state.why_lines ++ [line]}
        else
          state
        end
    end
  end

  defp flush_why(%{why_lines: nil} = state), do: state

  defp flush_why(%{why_lines: lines, why_heading: {title, line}} = state) do
    body = lines |> Enum.join("\n") |> String.trim()

    %{
      state
      | why_lines: nil,
        why_heading: nil,
        whys: [%{title: title, body: body, line: line} | state.whys]
    }
  end

  defp build_diagram(%{line: line, heading: heading, body: body}, closed?) do
    mermaid = body |> Enum.map(fn {_l, text} -> text end) |> Enum.join("\n")

    content_line =
      Enum.find_value(body, fn {l, text} ->
        trimmed = String.trim(text)
        if trimmed != "" and not String.starts_with?(trimmed, "%%"), do: l
      end) || line

    {kind, title} = diagram_kind_title(heading, mermaid)

    %{
      kind: kind,
      title: title,
      mermaid: mermaid,
      line: line,
      content_line: content_line,
      closed?: closed?
    }
  end

  defp diagram_kind_title({text, _line}, mermaid) do
    lowered = String.downcase(text)

    cond do
      String.contains?(lowered, "macro") -> {:macro, text}
      String.contains?(lowered, "architecture") -> {:architecture, text}
      true -> {infer_kind(mermaid), text}
    end
  end

  defp diagram_kind_title(nil, mermaid), do: {infer_kind(mermaid), nil}

  defp infer_kind(mermaid) do
    if Regex.match?(@inferred_architecture, mermaid), do: :architecture, else: :flow
  end

  defp check(doc) do
    findings =
      Enum.flat_map(doc.diagrams, &diagram_findings(&1, doc.path)) ++ coverage_findings(doc)

    case findings do
      [] -> {:ok, doc}
      findings -> {:error, findings}
    end
  end

  defp diagram_findings(diagram, path) do
    body_empty? = String.trim(diagram.mermaid) == ""

    empty =
      if body_empty? do
        [finding(:empty_mermaid, "mermaid block is empty", path, diagram.line)]
      else
        []
      end

    malformed =
      if body_empty? or well_formed?(diagram) do
        []
      else
        [
          finding(
            :malformed_mermaid,
            "mermaid block does not start with a known diagram keyword",
            path,
            diagram.content_line
          )
        ]
      end

    unclosed =
      if diagram.closed? do
        []
      else
        [finding(:unclosed_fence, "mermaid fence is not closed", path, diagram.line)]
      end

    title =
      if diagram.title do
        []
      else
        [finding(:missing_title, "diagram has no heading title", path, diagram.line)]
      end

    empty ++ malformed ++ unclosed ++ title
  end

  defp well_formed?(diagram) do
    diagram.mermaid
    |> String.split("\n")
    |> Enum.map(&String.trim/1)
    |> Enum.reject(&(&1 == "" or String.starts_with?(&1, "%%")))
    |> case do
      [] -> true
      [first | _] -> Regex.match?(@mermaid_keyword, first)
    end
  end

  defp coverage_findings(doc) do
    valid =
      Enum.filter(doc.diagrams, fn d ->
        d.closed? and String.trim(d.mermaid) != "" and well_formed?(d)
      end)

    macro_findings =
      case Enum.filter(valid, &(&1.kind == :macro)) do
        [] ->
          [finding(:macro_missing, "no macro-flow diagram for the INTENT", doc.path, 1)]

        [_one] ->
          []

        [first, _second | _] ->
          [finding(:multiple_macro, "more than one macro-flow diagram", doc.path, first.line)]
      end

    arch_findings =
      case Enum.filter(valid, &(&1.kind == :architecture)) do
        [] -> [finding(:architecture_missing, "no architecture diagram", doc.path, 1)]
        _ -> []
      end

    flow_findings =
      Enum.flat_map(doc.flows, fn flow ->
        flows = Enum.filter(valid, &(&1.kind == :flow))

        if Enum.any?(flows, fn d -> d.title && title_covers?(d.title, flow.name) end) do
          []
        else
          [
            finding(
              :missing_flow,
              "flow #{inspect(flow.name)} has no concrete flow diagram",
              doc.path,
              flow.line
            )
          ]
        end
      end)

    why_findings =
      if Enum.any?(doc.whys, fn w -> String.trim(w.body) != "" end) do
        []
      else
        [finding(:missing_why, "no WHY/trade-offs block tied to the diagram(s)", doc.path, 1)]
      end

    macro_findings ++ arch_findings ++ flow_findings ++ why_findings
  end

  defp title_covers?(title, flow_name) do
    String.contains?(String.downcase(title), String.downcase(flow_name))
  end

  defp finding(code, message, path, line) do
    %{code: code, message: message, path: path, line: line}
  end
end
