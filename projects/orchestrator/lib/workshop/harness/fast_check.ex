defmodule Workshop.Harness.FastCheck do
  @moduledoc """
  Explicit-trigger fast-check capability (harness.fast_check v1).
  Runs tiered checks by file type, stops at first failing tier.
  Returns compact diagnostics (file, line, message; at most 20).
  Emits `edit.applied` and `signal.emitted` events for time_to_first_signal_p95.
  Result labelled `evidence: false` (never satisfies an AC per SPEC-H66 §3.2).
  """

  alias Workshop.State.EventLog

  @type tier :: :elixir | :rust | :python | :typescript
  @type diagnostic :: %{file: String.t(), line: non_neg_integer(), message: String.t()}
  @type result :: %{
          diagnostics: [diagnostic()],
          artifact_hash: nil,
          evidence: false,
          tiers_run: [tier()],
          wall_ms: non_neg_integer()
        }

  def tier_for(path) do
    case Path.extname(path) |> String.downcase() do
      ".ex" -> :elixir
      ".exs" -> :elixir
      ".rs" -> :rust
      ".py" -> :python
      ".ts" -> :typescript
      ".tsx" -> :typescript
      _ -> nil
    end
  end

  def tiers_for(paths) do
    paths
    |> Enum.map(&tier_for/1)
    |> Enum.reject(&is_nil/1)
    |> Enum.uniq()
    |> Enum.sort_by(fn t ->
      Enum.find_index([:elixir, :rust, :python, :typescript], &(&1 == t)) || 99
    end)
  end

  def run_tier(:elixir, _files, ctx), do: run_elixir(ctx)

  def run_tier(:rust, _files, ctx),
    do:
      run_cmd(
        ctx,
        "cargo",
        ["check", "-q", "--message-format", "short"],
        ~r/^([^:]+):(\d+):\d+:\s*(?:error|warning):\s*(.+)$/m
      )

  def run_tier(:python, files, ctx),
    do:
      run_cmd(
        ctx,
        "uv",
        ["run", "ruff", "check"] ++ files,
        ~r/^([^:]+):(\d+):\d+:\s*[A-Z]+\d+\s*(.+)$/m
      )

  def run_tier(:typescript, _files, ctx) do
    if File.exists?(Path.join([ctx.worktree, "tsconfig.json"])) do
      run_cmd(
        ctx,
        "bunx",
        ["tsc", "--noEmit"],
        ~r/^([^(\n]+)\((\d+),(\d+)\):\s*error\s+TS\d+:\s*(.+)$/m
      )
    else
      {:ok, []}
    end
  end

  defp run_elixir(ctx) do
    case run_mix_compile(ctx) do
      {:ok, d} -> if d == [], do: run_focused_tests(ctx), else: {:error, d}
      {:error, d} -> {:error, d}
    end
  end

  defp run_mix_compile(ctx) do
    run_muontrap("mix", ["compile", "--warnings-as-errors"], ctx.worktree, 60_000)
    |> case do
      {:ok, {_out, 0}} ->
        {:ok, []}

      {:ok, {out, _}} ->
        {:error, parse_mix_compile(out)}

      {:error, :timeout} ->
        {:error, [%{file: "mix", line: 0, message: "mix compile timed out after 60s"}]}

      {:error, e} ->
        {:error, [%{file: "mix", line: 0, message: "mix compile failed: #{inspect(e)}"}]}
    end
  end

  defp parse_mix_compile(out) do
    d1 =
      Regex.scan(~r/^([^:]+):(\d+):(?:\d+:)?\s*(?:warning|error):\s*(.+)$/m, out)
      |> Enum.map(fn [_, f, l, m] ->
        %{file: String.trim(f), line: String.to_integer(l), message: String.trim(m)}
      end)

    d2 =
      Regex.scan(~r/^\s*(?:error|warning):\s*(.+)$/m, out)
      |> Enum.map(fn [_, m] -> %{file: "", line: 0, message: String.trim(m)} end)

    d3 =
      Regex.scan(~r/└─\s*([^:]+):(\d+):/m, out)
      |> Enum.map(fn [_, f, l] ->
        %{file: String.trim(f), line: String.to_integer(l), message: ""}
      end)

    merged =
      Enum.map(d2, fn d2_entry ->
        match = Enum.find(d3, fn d3_entry -> d3_entry.file != "" end)

        if match do
          %{d2_entry | file: match.file, line: match.line}
        else
          d2_entry
        end
      end)

    (d1 ++ merged ++ d3) |> Enum.uniq_by(fn d -> {d.file, d.line, d.message} end) |> Enum.take(20)
  end

  defp run_focused_tests(ctx) do
    test_files =
      File.ls!(Path.join([ctx.worktree, "test"]))
      |> Enum.filter(&String.ends_with?(&1, "_test.exs"))
      |> Enum.map(&Path.join(["test", &1]))

    if test_files == [],
      do: {:ok, []},
      else: run_cmd(ctx, "mix", ["test"] ++ test_files, ~r/^\s*\d+\)\s+(.+)$/m)
  end

  defp run_cmd(ctx, bin, argv, regex) do
    run_muontrap(bin, argv, ctx.worktree, 60_000)
    |> case do
      {:ok, {_out, 0}} ->
        {:ok, []}

      {:ok, {out, _}} ->
        {:error, parse_generic(out, regex)}

      {:error, :timeout} ->
        {:error, [%{file: bin, line: 0, message: "#{bin} timed out after 60s"}]}

      {:error, e} ->
        {:error, [%{file: bin, line: 0, message: "#{bin} failed: #{inspect(e)}"}]}
    end
  end

  defp run_muontrap(bin, argv, worktree, timeout_ms) do
    env =
      Enum.reduce(["PATH", "HOME", "USER", "LANG", "LC_ALL", "TMPDIR", "TERM"], [], fn v, a ->
        case System.get_env(v) do
          nil -> a
          val -> [{v, val} | a]
        end
      end)

    env_args = Enum.flat_map(env, fn {k, v} -> [k <> "=" <> v] end)
    full_argv = ["env", "-i" | env_args] ++ [bin | argv]
    cmd = "cd " <> worktree <> " && " <> Enum.join(full_argv, " ")

    case MuonTrap.cmd("sh", ["-c", cmd], timeout: timeout_ms, stderr_to_stdout: true) do
      {out, 0} -> {:ok, {out, 0}}
      {_, :timeout} -> {:error, :timeout}
      {out, code} when is_integer(code) -> {:ok, {out, code}}
      {out, reason} -> {:error, {:non_zero_exit, -1, inspect(reason) <> "\n" <> out}}
    end
  end

  defp parse_generic(out, regex) do
    Regex.scan(regex, out)
    |> Enum.map(fn
      [_, f, l, m] ->
        %{file: String.trim(f), line: String.to_integer(l), message: String.trim(m)}

      [_, message] ->
        %{file: "", line: 0, message: String.trim(message)}

      other ->
        %{file: "", line: 0, message: String.trim(inspect(other))}
    end)
    |> Enum.take(20)
  end

  defp emit(event_log, task_id, event_type, actor, extra) do
    payload =
      %{actor: actor, task_id: task_id, timestamp: DateTime.utc_now() |> DateTime.to_iso8601()}
      |> Map.merge(extra)

    version =
      case EventLog.read_stream(task_id, event_log) do
        {:ok, events} -> length(events)
        _ -> 0
      end

    EventLog.append(task_id, version, event_type, payload, %{actor: actor}, event_log)
  end

  defp run_and_signal(
         tier,
         files,
         ctx,
         event_log,
         actor,
         task_id,
         {{:ok, _}, diagnostics, tiers_run}
       ) do
    ts = System.monotonic_time(:millisecond)

    case run_tier(tier, files, ctx) do
      {:ok, diags} ->
        if diags == [] do
          {:cont, {{:ok, []}, diagnostics, [tier | tiers_run]}}
          |> then(fn r ->
            emit(event_log, task_id, "signal.emitted", actor, %{
              tier: Atom.to_string(tier),
              status: "ok",
              wall_ms: System.monotonic_time(:millisecond) - ts
            })

            r
          end)
        else
          {:halt, {{:error, diags}, diags, [tier | tiers_run]}}
          |> then(fn r ->
            emit(event_log, task_id, "signal.emitted", actor, %{
              tier: Atom.to_string(tier),
              status: "error",
              wall_ms: System.monotonic_time(:millisecond) - ts
            })

            r
          end)
        end

      {:error, diags} ->
        {:halt, {{:error, diags}, diags, [tier | tiers_run]}}
        |> then(fn r ->
          emit(event_log, task_id, "signal.emitted", actor, %{
            tier: Atom.to_string(tier),
            status: "error",
            wall_ms: System.monotonic_time(:millisecond) - ts
          })

          r
        end)
    end
  end

  @spec run([String.t()], map()) :: result() | {:error, {:invalid_args, String.t()}}
  def run(files, ctx) do
    case Map.fetch(ctx, :task_id) do
      {:ok, task_id} ->
        run_with_context(files, ctx, task_id)

      :error ->
        {:error, {:invalid_args, "task_id is required"}}
    end
  end

  defp run_with_context(files, ctx, task_id) do
    start = System.monotonic_time(:millisecond)
    actor = Map.get(ctx, :actor, "system")
    event_log = Map.get(ctx, :event_log, Workshop.State.EventLog)
    _worktree = Map.get(ctx, :worktree, ".")

    emit(event_log, task_id, "edit.applied", actor, %{files: files})

    {_, diagnostics, tiers_run} =
      Enum.reduce_while(tiers_for(files), {{:ok, []}, [], []}, fn tier, acc ->
        run_and_signal(tier, files, ctx, event_log, actor, task_id, acc)
      end)

    %{
      diagnostics: Enum.take(diagnostics, 20),
      artifact_hash: nil,
      evidence: false,
      tiers_run: Enum.reverse(tiers_run),
      wall_ms: System.monotonic_time(:millisecond) - start
    }
  end
end
