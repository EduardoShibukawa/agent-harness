defmodule Workshop.Goal do
  @doc """
  Checks whether a final answer is complete (contains "DONE" when no verifier).

  ## Specs
  - SPEC-H71:AC-1
  """
  def is_complete?(final) do
    String.contains?(String.upcase(final), "DONE")
  end

  @doc """
  Runs the verifier command and returns {exit_code, tail_output}.

  ## Specs
  - SPEC-H71:AC-1
  """
  def run_verify(verify, workdir) do
    case verify do
      nil ->
        {nil, nil}

      _ ->
        {output, exit_code} =
          System.cmd("bash", ["-lc", verify], cd: workdir, stderr_to_stdout: true)

        tail = String.trim(String.slice(output, -2000, 2000))
        {exit_code, tail}
    end
  end

  @doc """
  Builds a feedback message from verify exit code and tail output.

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

  def build_feedback(_verify_exit, _verify_tail, _final) do
    "Continue. The goal is not marked DONE yet."
  end

  @doc """
  Determines completion status and verifier results from a final answer.

  Returns {complete?, verify_exit, verify_tail}.

  ## Specs
  - SPEC-H71:AC-1
  """
  def completion?(final, verify, workdir) do
    case verify do
      nil ->
        {is_complete?(final), nil, nil}

      _ ->
        {verify_exit, verify_tail} = run_verify(verify, workdir)
        {verify_exit == 0, verify_exit, verify_tail}
    end
  end
end
