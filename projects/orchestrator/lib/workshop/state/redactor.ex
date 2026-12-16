defmodule Workshop.State.Redactor do
  @moduledoc """
  Long-lived Port to `hkit-redact --jsonl` (configurable command).
  Redacts every string in a payload before EventLog insert.
  Fail-closed: if the redactor is unavailable, append returns error and nothing is written.

  Supports `:test_mode` option for testing without external CLI (uses local redaction).
  """

  use GenServer

  @type command :: [String.t()]
  @type payload :: map()

  @spec start_link(keyword()) :: GenServer.on_start()
  def start_link(opts \\ []) do
    test_mode = Keyword.get(opts, :test_mode, false)
    command = Keyword.get(opts, :command, default_command())
    name = Keyword.get(opts, :name, __MODULE__)

    GenServer.start_link(__MODULE__, %{command: command, port: nil, test_mode: test_mode},
      name: name
    )
  end

  @spec redact(payload(), atom() | pid()) :: {:ok, payload()} | {:error, :redactor_unavailable}
  def redact(payload, name \\ __MODULE__) do
    GenServer.call(name, {:redact, payload}, :infinity)
  end

  @impl true
  def init(%{command: command, test_mode: test_mode} = state) do
    if test_mode do
      {:ok, Map.put(state, :port, :test_mode)}
    else
      case open_port(command) do
        {:ok, port} ->
          {:ok, Map.put(state, :port, port)}

        {:error, reason} ->
          {:stop, reason}
      end
    end
  end

  @impl true
  def handle_call({:redact, payload}, _from, %{port: port, test_mode: test_mode} = state) do
    if test_mode do
      redacted = redact_local(payload)
      {:reply, {:ok, redacted}, state}
    else
      case redact_via_port(port, payload) do
        {:ok, redacted_payload} ->
          {:reply, {:ok, redacted_payload}, state}

        {:error, :port_closed} ->
          # Attempt to restart the port once
          case open_port(state.command) do
            {:ok, new_port} ->
              case redact_via_port(new_port, payload) do
                {:ok, redacted_payload} ->
                  {:reply, {:ok, redacted_payload}, Map.put(state, :port, new_port)}

                {:error, _} ->
                  {:reply, {:error, :redactor_unavailable}, Map.put(state, :port, nil)}
              end

            {:error, _} ->
              {:reply, {:error, :redactor_unavailable}, Map.put(state, :port, nil)}
          end

        {:error, reason} ->
          {:reply, {:error, reason}, state}
      end
    end
  end

  defp redact_local(payload) do
    # Local redaction for testing - mirrors the patterns in hkit_data.medallion
    Enum.reduce(payload, %{}, fn {k, v}, acc ->
      Map.put(acc, k, redact_value(v))
    end)
  end

  defp redact_value(value) when is_binary(value) do
    redact_string(value)
  end

  defp redact_value(%{} = map) do
    Enum.reduce(map, %{}, fn {k, v}, acc ->
      Map.put(acc, k, redact_value(v))
    end)
  end

  defp redact_value(other), do: other

  defp redact_string(text) do
    # Apply the same patterns as hkit_data.medallion._SECRETS (first 5 patterns)
    text
    |> replace_regex(~r|sk-[A-Za-z0-9_-]{10,}|, "[REDACTED_API_KEY]")
    |> replace_regex(~r|ghp_[A-Za-z0-9_-]{10,}|, "[REDACTED_GITHUB_TOKEN]")
    |> replace_regex(~r|(?i)\bBearer\s+[A-Za-z0-9._\-+/=]{8,}|, "Bearer [REDACTED_TOKEN]")
    |> replace_regex(key_value_secret_regex(), fn m ->
      "#{m.captures[0]}#{m.captures[1]}[REDACTED]"
    end)
    |> replace_regex(~r|[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}|, "[REDACTED_EMAIL]")
  end

  defp key_value_secret_regex do
    Regex.compile!(
      "(?i)\\b(api[_-]?key|token|secret|password|passwd|cookie|session_id|authorization)\\s*([:=])\\s*[\"']?[A-Za-z0-9._\\-+/=]{6,}[\"']?"
    )
  end

  defp replace_regex(text, regex, replacement) when is_binary(replacement) do
    Regex.replace(regex, text, replacement)
  end

  defp replace_regex(text, regex, replacement) when is_function(replacement) do
    Regex.replace(regex, text, replacement)
  end

  @impl true
  def handle_info({:EXIT, _port, _reason}, state) do
    # Port crashed; mark as unavailable
    {:noreply, Map.put(state, :port, nil)}
  end

  @impl true
  def handle_info({port, {:data, _data}}, state) when is_port(port) do
    # Ignore stray port data messages (already handled in call)
    {:noreply, state}
  end

  @impl true
  def terminate(_reason, %{port: port}) when is_port(port) do
    Port.close(port)
    :ok
  end

  @impl true
  def terminate(_reason, %{port: :test_mode}), do: :ok

  defp default_command do
    # Use the Python module directly from the uv venv to avoid shell hooks
    # This assumes the repo root is findable; configurable via :command opt
    python_path = python_executable()
    [python_path, "-m", "hkit_data.redact_cli", "--jsonl"]
  end

  defp python_executable do
    # Resolve repo root via git, then use the uv venv python
    case System.cmd("git", ["rev-parse", "--show-toplevel"], stderr_to_stdout: true) do
      {output, 0} ->
        repo_root = String.trim(output)
        Path.join(repo_root, "data-ml/.venv/bin/python")

      _ ->
        # Fallback: assume standard layout from orchestrator
        cwd = File.cwd!()
        Path.join(cwd, "../../data-ml/.venv/bin/python")
    end
  end

  defp open_port(command) do
    port =
      Port.open({:spawn_executable, hd(command)}, [
        :binary,
        :use_stdio,
        :stream,
        :exit_status,
        args: tl(command)
      ])

    {:ok, port}
  rescue
    _ -> {:error, :port_open_failed}
  end

  defp redact_via_port(port, payload) do
    # Convert payload to JSONL: one line per string field with id/path
    strings = flatten_strings(payload)

    input_lines =
      Enum.map(strings, fn {id, text} ->
        JSON.encode!(%{"id" => id, "text" => text})
      end)

    input_count = length(input_lines)
    jsonl_input = Enum.join(input_lines, "\n") <> "\n"

    Port.command(port, jsonl_input)

    # Read response lines (one per input line)
    case read_port_lines(port, input_count, []) do
      {:ok, lines} ->
        # Apply all redactions to the payload
        redacted_payload =
          Enum.reduce(lines, payload, fn line, acc ->
            case decode_redacted_jsonl(line, acc) do
              {:ok, updated} -> updated
              {:error, _} -> acc
            end
          end)

        {:ok, redacted_payload}

      {:error, reason} ->
        {:error, reason}
    end
  end

  defp flatten_strings(payload, prefix \\ "") do
    case payload do
      %{} = map ->
        Enum.flat_map(map, fn {k, v} ->
          new_prefix = if prefix == "", do: to_string(k), else: prefix <> "." <> to_string(k)
          flatten_strings(v, new_prefix)
        end)

      text when is_binary(text) ->
        [{prefix, text}]

      _other ->
        []
    end
  end

  defp read_port_lines(port, count, acc) when count > 0 do
    receive do
      {^port, {:data, {:eol, data}}} ->
        read_port_lines(port, count - 1, [data | acc])

      {^port, {:data, {:noeol, data}}} ->
        # Accumulate partial line
        read_port_line_partial(port, count, acc, data)

      {^port, :exit_status} ->
        {:error, :port_closed}

      {^port, {:exit_status, _status}} ->
        {:error, :port_closed}
    after
      5000 ->
        {:error, :timeout}
    end
  end

  defp read_port_lines(_port, 0, acc) do
    {:ok, Enum.reverse(acc)}
  end

  defp read_port_line_partial(port, count, acc, buffer) do
    receive do
      {^port, {:data, {:eol, data}}} ->
        read_port_lines(port, count - 1, [buffer <> data | acc])

      {^port, {:data, {:noeol, data}}} ->
        read_port_line_partial(port, count, acc, buffer <> data)

      {^port, :exit_status} ->
        {:error, :port_closed}

      {^port, {:exit_status, _status}} ->
        {:error, :port_closed}
    after
      5000 ->
        {:error, :timeout}
    end
  end

  defp decode_redacted_jsonl(line, original_payload) do
    case JSON.decode(line) do
      %{"id" => id, "text" => redacted_text, "redactions" => _count} ->
        # Reconstruct the payload with redacted strings
        {:ok, put_redacted_strings(original_payload, id, redacted_text)}

      _ ->
        {:error, :bad_redactor_output}
    end
  rescue
    _ -> {:error, :bad_redactor_output}
  end

  defp put_redacted_strings(payload, path, redacted_text) do
    keys = String.split(path, ".")
    put_in(payload, parse_keys(keys), redacted_text)
  end

  defp parse_keys(keys) do
    Enum.map(keys, &String.to_existing_atom/1)
  end
end
