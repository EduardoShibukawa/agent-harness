defmodule Mix.Tasks.Workshop.Agent.Trace do
  use Mix.Task

  @shortdoc "Print a readable summary of an agent trace file"

  def run(args) do
    {opts, _, _} = OptionParser.parse(args, strict: [path: :string])

    path =
      Keyword.get(opts, :path) ||
        Mix.raise("usage: mix workshop.agent.trace --path <trace.json>")

    data = path |> File.read!() |> JSON.decode!()
    spans = extract_spans(data)
    print_summary(spans)
  end

  defp extract_spans(data) do
    data
    |> Map.get("resourceSpans", [])
    |> Enum.flat_map(fn rs -> Map.get(rs, "scopeSpans", []) end)
    |> Enum.flat_map(fn ss -> Map.get(ss, "spans", []) end)
  end

  defp print_summary(spans) do
    chats = Enum.count(spans, &(&1["name"] == "gen_ai.chat"))
    tools = Enum.count(spans, &String.starts_with?(&1["name"] || "", "gen_ai.tool."))
    errors = Enum.count(spans, &(status_code(&1) == 2))

    Mix.shell().info("spans=#{length(spans)} chats=#{chats} tools=#{tools} errors=#{errors}")

    Enum.each(spans, &print_span/1)
  end

  defp print_span(span) do
    attrs = attributes(span)
    name = span["name"] || "?"
    status = status_code(span)
    extras = span_extras(name, attrs)
    Mix.shell().info("#{name} status=#{status}#{extras}")
  end

  defp span_extras("agent.run", attrs) do
    " steps=#{attrs["workshop.agent.steps"]} model=#{attrs["workshop.agent.model"]} " <>
      "status=#{attrs["workshop.agent.status"]} forced=#{attrs["workshop.agent.forced_final"]} " <>
      "final_len=#{attrs["workshop.agent.final_length"]} error=#{attrs["workshop.agent.error"]}"
  end

  defp span_extras("gen_ai.chat", attrs) do
    " finish=#{attrs["gen_ai.response.finish_reason"]} tool_calls=#{attrs["workshop.agent.tool_calls"]} " <>
      "content_len=#{attrs["gen_ai.response.content_length"]}"
  end

  defp span_extras("gen_ai.tool." <> _, attrs) do
    " tool=#{attrs["gen_ai.tool.name"]} ok=#{attrs["workshop.tool.ok"]} " <>
      "args=#{attrs["workshop.tool.arguments"]} result=#{attrs["workshop.tool.result_preview"]}"
  end

  defp span_extras(_name, _attrs), do: ""

  defp status_code(span) do
    get_in(span, ["status", "code"]) || 0
  end

  defp attributes(span) do
    span
    |> Map.get("attributes", [])
    |> Enum.reduce(%{}, fn attr, acc ->
      Map.put(acc, attr["key"], attr_value(attr["value"]))
    end)
  end

  defp attr_value(value) when is_map(value) do
    value
    |> Map.values()
    |> List.first()
  end

  defp attr_value(value), do: value
end
