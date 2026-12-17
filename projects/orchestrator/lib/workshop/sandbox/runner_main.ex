defmodule Workshop.Sandbox.RunnerMain do
  @moduledoc """
  Entry point for the isolated runner process.

  Reads script from `RUNNER_SCRIPT_PATH` env var, evaluates it with an injected
  `cap/2` function that speaks JSON-lines over stdio (stdout=request, stdin=reply).
  Never returns to caller; exits on script completion or error.
  """

  @spec main() :: no_return()
  def main do
    script_path = System.get_env("RUNNER_SCRIPT_PATH")

    case script_path do
      nil ->
        System.halt(1)

      "" ->
        System.halt(1)

      path ->
        case File.read(path) do
          {:ok, source} ->
            run_script(source)

          {:error, reason} ->
            IO.puts(JSON.encode!(%{"error" => "cannot_read_script", "reason" => inspect(reason)}))
            System.halt(1)
        end
    end
  end

  defp run_script(source) do
    # Parse and validate first
    case Workshop.Sandbox.ScriptPolicy.validate(source) do
      {:ok, ast} ->
        # Transform AST to qualify cap/2 calls with module name
        transformed_ast = transform_cap_calls(ast)

        # Evaluate the script with qualified cap calls
        try do
          {_result, _binding} = Code.eval_quoted(transformed_ast, [], __ENV__)
          System.halt(0)
        catch
          kind, reason ->
            IO.puts(
              JSON.encode!(%{
                "error" => "script_eval_failed",
                "kind" => inspect(kind),
                "reason" => inspect(reason)
              })
            )

            System.halt(1)
        end

      {:error, reason} ->
        IO.puts(JSON.encode!(%{"error" => "script_validation_failed", "reason" => reason}))
        System.halt(1)
    end
  end

  # Transform cap(...) calls to Workshop.Sandbox.RunnerMain.cap(...)
  defp transform_cap_calls(ast) do
    Macro.postwalk(ast, fn
      {:cap, meta, args} when is_list(args) ->
        {:., meta,
         [
           {:__aliases__, meta, [:Workshop, :Sandbox, :RunnerMain]},
           :cap
         ]}
        |> then(fn fun_ref ->
          {fun_ref, meta, args}
        end)

      node ->
        node
    end)
  end

  # Injected capability function - available to evaluated scripts
  @spec cap(String.t(), map()) :: term()
  def cap(name, args) do
    request = %{
      "id" => make_ref() |> :erlang.phash2() |> Integer.to_string(),
      "cap" => name,
      "v" => 1,
      "args" => args
    }

    # Write request to stdout (JSON-lines)
    IO.puts(JSON.encode!(request))

    # Read reply from stdin (blocking)
    case IO.gets("") do
      :eof ->
        System.halt(1)

      {:error, _reason} ->
        System.halt(1)

      nil ->
        System.halt(1)

      line ->
        case JSON.decode(String.trim(line)) do
          {:ok, %{"ok" => true, "result" => result}} ->
            result

          {:ok, %{"ok" => false, "error" => error}} ->
            # Return error map to script instead of halting
            error

          {:ok, other} ->
            IO.puts(JSON.encode!(%{"error" => "invalid_response", "details" => inspect(other)}))
            System.halt(1)

          {:error, reason} ->
            IO.puts(JSON.encode!(%{"error" => "invalid_json", "reason" => reason}))
            System.halt(1)
        end
    end
  end
end
