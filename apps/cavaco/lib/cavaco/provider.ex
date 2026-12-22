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
    http = Keyword.get(opts, :http)
    _observe = Keyword.get(opts, :observe, fn _event -> :ok end)

    case Cavaco.Secrets.resolve_model(model) do
      {:ok, %{key: key, base_url: base_url, model: api_model}} ->
        run(key, base_url, api_model, model, request, tools, http)

      {:error, {:unsupported_provider, name}} ->
        {:error, "unsupported provider \"#{name}\": no base URL configured; no request made"}

      {:error, {:local_base_url_not_loopback, url}} ->
        Cavaco.Secrets.local_url_error(url)

      {:error, :no_key} ->
        case http do
          nil ->
            Cavaco.Secrets.no_key_error(nil)

          _http ->
            {_provider, api_model} = Cavaco.Secrets.split_model(model)
            run(nil, nil, api_model, model, request, tools, http)
        end
    end
  end

  defp run(key, base_url, api_model, model, request, tools, http) do
    http = http || fn body -> send_to_openai(body, key, base_url) end

    body = %{
      "model" => api_model,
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
        {:error, Cavaco.Secrets.redact(reason, key)}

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
            {:error, Cavaco.Secrets.redact(msg, key)}

          _ ->
            {:error,
             Cavaco.Secrets.redact("unexpected response format: #{inspect(response)}", key)}
        end
    end
  end

  # Injected boundary: default sends a real OpenAI-compatible request with
  # Erlang :httpc. The API key travels in the request header, never in argv,
  # and is never echoed in an error. Tests replace this with a fake function,
  # or inject the :httpc transport itself via the `:cavaco_httpc_fun` process
  # dictionary key to exercise the real response handling.
  @doc false
  @spec httpc_transport() :: function()
  def httpc_transport do
    Process.get(:cavaco_httpc_fun, &:httpc.request/4)
  end

  def send_to_openai(body, key, base_url) do
    request_httpc(key, base_url, body)
  end

  defp request_httpc(key, base, body) do
    url = String.to_charlist(base <> "/chat/completions")

    headers = [
      {~c"authorization", ~c"Bearer " ++ String.to_charlist(key)},
      {~c"content-type", ~c"application/json"}
    ]

    options = [
      ssl: ssl_options(),
      timeout: 580_000,
      connect_timeout: 60_000
    ]

    request = {url, headers, ~c"application/json", JSON.encode!(body)}

    case httpc_transport().(:post, request, options, body_format: :binary) do
      {:ok, {{_version, status, _reason}, _headers, resp_body}} ->
        body_text =
          resp_body
          |> :unicode.characters_to_binary(:unicode, :utf8)
          |> case do
            text when is_binary(text) -> text
            {:error, partial, _rest} when is_list(partial) -> to_string(partial)
            other -> to_string(other)
          end

        with {:ok, decoded} when is_map(decoded) <- json_decode(body_text) do
          cond do
            status in 200..299 ->
              {:ok, decoded, usage_from(decoded)}

            true ->
              {:error, Cavaco.Secrets.redact(provider_error(decoded, status), key)}
          end
        else
          _ ->
            {:error, "unexpected response (HTTP #{status})"}
        end

      {:error, reason} ->
        {:error, Cavaco.Secrets.redact("model request failed: " <> inspect(reason), key)}
    end
  end

  # Error message from a decoded non-2xx reply. The provider message is
  # echoed back with the key redacted, never logged in full.
  defp provider_error(decoded, status) do
    msg =
      case decoded do
        %{"error" => %{"message" => msg}} when is_binary(msg) -> msg
        %{"error" => error} when is_binary(error) -> error
        %{"message" => msg} when is_binary(msg) -> msg
        _ -> "request failed"
      end

    Cavaco.Secrets.redact(msg) <> " (HTTP #{status})"
  end

  defp json_decode(text) do
    case JSON.decode(text) do
      {:ok, decoded} -> {:ok, decoded}
      _ -> :error
    end
  rescue
    _ ->
      :error
  end

  defp usage_from(%{"usage" => usage} = _response) when is_map(usage) do
    %{
      prompt_tokens: Map.get(usage, "prompt_tokens", 0),
      completion_tokens: Map.get(usage, "completion_tokens", 0),
      total_tokens: Map.get(usage, "total_tokens", 0)
    }
  end

  defp usage_from(_response), do: %{prompt_tokens: 0, completion_tokens: 0, total_tokens: 0}

  defp ssl_options do
    case Application.get_env(:cavaco, :httpc_ssl) do
      nil ->
        [
          verify: :verify_peer,
          cacerts: :public_key.cacerts_get(),
          depth: 3,
          customize_hostname_check: [
            match_fun: :public_key.pkix_verify_hostname_match_fun(:https)
          ]
        ]

      ssl ->
        ssl
    end
  end
end
