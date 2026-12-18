defmodule Mix.Tasks.Workshop.Answer do
  @moduledoc """
  mix workshop.answer <escalation_id> resume|close [--actor <name>]
  mix workshop.answer --merged <sha> --task-id <id> --actor <name>

  Records a human escalation answer, or a human merge. `merge.recorded` exists only through
  this human command; the workshop never auto-merges (SPEC-H62 §5, SPEC-H65).
  """
  use Mix.Task
  @requirements ["app.start"]
  @shortdoc "Record a human escalation answer or a human merge"

  alias Workshop.Escalation.Queue
  alias Workshop.State.EventLog

  @impl Mix.Task
  def run(args) do
    switches = [actor: :string, task_id: :string, merged: :string]
    {opts, positional, _invalid} = OptionParser.parse(args, strict: switches)

    result =
      case {opts[:merged], positional} do
        {nil, [escalation_id, answer]} -> answer(escalation_id, answer, opts[:actor] || "owner")
        {sha, []} when is_binary(sha) -> record_merge(sha, opts[:task_id], opts[:actor])
        _ -> {:error, :usage}
      end

    case result do
      {:ok, recorded} -> IO.puts("recorded: #{inspect(recorded)}")
      {:error, reason} -> Mix.raise("workshop.answer failed: #{inspect(reason)}")
    end
  end

  @doc "Records a human resume|close answer through the bounded escalation queue."
  @spec answer(String.t(), String.t(), String.t(), atom() | pid()) ::
          {:ok, :resume | :close} | {:error, term()}
  def answer(escalation_id, answer, actor, event_log \\ EventLog) do
    Queue.answer(event_log, escalation_id, answer, %{actor: actor})
  end

  @doc "Records a human merge of `git_sha`; requires a human actor and a task id."
  @spec record_merge(String.t(), String.t() | nil, String.t() | nil, atom() | pid()) ::
          {:ok, map()} | {:error, :actor_required | :task_id_required | term()}
  def record_merge(git_sha, task_id, actor, event_log \\ EventLog) do
    cond do
      actor in [nil, ""] ->
        {:error, :actor_required}

      task_id in [nil, ""] ->
        {:error, :task_id_required}

      true ->
        stream_id = "task:" <> task_id
        payload = %{task_id: task_id, git_sha: git_sha, actor: actor, auto_merge: false}

        with {:ok, events} <- EventLog.read_stream(stream_id, event_log) do
          EventLog.append(
            stream_id,
            length(events),
            "merge.recorded",
            payload,
            %{actor: actor},
            event_log
          )
        end
    end
  end
end
