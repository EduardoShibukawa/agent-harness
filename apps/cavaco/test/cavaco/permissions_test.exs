defmodule Cavaco.PermissionsTest do
  use ExUnit.Case, async: true

  alias Cavaco.Permissions

  defp rule(action, tool, args \\ nil), do: %{action: action, tool: tool, args: args}

  # SPEC-H73:AC-1 — ordered rules, last match wins.
  test "last matching rule wins" do
    rules = [rule(:allow, "read_file"), rule(:deny, "read_file")]

    assert Permissions.decide("read_file", %{}, rules: rules) ==
             {:deny, "rule 1 (deny) matches \"read_file\""}
  end

  test "first rule applies when it is the only match" do
    rules = [rule(:allow, "read_file"), rule(:deny, "write_file")]

    assert Permissions.decide("read_file", %{}, rules: rules) ==
             {:allow, "rule 0 (allow) matches \"read_file\""}
  end

  test "tool patterns support * globs" do
    rules = [rule(:deny, "fs_*")]

    assert {:deny, _reason} = Permissions.decide("fs_write", %{}, rules: rules)
    # No rule matches read_file: default mode asks.
    assert {:ask, _reason} = Permissions.decide("read_file", %{}, rules: rules)
  end

  test "args patterns match as subsets" do
    rules = [rule(:deny, "read_file", %{"path" => "/etc/passwd"})]

    assert {:deny, _reason} =
             Permissions.decide("read_file", %{"path" => "/etc/passwd"}, rules: rules)

    assert {:ask, _reason} = Permissions.decide("read_file", %{"path" => "/tmp/x"}, rules: rules)
  end

  # SPEC-H73:AC-1 — default deny for destructive tools.
  test "destructive tools are denied by default" do
    for tool <- ~w(bash exec run_shell rm delete_file write_file) do
      assert {:deny, reason} = Permissions.decide(tool, %{})
      assert reason =~ "default deny"
    end
  end

  test "non-destructive tools ask by default with no rules" do
    assert {:ask, reason} = Permissions.decide("read_file", %{})
    assert reason =~ "no rule matched"
  end

  test "destructive?/1 reflects the default list" do
    assert Permissions.destructive?("bash")
    refute Permissions.destructive?("read_file")
  end

  # SPEC-H73:AC-1 — all five modes.
  test "mode :bypass allows everything, even destructive tools" do
    assert {:allow, reason} = Permissions.decide("bash", %{}, mode: :bypass)
    assert reason =~ "bypass"
  end

  test "mode :plan denies destructive tools even when a rule allows them" do
    rules = [rule(:allow, "bash")]

    assert {:deny, reason} = Permissions.decide("bash", %{}, mode: :plan, rules: rules)
    assert reason =~ "plan"
    assert {:allow, _reason} = Permissions.decide("read_file", %{}, mode: :plan, rules: rules)
  end

  test "mode :default asks for non-destructive tools with no rule" do
    assert {:ask, _reason} = Permissions.decide("read_file", %{}, mode: :default)
  end

  test "mode :accept_edits allows non-destructive tools with no rule" do
    assert {:allow, reason} = Permissions.decide("read_file", %{}, mode: :accept_edits)
    assert reason =~ "no rule matched"
  end

  test "mode :auto allows non-destructive tools with no rule" do
    assert {:allow, _reason} = Permissions.decide("read_file", %{}, mode: :auto)
  end

  test "modes/0 lists exactly the five modes" do
    assert Permissions.modes() == [:default, :accept_edits, :plan, :auto, :bypass]
  end

  test "custom destructive tools override the default list" do
    # Without a rule, a custom destructive tool is denied by default.
    assert {:deny, reason} = Permissions.decide("deploy", %{}, destructive_tools: ["deploy"])
    assert reason =~ "default deny"

    # An explicit allow rule still wins over the default.
    rules = [rule(:allow, "deploy")]

    assert {:allow, _reason} =
             Permissions.decide("deploy", %{}, rules: rules, destructive_tools: ["deploy"])
  end
end
