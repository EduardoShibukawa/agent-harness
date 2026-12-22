defmodule Workshop.Pipeline.Judge do
  @moduledoc """
  Fail-closed judge for the workshop pipeline.

  Deterministic checks run first (see `Workshop.Pipeline.Baseline`); this module is the cheap
  second tier: it runs a configured external judge command and only reports `:pass` when that
  command produced a real, parsable verdict with enough confidence. Everything else escalates.

  The command comes from `opts[:command]` (a string or an argv list) or from the
  `WORKSHOP_JUDGE_CMD` environment variable, e.g.:

      codex exec --json ...
      uv run --project data-ml hkit-judge pr --repo .

  The judge command receives the path of a JSON input file as its last argument and prints
  a JSON verdict on stdout. A missing command, a command error, a timeout, unparsable output,
  an unknown verdict string or `confidence < 0.7` all yield `:escalate`.
  """

  @env_command "WORKSHOP_JUDGE_CMD"
  @threshold 0.7
  @default_timeout_ms 60_000
  @verdicts %{
    "pass" => :pass,
    "fail" => :fail,
    "escalate" => :escalate
  }

  @type verdict :: :pass | :fail | :escalate

  @type result :: %{
          verdict: verdict(),
          confidence: float(),
          escalated: boolean(),
          reason: String.t(),
          source: :external | :none,
          model: String.t()
        }

  @spec judge(map() | String.t(), keyword()) :: result()
  def judge(input, opts \\ []) do
    result =
      case command(opts) do
        nil ->
          escalate("no judge command configured (set :command or #{@env_command})", opts)

        argv ->
          case run(argv, encode(input), timeout_ms(opts)) do
            {:ok, output} -> parse(output, opts)
            {:error, reason} -> escalate(reason, opts)
          end
      end

    Map.put(result, :escalated, result.verdict != :pass)
  end

  # --- command resolution ---------------------------------------------------------------

  defp command(opts) do
    case opts |> Keyword.get(:command) |> normalize_command() do
      nil -> System.get_env(@env_command) |> blank_to_nil() |> normalize_command()
      argv -> argv
    end
  end

  defp normalize_command(nil), do: nil

  defp normalize_command(command) when is_list(command),
    do: blank_to_nil(Enum.join(command, " ")) |> split()

  defp normalize_command(command) when is_binary(command),
    do: command |> String.trim() |> blank_to_nil() |> split()

  defp split(nil), do: nil
  defp split(""), do: nil
  defp split(command), do: String.split(command, ~r/\s+/, trim: true)

  defp blank_to_nil(""), do: nil
  defp blank_to_nil(value), do: value

  defp timeout_ms(opts), do: Keyword.get(opts, :timeout_ms, @default_timeout_ms)

  defp encode(input) when is_binary(input), do: input

  defp encode(input) do
    try do
      JSON.encode!(input)
    rescue
      _ -> inspect(input)
    end
  end

  # --- command execution ----------------------------------------------------------------

  # The judge command receives the path of a JSON input file as its last argument and prints
  # a JSON verdict on stdout. The input JSON is written to a temp file whose path is passed as
  # the judge command's last argument; the temp file is removed in an `after` block regardless
  # of outcome.
  defp run(argv, input, timeout_ms) do
    executable = System.find_executable(hd(argv))

    if is_nil(executable) do
      {:error, "judge command not found: #{hd(argv)}"}
    else
      # The VM pid keeps concurrent workshop runs from sharing an input file.
      name = "judge_input_#{System.pid()}_#{System.unique_integer([:positive])}.json"
      tmp = Path.join(System.tmp_dir!(), name)
      File.write!(tmp, input)

      result =
        try do
          run_with_timeout(executable, tl(argv), tmp, timeout_ms)
        after
          File.rm_rf!(tmp)
        end

      result
    end
  end

  # The judge runs through a Port so its OS pid is known. Closing a port does not stop the
  # external process, so on timeout the whole process group is killed (a port child leads its
  # own group, which also covers processes the judge started).
  defp run_with_timeout(executable, argv, tmp_path, timeout_ms) do
    port =
      Port.open({:spawn_executable, executable}, [
        :binary,
        :exit_status,
        :stderr_to_stdout,
        :hide,
        args: argv ++ [tmp_path]
      ])

    os_pid =
      case Port.info(port, :os_pid) do
        {:os_pid, pid} -> pid
        nil -> nil
      end

    deadline = System.monotonic_time(:millisecond) + timeout_ms
    collect(port, os_pid, deadline, timeout_ms, [])
  rescue
    error ->
      {:error, "judge command failed: #{Exception.message(error)}"}
  end

  defp collect(port, os_pid, deadline, timeout_ms, acc) do
    remaining = max(deadline - System.monotonic_time(:millisecond), 0)

    receive do
      {^port, {:data, data}} ->
        collect(port, os_pid, deadline, timeout_ms, [acc, data])

      {^port, {:exit_status, 0}} ->
        {:ok, IO.iodata_to_binary(acc)}

      {^port, {:exit_status, code}} ->
        output = IO.iodata_to_binary(acc)
        {:error, "judge command exited #{code}: #{String.slice(output, 0, 200)}"}
    after
      remaining ->
        kill_group(os_pid)
        close_port(port)
        {:error, "judge command timed out after #{timeout_ms}ms"}
    end
  end

  defp kill_group(nil), do: :ok

  defp kill_group(os_pid) do
    System.cmd("kill", ["-KILL", "-#{os_pid}"], stderr_to_stdout: true)
    :ok
  end

  defp close_port(port) do
    try do
      Port.close(port)
    rescue
      ArgumentError -> :ok
    end

    flush(port)
  end

  defp flush(port) do
    receive do
      {^port, _message} -> flush(port)
    after
      0 -> :ok
    end
  end

  # --- output parsing -------------------------------------------------------------------

  defp parse(output, opts) do
    case JSON.decode(output) do
      {:ok, map} when is_map(map) ->
        case fetch_verdict(map) do
          {:ok, verdict} ->
            case fetch_confidence(map) do
              {:ok, confidence} ->
                if confidence < @threshold do
                  escalate("confidence #{confidence} below threshold #{@threshold}", opts)
                else
                  %{
                    verdict: verdict,
                    confidence: confidence,
                    escalated: verdict != :pass,
                    reason: Map.get(map, "reason", ""),
                    source: :external,
                    model: Keyword.get(opts, :model, "external")
                  }
                end

              {:error, reason} ->
                escalate(reason, opts)
            end

          {:error, reason} ->
            escalate(reason, opts)
        end

      {:ok, other} ->
        escalate("judge output missing a verdict string (got #{inspect(other)})", opts)

      {:error, _reason} ->
        escalate("judge output not parsable as JSON (got #{inspect(String.trim(output))})", opts)

      :error ->
        escalate("judge output not parsable as JSON (got #{inspect(String.trim(output))})", opts)
    end
  end

  defp fetch_verdict(map) do
    case Map.get(map, "verdict") do
      value when is_binary(value) ->
        case @verdicts[String.downcase(String.trim(value))] do
          nil -> {:error, "judge returned unknown verdict #{inspect(value)}"}
          verdict -> {:ok, verdict}
        end

      other ->
        {:error, "judge output missing a verdict string (got #{inspect(other)})"}
    end
  end

  defp fetch_confidence(map) do
    case Map.get(map, "confidence") do
      value when is_number(value) ->
        confidence = value * 1.0

        if confidence >= 0 and confidence <= 1 do
          {:ok, confidence}
        else
          {:error, "judge confidence out of range 0..1 (got #{inspect(confidence)})"}
        end

      other ->
        {:error, "judge output missing numeric confidence (got #{inspect(other)})"}
    end
  end

  # --- escalation -----------------------------------------------------------------------

  defp escalate(reason, opts, verdict \\ :escalate) do
    %{
      verdict: verdict,
      confidence: 0.0,
      escalated: true,
      reason: reason,
      source: source(opts),
      model: Keyword.get(opts, :model, "external")
    }
  end

  # A configured command that could not answer still counts as an external attempt.
  defp source(opts), do: if(command(opts), do: :external, else: :none)
end
