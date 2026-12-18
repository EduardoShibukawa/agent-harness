defmodule Workshop.Channel.RegistryTest do
  use ExUnit.Case

  alias Workshop.Channel.Registry

  @commit "0123456789abcdef0123456789abcdef01234567"

  defp request(overrides \\ %{}) do
    Map.merge(
      %{
        "kind" => "sandbox.denial_suite",
        "task_id" => "task_8a4456192a05",
        "commit" => @commit,
        "role" => "implementer"
      },
      overrides
    )
  end

  defp denied(changes) do
    assert {:error, :CHANNEL_JOB_DENIED, reason} = Registry.validate(request(changes))
    reason
  end

  defp nest(value, 1), do: value
  defp nest(value, depth), do: %{"wrapped" => nest(value, depth - 1)}

  # SPEC-H67:AC-1 — the closed registry has exactly one job kind, one error code.
  test "kinds/0 and error_codes/0 expose the V1 registry" do
    assert Map.keys(Registry.kinds()) == ["sandbox.denial_suite"]
    assert Registry.error_codes() == ["CHANNEL_JOB_DENIED"]
  end

  # SPEC-H67:AC-1 — a well-formed request normalises to the registry job.
  test "validate/1 accepts a valid request" do
    assert {:ok, result} = Registry.validate(request(%{"idempotency_key" => "once"}))

    assert %{
             kind: "sandbox.denial_suite",
             v: 1,
             task_id: "task_8a4456192a05",
             commit: @commit,
             role: :implementer,
             idempotency_key: "once"
           } = result

    assert result.job.scope == :exec
    assert result.job.allowed_roles == [:coordinator, :implementer, :verifier]
  end

  # SPEC-H67:AC-1 — unknown job kind and unknown role are denied.
  test "validate/1 denies an unknown kind and an unknown role" do
    assert denied(%{"kind" => "code_mode.run"}) =~ "unknown job kind"
    assert denied(%{"role" => "observer"}) =~ "unknown role"
  end

  # SPEC-H67:AC-1 — forbidden command fields are denied top-level and nested.
  test "validate/1 denies forbidden command keys anywhere" do
    for key <- ~w(cmd argv command env shell) do
      assert denied(%{key => "x"}) =~ "forbidden key"
    end

    assert denied(%{"opts" => %{"env" => %{"TOKEN" => "leak"}}}) =~ "forbidden key"
  end

  # SPEC-H67:AC-1 — structure errors are denied, never raised.
  test "validate/1 denies unknown, missing and non-map input" do
    assert denied(%{"extra" => 1}) =~ "unknown top-level key"
    assert denied(%{"kind" => nil}) =~ "job kind must be a string"
    assert denied(%{"task_id" => nil, "commit" => nil, "role" => nil}) =~ "task_id"

    for input <- [nil, "request", 42, [request()]] do
      assert {:error, :CHANNEL_JOB_DENIED, _} = Registry.validate(input)
    end
  end

  # SPEC-H67:AC-1 — malformed task_id and commit values are denied.
  test "validate/1 denies malformed task_id and commit" do
    for bad <- ["", "has space", String.duplicate("a", 65)] do
      assert denied(%{"task_id" => bad}) =~ "task_id"
    end

    for bad <- ["abc", "ABCDEF1", String.duplicate("f", 41)] do
      assert denied(%{"commit" => bad}) =~ "commit"
    end
  end

  # SPEC-H67:AC-1 — a non-string idempotency_key is denied.
  test "validate/1 denies a non-string idempotency_key" do
    assert denied(%{"idempotency_key" => 7}) =~ "idempotency_key"
  end

  # SPEC-H67:AC-1 — fixed-seed sweep of every forbidden key at depths 1..3.
  test "validate/1 denies forbidden keys at every nesting depth" do
    for key <- ~w(cmd argv command env shell), depth <- 1..3 do
      assert denied(%{"wrapped" => nest(%{key => "run"}, depth)}) =~ "forbidden key"
    end
  end

  # SPEC-H67:AC-1 — authorize/2 is deny-by-default per job kind and role.
  test "authorize/2 grants registry roles and denies the rest" do
    for role <- ~w(coordinator implementer verifier) do
      assert Registry.authorize("sandbox.denial_suite", role) == :ok
    end

    assert Registry.authorize("sandbox.denial_suite", "observer") ==
             {:error, :CHANNEL_JOB_DENIED}

    assert Registry.authorize("code_mode.run", "implementer") == {:error, :CHANNEL_JOB_DENIED}
  end
end
