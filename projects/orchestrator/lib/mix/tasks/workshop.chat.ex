defmodule Mix.Tasks.Workshop.Chat do
  use Mix.Task

  @shortdoc "Interactive chat with the built-in agent"

  def run(args) do
    {opts, _, _} = OptionParser.parse(args, strict: [workdir: :string, model: :string])
    workdir = Keyword.get(opts, :workdir, File.cwd!())
    model = Keyword.get(opts, :model, "openai/gpt-4o-mini")

    {:ok, _} = Application.ensure_all_started(:workshop)
    Workshop.Extensions.load(Path.join(workdir, "extensions"))

    system = %{"role" => "system", "content" => Workshop.Agent.system_prompt()}
    messages = [system]

    IO.puts("Workshop chat. Type /exit to quit.")

    chat_loop(messages, workdir, model)
  end

  defp chat_loop(messages, workdir, model) do
    input = IO.gets("> ") |> to_string() |> String.trim()

    cond do
      input == "" ->
        chat_loop(messages, workdir, model)

      input == "/exit" ->
        :ok

      true ->
        user_msg = %{"role" => "user", "content" => input}
        msgs = messages ++ [user_msg]

        case Workshop.Agent.turn(msgs, workdir: workdir, model: model) do
          {:ok, final, new_msgs} ->
            IO.puts(final)
            chat_loop(new_msgs, workdir, model)

          {:error, reason} ->
            IO.puts("Error: #{inspect(reason)}")
            chat_loop(messages, workdir, model)
        end
    end
  end
end
