defmodule Mix.Tasks.Workshop.Agent do
  use Mix.Task

  @shortdoc "Run the built-in or an external Workshop.Agent on a workdir"

  @moduledoc """
  Runs an agent on a workdir.

      mix workshop.agent --workdir PATH [--prompt TEXT] [--model MODEL]
      mix workshop.agent --workdir PATH --agent external [--command pi]
  """

  def run(args) do
    {opts, _, _} =
      OptionParser.parse(args,
        strict: [
          workdir: :string,
          prompt: :string,
          model: :string,
          agent: :string,
          command: :string,
          base: :string,
          key: :string
        ]
      )

    workdir = Keyword.get(opts, :workdir, File.cwd!())
    agent = Keyword.get(opts, :agent, "built-in")

    case agent do
      "external" ->
        command = Keyword.get(opts, :command, "pi")
        prompt = Keyword.get(opts, :prompt)

        case Workshop.Agent.External.run(workdir,
               command: command,
               prompt: prompt,
               timeout_ms: 120_000
             ) do
          {:ok, res} ->
            Mix.shell().info("External agent finished: #{inspect(res)}")

          {:error, reason} ->
            Mix.shell().error("External agent failed: #{inspect(reason)}")
            System.halt(1)
        end

      _ ->
        prompt = Keyword.get(opts, :prompt)
        model = Keyword.get(opts, :model, "openai/gpt-4o-mini")
        extra = if prompt, do: [prompt: prompt], else: []
        extra = extra ++ [model: model]

        extra =
          case Keyword.get(opts, :base) do
            nil -> extra
            b -> extra ++ [base: b]
          end

        extra =
          case Keyword.get(opts, :key) do
            nil -> extra
            k -> extra ++ [key: k]
          end

        case Workshop.Agent.run(workdir, extra) do
          {:ok, res} ->
            Mix.shell().info("Agent finished: #{res.output}")
            Mix.shell().info("Trace: #{res.trace_path}")

          {:error, reason} ->
            Mix.shell().error("Agent failed: #{inspect(reason)}")
            System.halt(1)
        end
    end
  end
end
