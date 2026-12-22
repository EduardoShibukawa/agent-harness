defmodule Workshop.GoalTest do
  use ExUnit.Case, async: true
  alias Workshop.Goal

  # SPEC-H71:AC-1
  test "verify exit 0 -> complete even if model does not say DONE" do
    final = "Here is the result, no marker"
    {complete?, verify_exit, verify_tail} = Goal.completion?(final, "true", "/tmp")
    assert complete? == true
    assert verify_exit == 0
    assert verify_tail == ""
  end

  # SPEC-H71:AC-1
  test "verify exit non-zero -> not complete even if model says DONE, feedback includes tail" do
    final = "Here is the result\nDONE"

    {complete?, verify_exit, verify_tail} =
      Goal.completion?(final, "echo fail; exit 1", "/tmp")

    refute complete?
    assert verify_exit != nil
    assert is_binary(verify_tail)
    assert String.contains?(verify_tail, "fail")
  end

  # SPEC-H71:AC-1
  test "no verify + DONE as last line -> complete; otherwise not complete" do
    # DONE as its own last line
    {complete?, _, _} = Goal.completion?("Task finished\nDONE", nil, "/tmp")
    assert complete? == true

    # DONE with trailing whitespace
    {complete?, _, _} = Goal.completion?("Task finished\nDONE  ", nil, "/tmp")
    assert complete? == true

    # DONE buried mid-answer is not a marker
    {complete?, _, _} = Goal.completion?("Task finished DONE\nMore work remains", nil, "/tmp")
    refute complete?

    # no marker at all
    {complete?, _, _} = Goal.completion?("Task finished", nil, "/tmp")
    refute complete?
  end

  test "is_complete?/1 requires explicit DONE marker on the last line" do
    assert Goal.is_complete?("work\nDONE")
    refute Goal.is_complete?("NOT DONE")
    refute Goal.is_complete?("done yet?")
    refute Goal.is_complete?("Almost there\nNot done yet")
    refute Goal.is_complete?("")
    refute Goal.is_complete?(nil)
  end

  # SPEC-H71:AC-1
  test "completion? returns correct verify_exit and verify_tail from verifier" do
    final = "Some output"

    {complete?, verify_exit, verify_tail} =
      Goal.completion?(final, "echo test-output; exit 0", "/tmp")

    assert verify_exit == 0
    assert verify_tail == "test-output"
    # exit 0 means verifier passed -> complete
    assert complete?
  end

  test "build_feedback/2 with integer exit returns failure message with exit and tail" do
    feedback = Goal.build_feedback(1, "some tail output")
    assert String.contains?(feedback, "exit 1")
    assert String.contains?(feedback, "some tail output")
  end

  test "build_feedback/2 with non-integer exit returns the no-verify message" do
    # This used to raise FunctionClauseError.
    feedback = Goal.build_feedback(nil, nil)
    assert String.contains?(feedback, "Continue. The goal is not marked DONE yet.")

    feedback = Goal.build_feedback("nope", "tail")
    assert String.contains?(feedback, "Continue. The goal is not marked DONE yet.")
  end

  test "build_error_feedback/1 explains the error and how to continue" do
    feedback = Goal.build_error_feedback("no final answer")
    assert String.contains?(feedback, "no final answer")
    assert String.contains?(feedback, "Summarize progress briefly")
    assert String.contains?(feedback, "fewer, larger steps")
  end

  test "state_path/1 and read_state/1 round-trip" do
    dir = Path.join(System.tmp_dir!(), "goal_state_test_#{:rand.uniform(1_000_000)}")
    File.mkdir_p!(Path.join(dir, ".storage"))
    on_exit(fn -> File.rm_rf!(dir) end)

    assert :error = Goal.read_state(dir)

    path = Goal.state_path(dir)
    assert path == Path.join([dir, ".storage", "goal.json"])

    state = %{"goal" => "g", "turn" => 3, "max_turns" => 5}
    File.write!(path, JSON.encode!(state))

    assert {:ok, %{"goal" => "g", "turn" => 3, "max_turns" => 5}} = Goal.read_state(dir)
  end
end
