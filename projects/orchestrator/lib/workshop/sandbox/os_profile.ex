defmodule Workshop.Sandbox.OsProfile do
  @moduledoc """
  Selects and describes the OS sandbox for the code-mode runner.

  macOS: Seatbelt (`sandbox-exec`) applies a deny-default profile. It blocks reads
  outside the allowlisted paths (the real `~/.ssh` is unreadable), writes outside the
  per-run tmp dir, and all network access. It has no memory cgroups; `ulimit -v`/`-t`
  in the launcher are the only resource limits. Linux: bubblewrap with `--unshare-net`,
  read-only binds and a tmpfs `/tmp`. Agent shells are themselves sandboxed: nested
  deny-default profiles abort (134) or fail with `sandbox_apply: Operation not permitted`,
  while permissive probes can still succeed, so `seatbelt_usable?/0` probes with a
  deny-default profile. The owner/verifier runs the denial tests in a non-nested shell
  (Orca terminal or plain terminal) for real denials; agent shells prove fail-closed
  (SANDBOX_DENIED, never an unsandboxed run).
  `launcher: :direct` exists only in the test build (compile-time) for protocol tests;
  production always uses the OS sandbox.
  """

  @probe_profile "(version 1)(deny default)(allow process-exec)(allow file-read* (literal \"/\"))(allow file-read* (subpath \"/bin\"))(allow file-read* (subpath \"/usr\"))(allow file-read* (subpath \"/System\"))"
  @macos_binary "/usr/bin/sandbox-exec"
  @linux_binary "/usr/bin/bwrap"

  @spec os() :: :macos | :linux | atom()
  def os do
    case :os.type() do
      {:unix, :darwin} -> :macos
      {:unix, :linux} -> :linux
      other -> other
    end
  end

  @spec binary(keyword()) :: String.t()
  def binary(opts) do
    case Keyword.get(opts, :sandbox_bin) do
      nil -> default_binary()
      value -> value
    end
  end

  defp default_binary do
    case os() do
      :macos -> @macos_binary
      :linux -> @linux_binary
      _ -> @macos_binary
    end
  end

  @spec available?(String.t()) :: boolean()
  def available?(binary), do: is_binary(binary) and File.exists?(binary)

  @spec profile_path() :: String.t()
  def profile_path, do: Application.app_dir(:workshop, "priv/sandbox/macos.sb")

  @spec seatbelt_usable?() :: boolean()
  def seatbelt_usable? do
    if os() == :macos and available?(@macos_binary) do
      {_output, status} =
        System.cmd(@macos_binary, ["-p", @probe_profile, "/usr/bin/true"], stderr_to_stdout: true)

      status == 0
    else
      false
    end
  end

  @spec runner_env(String.t(), String.t(), [String.t()] | String.t() | nil) :: [
          {String.t(), String.t()}
        ]
  def runner_env(run_tmp, script_path, extra_bins \\ nil) do
    bins = if is_binary(extra_bins), do: [extra_bins], else: List.wrap(extra_bins)

    path =
      (bins ++ ["/usr/bin", "/bin", "/usr/sbin", "/sbin"])
      |> Enum.reject(fn bin -> bin == "" or bin == "." end)
      |> Enum.join(":")

    [
      {"PATH", path},
      {"HOME", run_tmp},
      {"LANG", "C"},
      {"RUNNER_SCRIPT_PATH", script_path}
    ]
  end

  @spec sandbox_command(keyword(), String.t(), String.t(), String.t(), String.t(), String.t()) ::
          [
            String.t()
          ]
          | nil
  def sandbox_command(opts, worktree, run_tmp, elixir_root, erl_root, app_root) do
    binary = binary(opts)

    case os() do
      :macos ->
        [
          binary,
          "-D",
          "WORKTREE=#{physical(worktree)}",
          "-D",
          "RUN_TMP=#{physical(run_tmp)}",
          "-D",
          "ELIXIR_ROOT=#{physical(elixir_root)}",
          "-D",
          "ERL_ROOT=#{physical(erl_root)}",
          "-D",
          "APP_ROOT=#{physical(app_root)}",
          "-f",
          profile_path()
        ]

      :linux ->
        [
          binary,
          "--unshare-net",
          "--bind",
          worktree,
          worktree,
          "--bind",
          run_tmp,
          run_tmp,
          "--tmpfs",
          "/tmp"
        ]

      _ ->
        nil
    end
  end

  # Seatbelt matches physical paths, so resolve symlinks such as /var -> /private/var.
  defp physical(path) do
    try do
      case System.cmd("/bin/pwd", ["-P"], cd: path, stderr_to_stdout: true) do
        {out, 0} -> String.trim(out)
        _ -> path
      end
    rescue
      _ -> path
    end
  end
end
