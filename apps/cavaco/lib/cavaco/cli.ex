defmodule Cavaco.CLI do
  @moduledoc """
  Thin client for the agent-first Unix-socket API (SPEC-H73 T05).

  Prints the server's JSON response to stdout and exits with:
    0 — ok
    1 — server or transport error
    2 — bad arguments / usage
  """

  @default_socket Path.expand("~/.cavaco/cavaco.sock")

  @spec main([String.t()]) :: :ok
  def main(argv) do
    {opts, positional, invalid} =
      OptionParser.parse(argv, strict: [socket: :string, bare: :boolean])

    if invalid != [] do
      usage()
      System.halt(2)
    end

    socket_path = Keyword.get(opts, :socket, @default_socket)
    bare? = Keyword.get(opts, :bare, false)

    case positional do
      [] ->
        usage()
        System.halt(2)

      ["login" | rest] ->
        handle_login(rest)
        System.halt(0)

      [method | rest] ->
        {method, params} = build_request(method, rest, bare?)

        case method do
          nil ->
            usage()
            System.halt(2)

          m ->
            run(socket_path, m, params)
        end
    end

    :ok
  end

  defp build_request(method, rest, bare?) do
    params =
      cond do
        method == "submit" and rest == [] ->
          %{}

        method == "submit" and length(rest) == 1 ->
          %{"prompt" => List.first(rest)}

        rest == [] ->
          %{}

        true ->
          case JSON.decode(List.first(rest)) do
            {:ok, p} when is_map(p) -> p
            _ -> nil
          end
      end

    if params == nil do
      {nil, nil}
    else
      params = if bare?, do: Map.put(params, "bare", true), else: params
      {method, params}
    end
  end

  defp run(socket_path, method, params) do
    case Cavaco.Protocol.valid_method?(method) do
      false ->
        IO.puts(:stderr, "unknown method: #{method}")
        System.halt(2)

      true ->
        request = Cavaco.Protocol.encode_request(unique_id(), method, params)

        case connect_and_send(socket_path, request) do
          {:ok, response} ->
            IO.puts(response)

            case decode_ok(response) do
              true -> System.halt(0)
              false -> System.halt(1)
            end

          {:error, reason} ->
            IO.puts(:stderr, "server error: #{inspect(reason)}")
            System.halt(1)
        end
    end
  end

  defp connect_and_send(socket_path, request) do
    with {:ok, socket} <-
           :gen_tcp.connect({:local, socket_path}, 0, [:binary, active: false, packet: :line]),
         :ok <- :gen_tcp.send(socket, request <> "\n") do
      case :gen_tcp.recv(socket, 0, 5_000) do
        {:ok, line} ->
          :gen_tcp.close(socket)
          {:ok, String.trim(line)}

        {:error, reason} ->
          :gen_tcp.close(socket)
          {:error, reason}
      end
    else
      {:error, reason} -> {:error, reason}
    end
  end

  defp unique_id do
    8 |> :crypto.strong_rand_bytes() |> Base.encode16(case: :lower)
  end

  defp decode_ok(line) do
    case JSON.decode(line) do
      {:ok, %{"ok" => true}} -> true
      _ -> false
    end
  end

  defp handle_login([source]) do
    src = String.to_atom(source)

    case Cavaco.Auth.import_from(src) do
      {:ok, info} ->
        IO.puts("imported from #{source}: #{inspect(Map.keys(info))}")

      {:error, reason} ->
        IO.puts(:stderr, "import failed: #{inspect(reason)}")
        System.halt(1)
    end
  end

  defp handle_login(["--provider", provider, "--key", _key]) do
    # P0-6: the key is never stored — only the non-secret provider preference.
    :ok = Cavaco.Auth.login(provider)
    IO.puts("logged in to #{provider} (key resolved at runtime, not stored)")
  end

  defp handle_login(_) do
    IO.puts(
      :stderr,
      "usage: agent login pi  OR  agent login --provider P --key K (key ignored, resolved at runtime)"
    )

    System.halt(2)
  end

  defp usage do
    IO.puts(:stderr, "usage: agent.cli [--socket PATH] [--bare] METHOD [PROMPT_OR_JSON]")
  end
end
