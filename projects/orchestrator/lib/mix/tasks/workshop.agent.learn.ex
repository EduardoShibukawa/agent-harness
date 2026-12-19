defmodule Mix.Tasks.Workshop.Agent.Learn do
  use Mix.Task

  @shortdoc "Summarize built-in agent runs for monitoring and learning"

  def run(args) do
    {opts, _, _} = OptionParser.parse(args, strict: [path: :string, workdir: :string])

    path =
      Keyword.get(opts, :path) ||
        Path.join(Keyword.get(opts, :workdir, "."), ".storage/agent_runs.jsonl")

    summary = Workshop.Agent.learn(path)
    Mix.shell().info(JSON.encode!(summary))
  end
end
