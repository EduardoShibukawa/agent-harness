defmodule Workshop.State.Redactor do
  @moduledoc """
  Long-lived Port to `hkit-redact --jsonl` (configurable command).
  Redacts every string in a payload before EventLog insert.
  Fail-closed: if the redactor is unavailable, append returns error and nothing is written.
  """

  use GenServer

  @type command :: [String.t()]
  @type payload :: term()

  @spec start_link(keyword()) :: GenServer.on_start()
  def start_link(opts \\ []) do
    command = Keyword.get(opts, :command, default_command())
    name = Keyword.get(opts, :name, __MODULE__)

    GenServer.start_link(__MODULE__, %{command: command, port: nil}, name: name)
  end

  @spec redact(payload(), atom() | pid()) :: {:ok, payload()} | {:error, :redactor_unavailable}
  def redact(payload, name \\ __MODULE__) do
    GenServer.call(name, {:redact, payload}, 10_000)
  end

  @impl true
  def init(%{command: command} = state) do
    case open_port(command) do
      {:ok, port} ->
        {:ok, Map.put(state, :port, port)}

      {:error, reason} ->
        {:stop, reason}
    end
  end

  @impl true
  def handle_call({:redact, _payload}, _from, %{port: nil} = state) do
    {:reply, {:error, :redactor_unavailable}, state}
  end

  def handle_call({:redact, payload}, _from, %{port: port} = state) do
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

  @impl true
  def handle_info({port, {:exit_status, _status}}, %{port: port} = state) do
    {:noreply, %{state | port: nil}}
  end

  def handle_info({port, :exit_status}, %{port: port} = state) do
    {:noreply, %{state | port: nil}}
  end

  def handle_info({port, {:data, _data}}, %{port: port} = state) do
    {:noreply, state}
  end

  def handle_info({:EXIT, _port, _reason}, state) do
    # Port crashed; mark as unavailable
    {:noreply, Map.put(state, :port, nil)}
  end

  @impl true
  def terminate(_reason, %{port: port}) do
    if is_port(port) and Port.info(port) != nil do
      Port.close(port)
    end

    :ok
  rescue
    ArgumentError -> :ok
  end

  defp default_command do
    # Configurable via Application env; otherwise prefer `uv run` so the data-ml
    # environment is installed before any process uses it (avoids venv race).
    case Application.fetch_env(:workshop, :redact_command) do
      {:ok, cmd} when is_list(cmd) ->
        cmd

      _ ->
        data_ml_path = Workshop.State.Path.data_ml_dir()
        python = Path.join(data_ml_path, ".venv/bin/python")
        uv = System.find_executable("uv")

        cond do
          uv != nil ->
            [uv, "run", "--project", data_ml_path, "hkit-redact", "--jsonl"]

          File.exists?(python) ->
            [python, "-m", "hkit_data.redact_cli", "--jsonl"]

          true ->
            ["hkit-redact", "--jsonl"]
        end
    end
  end

  defp open_port(command) do
    port =
      Port.open({:spawn_executable, hd(command)}, [
        :binary,
        {:line, 65_536},
        :use_stdio,
        :exit_status,
        args: tl(command)
      ])

    {:ok, port}
  rescue
    _ -> {:error, :port_open_failed}
  end

  defp redact_via_port(port, payload) do
    # Collect all strings in deterministic traversal order
    strings = collect_strings(payload)
    input_count = length(strings)

    if input_count == 0 do
      {:ok, payload}
    else
      # Send JSONL with sequential ids "0".."n-1"
      input_lines =
        Enum.with_index(strings)
        |> Enum.map(fn {text, idx} ->
          JSON.encode!(%{"id" => to_string(idx), "text" => text})
        end)

      jsonl_input = Enum.join(input_lines, "\n") <> "\n"

      try do
        Port.command(port, jsonl_input)
      rescue
        ArgumentError ->
          {:error, :port_closed}
      else
        _ ->
          # Read exactly input_count response lines
          case read_port_lines(port, input_count, []) do
            {:ok, lines} ->
              # Parse responses and verify ids match
              case parse_responses(lines, input_count) do
                {:ok, redacted_list} ->
                  {:ok, fill_strings(payload, redacted_list)}

                {:error, reason} ->
                  {:error, reason}
              end

            {:error, reason} ->
              {:error, reason}
          end
      end
    end
  end

  # Collect all strings in deterministic order: maps sorted by key, lists in order
  defp collect_strings(term) do
    Enum.reverse(collect_strings(term, []))
  end

  defp collect_strings(%{} = map, acc) do
    Enum.reduce(Map.keys(map) |> Enum.sort(), acc, fn key, acc ->
      collect_strings(Map.get(map, key), acc)
    end)
  end

  defp collect_strings([head | tail], acc) do
    collect_strings(tail, collect_strings(head, acc))
  end

  defp collect_strings([], acc), do: acc

  defp collect_strings(text, acc) when is_binary(text), do: [text | acc]

  defp collect_strings(_other, acc), do: acc

  # Fill strings back in the same deterministic order
  defp fill_strings(term, redacted_list) do
    {filled, _remaining} = do_fill_strings(term, redacted_list)
    filled
  end

  defp contains_strings?(%{} = map) do
    Enum.any?(map, fn {_k, v} -> contains_strings?(v) end)
  end

  defp contains_strings?([head | tail]) do
    contains_strings?(head) or contains_strings?(tail)
  end

  defp contains_strings?([]), do: false

  defp contains_strings?(text) when is_binary(text), do: true

  defp contains_strings?(_other), do: false

  defp do_fill_strings(%{} = map, redacted_list) do
    {new_map, remaining} =
      Enum.reduce(Map.keys(map) |> Enum.sort(), {map, redacted_list}, fn key,
                                                                         {acc_map, redacted_list} ->
        value = Map.get(acc_map, key)

        if contains_strings?(value) do
          [redacted | rest] = redacted_list
          {new_val, rest2} = do_fill_strings(value, [redacted | rest])
          {Map.put(acc_map, key, new_val), rest2}
        else
          {new_val, rest2} = do_fill_strings(value, redacted_list)
          {Map.put(acc_map, key, new_val), rest2}
        end
      end)

    {new_map, remaining}
  end

  defp do_fill_strings([head | tail], redacted_list) do
    {new_head, rest} = do_fill_strings(head, redacted_list)
    {new_tail, rest2} = do_fill_strings(tail, rest)
    {[new_head | new_tail], rest2}
  end

  defp do_fill_strings([], redacted_list), do: {[], redacted_list}

  defp do_fill_strings(text, [redacted | rest]) when is_binary(text), do: {redacted, rest}

  defp do_fill_strings(other, redacted_list), do: {other, redacted_list}

  defp read_port_lines(port, count, acc) when count > 0 do
    receive do
      {^port, {:data, {:eol, data}}} ->
        read_port_lines(port, count - 1, [data | acc])

      {^port, {:data, {:noeol, data}}} ->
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

  defp parse_responses(lines, expected_count) do
    if length(lines) != expected_count do
      {:error, :redactor_unavailable}
    else
      parsed =
        Enum.reduce_while(lines, [], fn line, acc ->
          try do
            case JSON.decode(line) do
              {:ok, %{"id" => id, "text" => redacted, "redactions" => _count}} ->
                if String.to_integer(id) == length(acc) do
                  {:cont, [redacted | acc]}
                else
                  {:halt, {:error, :redactor_unavailable}}
                end

              {:error, _reason} ->
                {:halt, {:error, :redactor_unavailable}}

              _ ->
                {:halt, {:error, :redactor_unavailable}}
            end
          rescue
            _ -> {:halt, {:error, :redactor_unavailable}}
          end
        end)

      case parsed do
        {:error, reason} -> {:error, reason}
        list -> {:ok, Enum.reverse(list)}
      end
    end
  end
end
