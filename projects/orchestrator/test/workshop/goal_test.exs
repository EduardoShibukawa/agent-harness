defmodule Workshop.GoalTest do
  use ExUnit.Case, async: true
  alias Workshop.Goal

  # SPEC-H71:AC-1
  test "verify exit 0 -> complete" do
    final = "Here is the result DONE"
    {complete?, verify_exit, verify_tail} = Goal.completion?(final, nil, "/tmp")
    assert complete? == true
    assert verify_exit == nil
    assert verify_tail == nil
  end

  # SPEC-H71:AC-1
  test "verify exit non-zero -> not complete, feedback includes last verifier output" do
    final = "Here is the result"

    {complete?, verify_exit, verify_tail} =
      Goal.completion?(final, "echo fail; exit 1", "/tmp")

    refute complete?
    assert verify_exit != nil
    assert is_binary(verify_tail)
    assert String.contains?(verify_tail, "fail")
  end

  # SPEC-H71:AC-1 / AC-2
  test "no verify + final containing DONE -> complete; no DONE -> not complete" do
    # With DONE
    {complete?, _, _} = Goal.completion?("Task finished DONE", nil, "/tmp")
    assert complete? == true

    # Without DONE
    {complete?, _, _} = Goal.completion?("Task finished", nil, "/tmp")
    refute complete? == true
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

  test "build_feedback/2 returns failure message with exit and tail" do
    feedback = Goal.build_feedback(1, "some tail output")
    assert String.contains?(feedback, "exit 1")
    assert String.contains?(feedback, "some tail output")
  end

  test "build_feedback/3 returns default message when exit is not integer" do
    feedback = Goal.build_feedback(nil, nil, "final")
    assert String.contains?(feedback, "Continue. The goal is not marked DONE yet.")
  end
end
