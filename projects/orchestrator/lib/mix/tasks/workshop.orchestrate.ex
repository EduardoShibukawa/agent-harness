defmodule Mix.Tasks.Workshop.Orchestrate do
  use Mix.Task

  @shortdoc "Run the Workshop orchestrator on a prompt"

  def run(args) do
    {opts, _, _} =
      OptionParser.parse(args, strict: [prompt: :string, workdir: :string, model: :string])

    prompt = Keyword.get(opts, :prompt, "Say hello")
    workdir = Keyword.get(opts, :workdir, System.tmp_dir!())
    model = Keyword.get(opts, :model, "openai/gpt-4o-mini")

    # Start application (EventLog, etc.)
    {:ok, _} = Application.ensure_all_started(:workshop)

    {:ok, orch} = Workshop.Orchestrator.start_link(event_log: Workshop.State.EventLog)

    spec = %{prompt: prompt, workdir: workdir, model: model}
    cursor = length(Workshop.Orchestrator.inbox(0, orch))
    task_id = Workshop.Orchestrator.submit(spec, orch)
    IO.puts("Submitted #{task_id}")

    # Wait for completion via inbox
    msgs = Workshop.Orchestrator.wait_task(task_id, cursor, 300_000, orch)
    IO.puts("Inbox: #{inspect(msgs)}")
  end
end
