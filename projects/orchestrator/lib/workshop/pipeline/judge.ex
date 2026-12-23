defmodule Workshop.Pipeline.Judge do
  @moduledoc """
  Fail-closed judge for the workshop pipeline.

  Deterministic checks run first (see `Workshop.Pipeline.Baseline`); this module is the cheap
  second tier: it runs a configured external judge command and only reports `:pass` when that
  command produced a real, parsable verdict with enough confidence, from a model family other
  than the author's. Everything else escalates.

  Contract of the judge command (`opts[:command]`, a string or an argv list, or the
  `WORKSHOP_JUDGE_CMD` environment variable):

    * its last argument is the path of a JSON file with the input;
    * it prints one JSON object on stdout with `verdict` (`pass`, `fail` or `escalate`),
      `confidence` (0..1), `reason` and `model` (the model that judged, e.g. `google/x`);
    * stderr is free-form and is never parsed.

  `opts[:author_model]` names the model that wrote the input. The verdict escalates when the
  judge names no model, when either family is unknown, or when both are the same family
  (`Workshop.Intent.DesignPacket.family_of/1`). A missing command, an error, a timeout,
  unparsable stdout, an unknown verdict or `confidence < 0.7` also escalate; the reason then
  holds the end of the judge's stderr, redacted and cut to 500 characters.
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
            {:ok, stdout, stderr} -> parse(stdout, stderr, opts)
            {:error, reason, stderr} -> escalate(with_stderr(reason, stderr), opts)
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

  # The input JSON is written to a temp file whose path is the judge command's last argument;
  # stderr goes to a second temp file, so only stdout is parsed. Both are removed afterwards.
  defp run(argv, input, timeout_ms) do
    executable = System.find_executable(hd(argv))

    if is_nil(executable) do
      {:error, "judge command not found: #{hd(argv)}", ""}
    else
      # The VM pid keeps concurrent workshop runs from sharing a file.
      base = "judge_#{System.pid()}_#{System.unique_integer([:positive])}"
      tmp = Path.join(System.tmp_dir!(), base <> "_input.json")
      err = Path.join(System.tmp_dir!(), base <> "_stderr.txt")
      File.write!(tmp, input)

      try do
        result = run_with_timeout(executable, tl(argv), tmp, err, timeout_ms)
        stderr = File.read(err) |> elem_or("")
        Tuple.insert_at(result, tuple_size(result), stderr)
      after
        File.rm_rf!(tmp)
        File.rm_rf!(err)
      end
    end
  end

  defp elem_or({:ok, value}, _default), do: value
  defp elem_or(_, default), do: default

  # The judge runs through a Port so its OS pid is known; `sh` only redirects stderr and then
  # execs the judge, so that pid is the judge's. Closing a port does not stop the external
  # process, so on timeout the whole process group is killed (a port child leads its own
  # group, which also covers processes the judge started).
  defp run_with_timeout(executable, argv, tmp_path, err_path, timeout_ms) do
    port =
      Port.open({:spawn_executable, System.find_executable("sh")}, [
        :binary,
        :exit_status,
        :hide,
        args: [
          "-c",
          ~s(exec "$0" "$@" 2>"$WORKSHOP_JUDGE_STDERR"),
          executable | argv ++ [tmp_path]
        ],
        env: [{~c"WORKSHOP_JUDGE_STDERR", String.to_charlist(err_path)}]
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
        {:error, "judge command exited #{code}"}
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

  defp parse(stdout, stderr, opts) do
    with {:ok, map} <- decode(stdout, stderr),
         {:ok, verdict} <- fetch_verdict(map),
         {:ok, confidence} <- fetch_confidence(map),
         {:ok, model} <- fetch_model(map),
         :ok <- other_family(model, Keyword.get(opts, :author_model)) do
      if confidence < @threshold do
        escalate("confidence #{confidence} below threshold #{@threshold}", opts, model)
      else
        %{
          verdict: verdict,
          confidence: confidence,
          escalated: verdict != :pass,
          reason: clean(Map.get(map, "reason", "")),
          source: :external,
          model: model
        }
      end
    else
      {:error, reason} -> escalate(reason, opts, named_model(stdout))
    end
  end

  defp decode(stdout, stderr) do
    case JSON.decode(String.trim(stdout)) do
      {:ok, map} when is_map(map) ->
        {:ok, map}

      {:ok, other} ->
        {:error, "judge output missing a verdict string (got #{inspect(other)})"}

      _ ->
        {:error, with_stderr("judge output not parsable as JSON", stderr)}
    end
  end

  defp fetch_model(map) do
    case Map.get(map, "model") do
      model when is_binary(model) and model != "" -> {:ok, model}
      other -> {:error, "judge output does not name its model (got #{inspect(other)})"}
    end
  end

  # The PASS of a judge counts only from a known family other than the author's.
  defp other_family(model, author_model) do
    judge = Workshop.Intent.DesignPacket.family_of(model)
    author = Workshop.Intent.DesignPacket.family_of(author_model)

    cond do
      is_nil(judge) -> {:error, "judge model #{inspect(model)} has no known family"}
      is_nil(author) -> {:error, "author model #{inspect(author_model)} has no known family"}
      judge == author -> {:error, "judge and author are the same family (#{judge})"}
      true -> :ok
    end
  end

  defp named_model(stdout) do
    case JSON.decode(String.trim(stdout)) do
      {:ok, %{"model" => model}} when is_binary(model) and model != "" -> model
      _ -> "unknown"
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

  @max_reason 500

  defp with_stderr(reason, stderr) do
    case stderr |> String.split("\n", trim: true) |> List.last() do
      nil -> reason
      line -> "#{reason}; stderr: #{line}"
    end
  end

  # Every reason is redacted (the environment key and known key shapes) and cut.
  defp clean(reason) when is_binary(reason) do
    reason
    |> Cavaco.Secrets.redact(System.get_env("OPENAI_API_KEY"))
    |> String.slice(0, @max_reason)
  end

  defp clean(reason), do: reason |> inspect() |> clean()

  defp escalate(reason, opts, model \\ "unknown") do
    %{
      verdict: :escalate,
      confidence: 0.0,
      escalated: true,
      reason: clean(reason),
      source: source(opts),
      model: model
    }
  end

  # A configured command that could not answer still counts as an external attempt.
  defp source(opts), do: if(command(opts), do: :external, else: :none)
end
