defmodule Workshop.Sandbox.ScriptPolicyTest do
  use ExUnit.Case

  alias Workshop.Sandbox.ScriptPolicy

  # SPEC-H62:AC-5 — valid script with cap/2 passes validation
  test "valid: simple cap call" do
    source = "cap(\"repo.read_file\", %{\"path\" => \"foo.ex\"})"
    assert {:ok, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — valid script with pipe and Enum
  test "valid: pipe with Enum.map" do
    source = "[1, 2, 3] |> Enum.map(&(&1 * 2))"
    assert {:ok, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — valid script with Map and String
  test "valid: Map and String ops" do
    source = "%{\"a\" => 1} |> Map.get(\"a\") |> String.duplicate(3)"
    assert {:ok, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — valid script with List ops
  test "valid: List ops" do
    source = "[1, 2, 3] |> List.first() |> Kernel.+(10)"
    assert {:ok, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — valid script with multiple cap calls
  test "valid: multiple cap calls" do
    source = """
    cap("repo.read_file", %{"path" => "a.ex"})
    cap("repo.search", %{"query" => "def", "max_results" => 5})
    """

    assert {:ok, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — File.read! rejected
  test "rejected: File.read!" do
    source = "File.read!(\"foo.ex\")"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — System.cmd rejected
  test "rejected: System.cmd" do
    source = "System.cmd(\"ls\", [\"-la\"])"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — :os.cmd rejected
  test "rejected: :os.cmd" do
    source = ":os.cmd(\"ls\")"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — apply rejected
  test "rejected: apply" do
    source = "apply(Enum, :map, [[1, 2], fn x -> x * 2 end])"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — spawn rejected
  test "rejected: spawn" do
    source = "spawn(fn -> 1 end)"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — send rejected
  test "rejected: send" do
    source = "send(self(), :msg)"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — receive rejected
  test "rejected: receive" do
    source = "receive do: :msg -> :ok end"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — Code.eval_string rejected
  test "rejected: Code.eval_string" do
    source = "Code.eval_string(\"1 + 1\")"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — module attributes rejected
  test "rejected: module attribute" do
    source = "@foo 1"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — dynamic atom creation rejected
  test "rejected: dynamic atom" do
    source = "String.to_atom(\"foo\")"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — :erlang.* rejected
  test "rejected: :erlang.spawn" do
    source = ":erlang.spawn(fn -> 1 end)"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — Port rejected
  test "rejected: Port.open" do
    source = "Port.open({:spawn, \"echo hi\"}, [])"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — anonymous functions rejected
  test "rejected: anonymous fn" do
    source = "fn x -> x + 1 end"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — quote/unquote rejected
  test "rejected: quote" do
    source = "quote do: 1 + 1"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — structs rejected (structs are %StructName{...}, not map literals)
  test "rejected: struct" do
    source = "%MyStruct{a: 1}"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — module definitions rejected
  test "rejected: defmodule" do
    source = "defmodule Foo do end"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — function definitions rejected
  test "rejected: def" do
    source = "def foo, do: 1"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — alias/require/import/use rejected
  test "rejected: alias" do
    source = "alias Foo.Bar"
    assert {:error, _} = ScriptPolicy.validate(source)
  end

  # SPEC-H62:AC-5 — parse error on invalid syntax
  test "rejected: invalid syntax" do
    source = "1 +"
    assert {:error, "parse failed: invalid syntax"} = ScriptPolicy.validate(source)
  end

  # Property-like: fixed-seed random valid expressions all pass
  # (uses deterministic seed, small set of valid combos)
  test "property: fixed seed valid combos" do
    valid_exprs = [
      "1 + 2",
      "\"hello\" <> \"world\"",
      "[1, 2] ++ [3]",
      "Enum.map([1,2], &(&1 * 2))",
      "String.upcase(\"foo\")",
      "List.first([1,2,3])",
      "Map.get(%{\"a\" => 1}, \"a\")"
    ]

    Enum.each(valid_exprs, fn expr ->
      assert {:ok, _} = ScriptPolicy.validate(expr), "failed for: #{expr}"
    end)
  end
end
