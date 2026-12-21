defmodule Workshop.Agent.External do
  @moduledoc """
  Adapter for external agents (pi/codex) with the same interface as `Workshop.Agent`.

  Runs an external command in the worktree with a timeout, captures stdout/stderr
  and exit code, writes a run record, and returns the same result shape as
  `Workshop.Agent.run/2`. This keeps external agents compatible with the ADLC
  loop (SPEC-H68 AC-5).
  """

  @default_timeout_ms 120_000

  @spec run(String.t(), keyword()) :: {:ok, map()} | {:error, term()}
  def run(workdir, opts \\ []) do
    workdir = workdir || System.tmp_dir!()
    File.mkdir_p!(workdir)

    command = Keyword.get(opts, :command, "pi")
    prompt = Keyword.get(opts, :prompt)

    args =
      case Keyword.get(opts, :args) do
        nil ->
          if prompt,
            do: ["-p", prompt, "--no-session"],
            else: ["-p", "Complete the requested task.", "--no-session"]

        provided ->
          provided
      end

    timeout_ms = Keyword.get(opts, :timeout_ms) || @default_timeout_ms
    trace_id = "ext_" <> Base.encode16(:crypto.strong_rand_bytes(8), case: :lower)

    task = Task.async(fn -> System.cmd(command, args, cd: workdir, stderr_to_stdout: true) end)

    started_at = System.monotonic_time(:millisecond)

    result =
      case Task.yield(task, timeout_ms) do
        {:ok, {out, 0}} ->
          {:ok, %{output: out, trace_id: trace_id, steps: 0, exit_code: 0}}

        {:ok, {out, code}} ->
          {:error, {:exit, code, out}}

        nil ->
          Task.shutdown(task, :brutal_kill)
          {:error, :timeout}
      end

    duration_ms = System.monotonic_time(:millisecond) - started_at

    error =
      case result do
        {:ok, _} -> nil
        {:error, reason} -> inspect(reason)
      end

    record = %{
      trace_id: trace_id,
      task_id: Keyword.get(opts, :task_id, "external_run"),
      model: command,
      steps: 0,
      status: if(match?({:ok, _}, result), do: "ok", else: "error"),
      forced_final: false,
      tools: [],
      final_length: 0,
      error: error,
      input_tokens: 0,
      output_tokens: 0,
      total_tokens: 0,
      duration_ms: duration_ms,
      timestamp: DateTime.utc_now() |> DateTime.to_iso8601()
    }

    record_path = Keyword.get(opts, :record_path, Path.join(workdir, ".storage/agent_runs.jsonl"))
    File.mkdir_p!(Path.dirname(record_path))
    File.write!(record_path, JSON.encode!(record) <> "\n", [:append])

    result
  end
end
