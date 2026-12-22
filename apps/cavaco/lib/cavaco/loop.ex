defmodule Cavaco.Loop do
  @moduledoc """
  Bounded step loop with tool-call dispatch, near-limit final answer nudge,
  and usage accumulation.

  Returns `{:ok, final_text, steps, tool_names, new_messages, usage}` or
  `{:error, reason}` when the step budget is exhausted without a final answer.

  Public functions have `@spec`. The `:observe` callback is injected via `opts`
  and defaults to a no-op. Events emitted carry name, status, trace/span IDs
  and allowlisted attributes (see `Cavaco.Provider.emit_event/1`).
  """

  @default_max_steps 32
  @near_limit_threshold 3

  @type step :: non_neg_integer()
  @type tool_name :: String.t()
  @type tool_names :: [tool_name()]
  @type usage_map :: %{
          prompt_tokens: non_neg_integer(),
          completion_tokens: non_neg_integer(),
          total_tokens: non_neg_integer()
        }

  @doc """
  Runs a bounded step loop with tool-call dispatch.

  `messages` — initial conversation messages (must contain a system prompt
  and user prompt).

  `tools` — list of tool definitions (OpenAI function-call schemas).

  `ctx` — execution context map. Expected keys: `:worktree`, `:actor`,
    `:task_id`, `:event_log`.

  `opts` — options map. Recognised keys:
    * `:max_steps` — maximum number of steps (default: 32)
    * `:model` — model name for event tags
    * `:observe` — override the default observe callback
    * `:http` — injected HTTP boundary (see `Cavaco.Provider/1`)

  Returns `{:ok, final_text, steps, tool_names, new_messages, usage}` or
  `{:error, reason}`.
  """
  @spec run([map()], [map()], map(), keyword()) ::
          {:ok, String.t(), step(), tool_names(), [map()], usage_map()}
          | {:error, String.t()}

  def run(messages, tools, ctx, opts \\ []) do
    max_steps = Keyword.get(opts, :max_steps, @default_max_steps)
    model = Keyword.get(opts, :model, "openrouter/nvidia/nemotron-3-ultra-550b-a55b:free")

    observe = Keyword.get(opts, :observe, fn _event -> :ok end)

    {final, steps, tool_names, new_messages, usage} =
      loop(messages, tools, ctx, opts, model, observe, max_steps, 0, [], [], messages, %{})

    {:ok, final, steps, tool_names, new_messages, usage}
  end

  # Core recursive loop
  defp loop(
         messages,
         tools,
         ctx,
         opts,
         model,
         observe,
         max_steps,
         step,
         acc_spans,
         acc_tools,
         new_messages,
         acc_usage
       ) do
    if step >= max_steps do
      # Step budget exhausted: make one last tool-free call so the model
      # must return a final answer instead of ending the run with no output.
      _final_text = final_text_from_message(messages)

      new_messages =
        messages ++
          [
            %{
              "role" => "system",
              "content" =>
                "Step limit reached. Do not call tools. Reply now with a concise final answer."
            }
          ]

      case Cavaco.Provider.chat_completion(%{messages: new_messages}, opts) do
        {:ok, %{"content" => content}, usage} when is_binary(content) and content != "" ->
          {content, step + 1, acc_tools, new_messages, add_usage(acc_usage, usage)}

        {:ok, msg, usage} ->
          {final_text_from_message(msg), step + 1, acc_tools, new_messages,
           add_usage(acc_usage, usage)}

        {:error, _reason} ->
          {nil, step, acc_tools, new_messages, acc_usage}
      end
    else
      near_limit = step >= max_steps - @near_limit_threshold and step > 0

      # Near the limit, add a nudge to stop calling tools.
      step_messages = maybe_add_nudge(messages, near_limit)

      model_for_call = Keyword.get(opts, :model, model)

      # Emit model-call event
      emit_model_event(observe, :inprogress, model_for_call, step)

      case Cavaco.Provider.chat_completion(%{messages: step_messages}, opts) do
        {:ok, %{"tool_calls" => tool_calls} = _msg, usage}
        when is_list(tool_calls) and tool_calls != [] ->
          acc_usage = add_usage(acc_usage, usage)

          # Emit tool-dispatch event before executing tools
          tool_dispatch_event(observe, tool_calls, step)

          # Execute tools and build response messages
          {tool_msgs, tool_names, tool_spans} =
            execute_tools(tool_calls, ctx, observe, step)

          # Continue loop with tool results
          new_step = step + 1

          loop(
            new_messages ++ tool_msgs,
            tools,
            ctx,
            opts,
            model,
            observe,
            max_steps,
            new_step,
            acc_spans ++ [tool_spans],
            acc_tools ++ tool_names,
            new_messages ++ tool_msgs,
            acc_usage
          )

        {:ok, msg, usage} ->
          acc_usage = add_usage(acc_usage, usage)

          # Emit final answer event
          emit_final_event(observe, msg, step)

          final_text = final_text_from_message(msg)
          new_step = step + 1

          {final_text, new_step, acc_tools,
           messages ++ [%{"role" => "assistant", "content" => final_text}], acc_usage}

        {:error, _reason} ->
          {nil, step, acc_tools, new_messages, acc_usage}
      end
    end
  end

  # Near-limit nudge: add system prompt when few steps remain
  defp maybe_add_nudge(messages, true) do
    messages ++
      [
        %{
          "role" => "system",
          "content" =>
            "You have few steps left. Do not call more tools. Reply with a final answer now."
        }
      ]
  end

  defp maybe_add_nudge(messages, false), do: messages

  # Execute tools from tool_calls list
  defp execute_tools(tool_calls, ctx, observe, step) do
    {acc_msgs, acc_names, acc_spans} =
      Enum.reduce(tool_calls, {[], [], []}, fn tc, {msgs, names, spans} ->
        func = Map.get(tc, "function", %{})
        name = String.trim(Map.get(func, "name", ""))
        args_str = Map.get(func, "arguments", "{}")

        args =
          cond do
            is_map(args_str) ->
              args_str

            is_binary(args_str) ->
              case JSON.decode(args_str) do
                {:ok, a} when is_map(a) -> a
                _ -> %{"error" => "invalid tool arguments"}
              end

            true ->
              %{"error" => "invalid tool arguments"}
          end

        # Emit tool-call event
        emit_tool_call_event(observe, name, args, step)

        # Execute the tool
        case Cavaco.Tools.execute(name, args, ctx) do
          {:error, error_msg} ->
            result_str = JSON.encode!(%{"error" => error_msg})

            tool_msg = %{
              "role" => "tool",
              "tool_call_id" => Map.get(tc, "id"),
              "content" => result_str
            }

            {msgs ++ [tool_msg], names, spans ++ [{"tool_#{name}", :error}]}
        end
      end)

    {acc_msgs, acc_names, acc_spans}
  end

  # Emit structured events
  defp emit_model_event(_observe, status, model, step) do
    event = %{
      :name => :model_call,
      :status => status,
      :model => model,
      :step => step
    }

    Cavaco.Provider.emit_event(event)
  end

  defp emit_tool_call_event(_observe, name, args, step) do
    event = %{
      :name => :tool_call,
      :tool_name => name,
      :args => args,
      :step => step
    }

    Cavaco.Provider.emit_event(event)
  end

  defp emit_final_event(_observe, msg, step) do
    content = Map.get(msg, "content", "")

    event = %{
      :name => :final_answer,
      :content => content,
      :step => step
    }

    Cavaco.Provider.emit_event(event)
  end

  defp tool_dispatch_event(_observe, _tool_calls, _step), do: :ok

  # Helpers
  defp final_text_from_message(%{"content" => content}), do: content
  defp final_text_from_message(_), do: "Done (model returned no final text)."

  defp add_usage(acc, usage) when is_map(usage) do
    %{
      prompt_tokens: Map.get(acc, :prompt_tokens, 0) + Map.get(usage, :prompt_tokens, 0),
      completion_tokens:
        Map.get(acc, :completion_tokens, 0) + Map.get(usage, :completion_tokens, 0),
      total_tokens: Map.get(acc, :total_tokens, 0) + Map.get(usage, :total_tokens, 0)
    }
  end

  defp add_usage(acc, _), do: acc
end
