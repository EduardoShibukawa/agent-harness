defmodule Workshop.Goal do
  @done_marker "DONE"

  @doc """
  Checks whether a final answer is complete.

  Completion requires an explicit marker: the last non-empty line of the final
  answer must be exactly `DONE` (case sensitive). Substring matches such as
  "NOT DONE" or "done yet?" do NOT count.

  ## Specs
  - SPEC-H71:AC-1
  """
  def is_complete?(final) when is_binary(final) do
    final
    |> String.split("\n", trim: true)
    |> List.last()
    |> case do
      nil -> false
      line -> String.trim(line) == @done_marker
    end
  end

  def is_complete?(_), do: false

  @doc """
  Runs the verifier command and returns {exit_code, tail_output}.

  ## Specs
  - SPEC-H71:AC-1
  """
  def run_verify(nil, _workdir), do: {nil, nil}

  def run_verify(verify, workdir) do
    {output, exit_code} =
      System.cmd("bash", ["-lc", verify], cd: workdir, stderr_to_stdout: true)

    tail = String.trim(String.slice(output, -2000, 2000))
    {exit_code, tail}
  end

  @doc """
  Builds a feedback message from verify exit code and tail output.

  When the verify exit is not an integer (no verifier configured or the
  verifier has not run yet), the no-verify fallback message is used.

  ## Specs
  - SPEC-H71:AC-3
  """
  def build_feedback(verify_exit, verify_tail) when is_integer(verify_exit) do
    """
    Verification failed (exit #{verify_exit}). Last output:
    #{verify_tail}
    Fix the failure and continue. Do not stop until verification passes.
    """
  end

  def build_feedback(_verify_exit, _verify_tail) do
    "Continue. The goal is not marked DONE yet."
  end

  @doc """
  Builds a feedback message after `Workshop.Agent.turn` returned an error.

  - `:step_limit` -> feeds back so the model can recover with fewer, larger steps.
  - provider errors (`:rate_limited`, `:auth`, `:not_found`, `:transport`,
    `:no_answer`) -> returns `nil` meaning no model feedback should be sent
    (the model did not run).
  """
  def build_error_feedback(%{kind: :step_limit} = reason) do
    "You hit the step limit: #{reason.message}. " <>
      "Summarize progress briefly, then continue with fewer, larger steps."
  end

  def build_error_feedback(%{kind: kind})
      when kind in [:rate_limited, :auth, :not_found, :transport, :no_answer] do
    nil
  end

  def build_error_feedback(reason) do
    "You hit the step limit or an error: #{inspect(reason)}. " <>
      "Summarize progress briefly, then continue with fewer, larger steps."
  end

  @doc """
  Determines completion status and verifier results from a final answer.

  Returns {complete?, verify_exit, verify_tail}.

  With a verifier, verify exit 0 is authoritative and the model cannot
  override a failing verifier (SPEC-H71:AC-4). Without a verifier, the
  explicit DONE marker on the last line is required.
  """
  def completion?(final, nil, _workdir) do
    {is_complete?(final), nil, nil}
  end

  def completion?(_final, verify, workdir) do
    {verify_exit, verify_tail} = run_verify(verify, workdir)
    {verify_exit == 0, verify_exit, verify_tail}
  end

  @doc """
  Path of the persisted goal state file for a workdir.
  """
  def state_path(workdir), do: Path.join([workdir, ".storage", "goal.json"])

  @doc """
  Reads the goal state file. Returns {:ok, map} or :error when missing or invalid.
  """
  def read_state(workdir) do
    with {:ok, content} <- File.read(state_path(workdir)),
         {:ok, state} when is_map(state) <- JSON.decode(content) do
      {:ok, state}
    else
      _ -> :error
    end
  end
end
