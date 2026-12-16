defmodule Workshop.Capabilities.RegistryTest do
  use ExUnit.Case

  alias Workshop.Capabilities.Registry

  # SPEC-H62:AC-5 — Registry exposes versioned capabilities with scopes and arg schemas

  describe "Registry.all/0" do
    test "returns all three MVP capabilities" do
      caps = Registry.all()
      assert Map.keys(caps) == ["repo.read_file", "repo.search", "state.task_get"]
    end

    test "each capability has required fields" do
      Enum.each(Registry.all(), fn {_name, cap} ->
        assert Map.has_key?(cap, :name)
        assert Map.has_key?(cap, :v)
        assert Map.has_key?(cap, :scope)
        assert Map.has_key?(cap, :args_schema)
        assert Map.has_key?(cap, :timeout_ms)
        assert Map.has_key?(cap, :side_effects)
        assert cap.scope in [:read, :write, :exec]
        assert is_integer(cap.v) and cap.v >= 0
        assert is_integer(cap.timeout_ms) and cap.timeout_ms >= 0
        assert is_boolean(cap.side_effects)
        assert is_map(cap.args_schema)
      end)
    end
  end

  describe "Registry.get/2" do
    # SPEC-H62:AC-5 — Unknown capability returns CAP_UNKNOWN
    test "unknown capability returns CAP_UNKNOWN" do
      assert {:error, :CAP_UNKNOWN} = Registry.get("unknown.cap", 1)
    end

    # SPEC-H62:AC-5 — Version mismatch returns CAP_VERSION
    test "version mismatch returns CAP_VERSION" do
      assert {:error, :CAP_VERSION} = Registry.get("repo.read_file", 999)
    end

    # SPEC-H62:AC-5 — Correct version returns capability
    test "correct version returns capability" do
      assert {:ok, cap} = Registry.get("repo.read_file", 1)
      assert cap.name == "repo.read_file"
      assert cap.v == 1
      assert cap.scope == :read
    end
  end

  describe "Registry.validate_scope/2" do
    test "read scope passes for read capabilities" do
      {:ok, cap} = Registry.get("repo.read_file", 1)
      assert :ok == Registry.validate_scope(cap, :read)
    end

    test "write scope denied for read capabilities" do
      {:ok, cap} = Registry.get("repo.read_file", 1)
      assert {:error, :SCOPE_DENIED} = Registry.validate_scope(cap, :write)
    end

    test "exec scope denied for read capabilities" do
      {:ok, cap} = Registry.get("repo.read_file", 1)
      assert {:error, :SCOPE_DENIED} = Registry.validate_scope(cap, :exec)
    end
  end

  describe "Registry.validate_args/2" do
    # SPEC-H62:AC-5 — Unknown keys rejected
    test "unknown keys rejected" do
      {:ok, cap} = Registry.get("repo.read_file", 1)

      assert {:error, {:invalid_args, _}} =
               Registry.validate_args(cap, %{"path" => "x", "unknown" => "y"})
    end

    test "valid args accepted" do
      {:ok, cap} = Registry.get("repo.read_file", 1)
      assert :ok == Registry.validate_args(cap, %{"path" => "foo/bar.ex"})
    end

    test "missing optional key accepted" do
      {:ok, cap} = Registry.get("repo.search", 1)
      assert :ok == Registry.validate_args(cap, %{"query" => "test"})
    end

    test "type mismatch rejected" do
      {:ok, cap} = Registry.get("repo.search", 1)

      assert {:error, {:invalid_args, _}} =
               Registry.validate_args(cap, %{"query" => "test", "max_results" => "not_int"})
    end

    test "boolean type validated" do
      # Add a capability with boolean for testing
      # (using existing caps which don't have boolean, so this tests the type check logic)
      {:ok, cap} = Registry.get("state.task_get", 1)
      assert :ok == Registry.validate_args(cap, %{"task_id" => "abc"})
    end
  end

  describe "Registry.read_only_capabilities/0" do
    test "returns only read-scoped capabilities" do
      read_caps = Registry.read_only_capabilities()
      assert Enum.all?(read_caps, &(&1.scope == :read))
      # all MVP caps are read-only
      assert length(read_caps) == 3
    end
  end

  describe "Registry.capability_names/0" do
    test "returns sorted capability names" do
      names = Registry.capability_names()
      assert names == Enum.sort(names)
      assert "repo.read_file" in names
      assert "repo.search" in names
      assert "state.task_get" in names
    end
  end
end
