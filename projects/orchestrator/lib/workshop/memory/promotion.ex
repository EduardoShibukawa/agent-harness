defmodule Workshop.Memory.Promotion do
  @moduledoc "Self-improvement: analyze session memory, promote learnings to project/user."

  alias Workshop.Memory

  @spec analyze([map()]) :: %{good: [map()], bad: [map()], actions: [String.t()]}
  def analyze(memories) when is_list(memories) do
    good = Enum.filter(memories, fn m -> Map.get(m, :status, Map.get(m, "status")) == "good" end)
    bad = Enum.filter(memories, fn m -> Map.get(m, :status, Map.get(m, "status")) == "bad" end)

    actions =
      good
      |> Enum.map(fn m -> "promote: #{Map.get(m, :title, Map.get(m, "title", "untitled"))}" end)

    %{good: good, bad: bad, actions: actions}
  end

  @spec promote(map(), atom(), module()) :: :ok
  def promote(analysis, target_scope, backend \\ Memory.Storage.FileBackend)
      when is_map(analysis) do
    Enum.each(analysis.actions, fn action ->
      Memory.store(
        target_scope,
        "promoted-" <> Integer.to_string(:erlang.unique_integer([:positive])),
        %{
          type: "learning",
          title: action,
          description: action,
          resource: "promotion",
          tags: ["promoted"],
          timestamp: DateTime.utc_now() |> DateTime.to_iso8601(),
          scope: to_string(target_scope),
          trace_id: nil,
          status: "active",
          generated: "promotion",
          body: action
        },
        backend
      )
    end)

    :ok
  end
end

EOF
