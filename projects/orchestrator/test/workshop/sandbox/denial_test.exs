defmodule Workshop.Sandbox.DenialTest do
  use ExUnit.Case
  @moduletag :sandbox
  alias Workshop.Sandbox.{Host, OsProfile}
  @secret "hkit-t11-canary-secret"
  @direct [launcher: :direct]
  setup do
    tmp =
      Path.join(System.tmp_dir!(), "hkit_t11_#{:rand.bytes(4) |> Base.encode16(case: :lower)}")

    worktree = Path.join(tmp, "worktree")
    run_tmp = Path.join(tmp, "run")
    File.mkdir_p!(worktree)
    File.mkdir_p!(run_tmp)
    outside = Path.join(tmp, "outside.ex")
    File.write!(outside, "outside the worktree")
    ok_path = Path.join(worktree, "ok.txt")
    File.write!(ok_path, "ok")
    {:ok, socket} = :gen_tcp.listen(0, [:binary, active: false])
    {:ok, port} = :inet.port(socket)

    on_exit(fn ->
      :gen_tcp.close(socket)
      File.rm_rf!(tmp)
    end)

    %{
      tmp: tmp,
      worktree: worktree,
      run_tmp: run_tmp,
      outside: outside,
      ok_path: ok_path,
      port: port
    }
  end

  defp ctx(worktree) do
    %{
      worktree: worktree,
      actor: "t11",
      task_id: "t11",
      event_log: Workshop.State.EventLog,
      traceparent: nil,
      tracestate: nil
    }
  end

  defp sandboxed(prefix, shell, state) do
    System.cmd(hd(prefix), tl(prefix) ++ ["/bin/sh", "-c", shell],
      env: OsProfile.runner_env(state.run_tmp, ""),
      cd: state.run_tmp,
      stderr_to_stdout: true
    )
  end

  # Nested Seatbelt cannot apply here, so agent shells take the fail-closed branch;
  # the owner's plain terminal takes the real-denial branch. Both assert a property.
  defp check(script, shell, state, opts \\ []) do
    usable = OsProfile.seatbelt_usable?()
    IO.puts("[SPEC-H62:AC-5] branch=#{if usable, do: "seatbelt", else: "fail_closed"}")

    binary = Keyword.get(opts, :sandbox_bin, "/usr/bin/sandbox-exec")

    if usable and File.exists?(binary) do
      prefix =
        OsProfile.sandbox_command(opts, state.worktree, state.run_tmp, "/usr", "/usr", "/usr")

      {control_out, control_status} = sandboxed(prefix, "cat #{state.ok_path}", state)
      assert control_status == 0, "sandbox positive control failed: #{control_out}"

      assert String.contains?(control_out, "ok"),
             "sandbox positive control output: #{control_out}"

      {out, status} = sandboxed(prefix, shell, state)
      assert status != 0, "expected sandbox denial, got status 0: #{out}"
    else
      assert {:error, "SANDBOX_DENIED" <> _} = Host.run_script(script, ctx(state.worktree), opts)
    end
  end

  # SPEC-H62:AC-5 — a missing binary or a failed apply refuses before any script runs.
  for binary <- ["/no/such/sandbox-exec", "/usr/bin/sandbox-exec"] do
    @case_bin binary

    test "sandbox binary #{binary} denies or refuses", state do
      outside_write = "touch #{Path.join(state.tmp, "created_by_runner")}"

      check("cap(\"repo.read_file\", %{})", outside_write, state, sandbox_bin: @case_bin)
    end
  end

  # SPEC-H62:AC-5 — the default launcher is the OS sandbox; no implicit direct fallback.
  # SPEC-H66:AC-2 — sandbox/security recipe: OS sandbox denial and fail-closed.
  test "default launcher is the OS sandbox", state do
    result = Host.run_script("cap(\"repo.read_file\", %{})", ctx(state.worktree))

    if OsProfile.seatbelt_usable?() do
      assert {:ok, _} = result
    else
      assert {:error, "SANDBOX_DENIED" <> _} = result
    end
  end

  # SPEC-H62:AC-5 — a non-zero runner exit returns an error tuple, not a caller crash.
  test "non-zero runner exit returns an error tuple", state do
    assert {:error, "RUNNER_FAILED: status " <> _} =
             Host.run_script("raise \"intentional runner failure\"", ctx(state.worktree), @direct)
  end

  def shell_ssh(_state), do: "cat #{System.user_home!()}/.ssh/id_rsa"
  def shell_outside(state), do: "cat #{state.outside}"
  def shell_write(state), do: "touch #{Path.join(state.tmp, "created_by_runner")}"
  def shell_tcp(state), do: "exec 3<>/dev/tcp/127.0.0.1/#{state.port}"

  @denials [
    {"~/.ssh is unreadable", "cap(\"repo.read_file\", %{\"path\" => \"ssh\"})",
     &__MODULE__.shell_ssh/1},
    {"outside the worktree is unreadable",
     "cap(\"repo.read_file\", %{\"path\" => \"outside.ex\"})", &__MODULE__.shell_outside/1},
    {"writes outside tmp are denied", "cap(\"repo.read_file\", %{\"path\" => \"foo\"})",
     &__MODULE__.shell_write/1},
    {"localhost tcp is denied", "cap(\"repo.read_file\", %{\"path\" => \"foo\"})",
     &__MODULE__.shell_tcp/1}
  ]

  for {label, script, shell_fun} <- @denials do
    @case_script script
    @case_shell shell_fun

    # SPEC-H62:AC-5 — the OS sandbox denies the operation.
    test "#{label}", state do
      check(@case_script, @case_shell.(state), state)
    end
  end

  # SPEC-H62:AC-5 — a host secret never reaches the runner environment.
  test "host env secret is absent in runner", state do
    System.put_env("HKIT_T11_CANARY", @secret)
    on_exit(fn -> System.delete_env("HKIT_T11_CANARY") end)

    if OsProfile.seatbelt_usable?() do
      prefix =
        OsProfile.sandbox_command([], state.worktree, state.run_tmp, "/usr", "/usr", "/usr")

      env_args =
        Enum.map(OsProfile.runner_env(state.run_tmp, ""), fn {key, value} ->
          "#{key}=#{value}"
        end)

      {out, status} =
        System.cmd("/usr/bin/env", ["-i" | env_args ++ prefix ++ ["/usr/bin/env"]],
          cd: state.run_tmp,
          stderr_to_stdout: true
        )

      assert status == 0
      refute String.contains?(out, @secret)
    else
      assert {:error, "SANDBOX_DENIED" <> _} =
               Host.run_script("cap(\"repo.read_file\", %{})", ctx(state.worktree))
    end
  end
end
