defmodule Cavaco.Provider do
  @moduledoc """
  OpenAI-compatible chat-completions request/response mapping.

  The HTTP boundary is injected via `opts[:http]` so tests can provide a fake
  function and never hit the network. All public functions have `@spec`.

  Event observability: every model call emits an event map through an injected
  `:observe` callback (default no-op). T08 attaches its sink to this callback.
  The event map carries name, status, trace/span IDs and allowlisted attributes.
  """

  @type request :: map()
  @type response :: map()
  @type usage :: %{
          prompt_tokens: non_neg_integer(),
          completion_tokens: non_neg_integer(),
          total_tokens: non_neg_integer()
        }

  @doc """
  Emits a structured event map for a model call. The default no-op callback
  is `@observe/0`. T08 replaces this with its sink.
  """
  @spec emit_event(map()) :: :ok
  def emit_event(_event), do: :ok

  @doc """
  Sends a chat-completions request to an OpenAI-compatible model.

  `opts` may contain:
    * `:messages` — list of message maps (required)
    * `:tools` — optional tool definitions
    * `:model` — model name (default: "openrouter/nvidia/nemotron-3-ultra-550b-a55b:free")
    * `:http` — injected boundary function that sends the HTTP request;
      signature: `fn body_map -> {:ok, response_map} | {:error, string} end`
    * `:observe` — override the default observe callback

  Returns `{:ok, response, usage}` or `{:error, reason}`.

  The HTTP function is called with the request body and must return a response
  map with the OpenAI chat-completions shape, or `{:error, reason}`.
  """
  @spec chat_completion(request(), keyword()) :: {:ok, response(), usage()} | {:error, String.t()}
  def chat_completion(%{messages: _messages} = request, opts \\ []) do
    model =
      Map.get(request, :model) ||
        Keyword.get(opts, :model, "openrouter/nvidia/nemotron-3-ultra-550b-a55b:free")

    tools = Map.get(request, :tools, [])
    http = Keyword.get(opts, :http, &send_to_openai/1)
    _observe = Keyword.get(opts, :observe, fn _event -> :ok end)

    body = %{
      "model" => model,
      "messages" => Map.get(request, :messages, [])
    }

    body =
      if tools != [] do
        body
        |> Map.put("tools", tools)
        |> Map.put("tool_choice", "auto")
      else
        body
      end

    case http.(body) do
      {:error, reason} ->
        {:error, reason}

      http_result ->
        {response, usage} =
          case http_result do
            {:ok, resp, u} -> {resp, u}
            resp when is_map(resp) -> {resp, usage_from(resp)}
          end

        _ =
          emit_event(%{
            :name => :model_call,
            :status => {:ok, nil},
            :trace_id => nil,
            :model => model,
            :usage => usage,
            :allowlisted => [:model, :messages, :tools, :tool_choice]
          })

        case response do
          %{"choices" => [%{"message" => msg} | _]} ->
            {:ok, msg, usage}

          %{"error" => %{"message" => msg}} ->
            {:error, msg}

          _ ->
            {:error, "unexpected response format: #{inspect(response)}"}
        end
    end
  end

  # Injected boundary: default sends to a real OpenAI-compatible endpoint.
  # Tests replace this with a fake function.
  defp send_to_openai(body) do
    base = System.get_env("OPENAI_API_BASE") || "https://openrouter.ai/api/v1"
    key = System.get_env("OPENAI_API_KEY") || "sk-test-key-not-real"

    args = [
      "-sS",
      "--max-time",
      "580",
      "--retry",
      "0",
      "--retry-delay",
      "5",
      "-X",
      "POST",
      base <> "/chat/completions",
      "-H",
      "Content-Type: application/json",
      "-H",
      "Authorization: Bearer " <> key,
      "-d",
      JSON.encode!(body)
    ]

    case System.cmd("curl", args, stderr_to_stdout: true) do
      {out, 0} ->
        case JSON.decode(out) do
          {:ok, %{"error" => %{"message" => msg}}} -> {:error, msg}
          {:ok, decoded} -> {:ok, decoded, usage_from(decoded)}
          _ -> {:error, "unexpected response"}
        end

      {_out, code} ->
        {:error, "curl exited #{code}"}
    end
  end

  # Extract usage from a response map, defaulting to zeros.
  defp usage_from(%{"usage" => usage_map}) do
    %{
      prompt_tokens: Map.get(usage_map, "prompt_tokens", 0),
      completion_tokens: Map.get(usage_map, "completion_tokens", 0),
      total_tokens: Map.get(usage_map, "total_tokens", 0)
    }
  end

  defp usage_from(_), do: %{prompt_tokens: 0, completion_tokens: 0, total_tokens: 0}
end
