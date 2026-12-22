defmodule Mix.Tasks.Cavaco.Serve do
  @moduledoc """
  Starts the cavaco Unix-socket server (SPEC-H73 T05).

  Usage: mix cavaco.serve [--socket PATH]
  """

  use Mix.Task
  @requirements ["app.start"]

  @shortdoc "Start the cavaco Unix-socket server"

  @switches [socket: :string]

  @impl Mix.Task
  def run(args) do
    {opts, _positional, _invalid} = OptionParser.parse(args, strict: @switches)
    socket_path = Keyword.get(opts, :socket)

    server_opts = if socket_path, do: [socket_path: socket_path], else: []
    {:ok, _pid} = Cavaco.Server.start_link(server_opts)

    Mix.shell().info("cavaco server listening")

    Process.sleep(:infinity)
  end
end
