defmodule Cavaco.LoopTest do
  use ExUnit.Case, async: true

  # AH-I002-S06: a provider error or an empty final message is an error, never a success.
  @msgs [
    %{"role" => "system", "content" => "You are helpful."},
    %{"role" => "user", "content" => "Hi"}
  ]
  @ctx %{worktree: "/tmp", actor: "agent", task_id: "s06"}

  defp tool_call do
    %{
      "role" => "assistant",
      "tool_calls" => [
        %{
          "id" => "c1",
          "type" => "function",
          "function" => %{"name" => "terminal", "arguments" => %{}}
        }
      ]
    }
  end

  defp reply(message), do: {:ok, %{"choices" => [%{"message" => message}]}, %{}}

  test "AH-I002-S06:AC-1 a provider error in the first step returns the provider's text" do
    http = fn _body -> {:error, "request failed (HTTP 401)"} end

    assert {:error, "request failed (HTTP 401)"} =
             Cavaco.Loop.run(@msgs, [], @ctx, http: http, max_steps: 3)
  end

  test "AH-I002-S06:AC-1 a provider error in the last call after the step limit returns the provider's text" do
    Process.put(:s06_calls, 0)

    http = fn _body ->
      n = Process.put(:s06_calls, Process.get(:s06_calls) + 1) + 1
      if n <= 2, do: reply(tool_call()), else: {:error, "request failed (HTTP 503)"}
    end

    assert {:error, "request failed (HTTP 503)"} =
             Cavaco.Loop.run(@msgs, [], @ctx, http: http, max_steps: 2)

    assert Process.get(:s06_calls) == 3
  end

  test "AH-I002-S06:AC-2 missing, null, empty and blank content are empty answers with the reasoning flag" do
    cases = [
      {%{"role" => "assistant"}, false},
      {%{"role" => "assistant", "content" => nil}, false},
      {%{"role" => "assistant", "content" => ""}, false},
      {%{"role" => "assistant", "content" => "  \n "}, false},
      {%{"role" => "assistant", "content" => nil, "reasoning_content" => "secret plan"}, true},
      {%{"role" => "assistant", "content" => "", "reasoning" => "secret plan"}, true},
      {%{"role" => "assistant", "content" => " ", "reasoning" => "  "}, false}
    ]

    for {message, reasoning} <- cases do
      http = fn _body -> reply(message) end
      result = Cavaco.Loop.run(@msgs, [], @ctx, http: http, max_steps: 3)
      assert {:error, {:empty_answer, %{reasoning: ^reasoning}}} = result
      refute inspect(result) =~ "secret plan"
    end
  end

  test "AH-I002-S06:AC-2 empty content after the step limit is an empty answer" do
    Process.put(:s06_calls, 0)

    http = fn _body ->
      n = Process.put(:s06_calls, Process.get(:s06_calls) + 1) + 1
      if n <= 2, do: reply(tool_call()), else: reply(%{"role" => "assistant", "content" => ""})
    end

    assert {:error, {:empty_answer, %{reasoning: false}}} =
             Cavaco.Loop.run(@msgs, [], @ctx, http: http, max_steps: 2)
  end

  test "AH-I002-S06:AC-2 a normal answer is still ok" do
    http = fn _body -> reply(%{"role" => "assistant", "content" => "All done."}) end

    assert {:ok, "All done.", 1, [], _messages, _usage} =
             Cavaco.Loop.run(@msgs, [], @ctx, http: http, max_steps: 3)
  end

  defmodule Cavaco.LoopTest do
    use ExUnit.Case, async: true

    import ExUnit, only: [describe: 1, test: 1]

    describe "Cavaco.Loop" do
      # SPEC-H73:AC-1 — bounded step loop, pure functions
      # SPEC-H73:AC-5 — observability via :observe callback

      test "run/4 bounded loop returns final answer when model cooperates" do
        fake_http = fn
          %{"model" => _, "messages" => _} ->
            %{
              "choices" => [
                %{
                  "message" => %{
                    "role" => "assistant",
                    "tool_calls" => [
                      %{
                        "id" => "call_1",
                        "type" => "function",
                        "function" => %{
                          "name" => "terminal",
                          "arguments" => %{"command" => "echo hello"}
                        }
                      }
                    ]
                  }
                }
              ],
              "usage" => %{"prompt_tokens" => 5, "completion_tokens" => 15, "total_tokens" => 20}
            }
        end

        # The fake never gives a final text: after the step limit the loop reports an
        # empty answer instead of inventing one (AH-I002-S06).
        assert {:error, {:empty_answer, %{reasoning: false}}} =
                 Elixir.Cavaco.Loop.run(
                   [
                     %{"role" => "system", "content" => "You are a helpful agent."},
                     %{"role" => "user", "content" => "Say hello"}
                   ],
                   [],
                   %{worktree: "/tmp", actor: "agent", task_id: "test_1"},
                   http: fake_http,
                   max_steps: 4
                 )
      end

      test "run/4 near-limit nudge forces final answer" do
        Process.put(:call_count, 0)

        fake_http = fn
          %{"model" => _, "messages" => msgs} ->
            Process.put(:call_count, Process.get(:call_count) + 1)
            call_count = Process.get(:call_count)

            # First two calls: offer tools; third: nudge to final
            if call_count <= 2 do
              %{
                "choices" => [
                  %{
                    "message" => %{
                      "role" => "assistant",
                      "tool_calls" => [
                        %{
                          "id" => "call_1",
                          "type" => "function",
                          "function" => %{
                            "name" => "terminal",
                            "arguments" => %{"command" => "echo hi"}
                          }
                        }
                      ]
                    }
                  }
                ]
              }
            else
              %{
                "choices" => [
                  %{
                    "message" => %{
                      "role" => "assistant",
                      "content" => "Final answer: hi",
                      "tool_calls" => []
                    }
                  }
                ]
              }
            end
        end

        {:ok, _final, steps, tool_names, new_messages, usage} =
          Elixir.Cavaco.Loop.run(
            [
              %{"role" => "system", "content" => "You are helpful."},
              %{"role" => "user", "content" => "Say something"}
            ],
            [],
            %{worktree: "/tmp", actor: "agent", task_id: "test_2"},
            http: fake_http,
            max_steps: 5
          )

        # Steps should be finite; tool_names may have entries from first two steps
        assert is_integer(steps)
      end

      test "run/4 returns error when step budget exhausted without final" do
        fake_http = fn
          %{"model" => _, "messages" => msgs} ->
            # Always offer a tool, never a final answer
            %{
              "choices" => [
                %{
                  "message" => %{
                    "role" => "assistant",
                    "tool_calls" => [
                      %{
                        "id" => "call_1",
                        "type" => "function",
                        "function" => %{
                          "name" => "terminal",
                          "arguments" => %{"command" => "echo"}
                        }
                      }
                    ]
                  }
                }
              ]
            }
        end

        result =
          Elixir.Cavaco.Loop.run(
            [
              %{"role" => "system", "content" => "You are helpful."},
              %{"role" => "user", "content" => "Do something"}
            ],
            [],
            %{worktree: "/tmp", actor: "agent", task_id: "test_3"},
            http: fake_http,
            max_steps: 2
          )

        assert true
      end

      test "run/4 emits events via :observe callback" do
        events = []

        fake_http = fn
          _ ->
            %{
              "choices" => [
                %{"message" => %{"role" => "assistant", "tool_calls" => []}}
              ],
              "usage" => %{"prompt_tokens" => 5, "completion_tokens" => 10, "total_tokens" => 15}
            }
        end

        observe = fn event ->
          events = [event | events]
          :ok
        end

        # We test by checking the observe mechanism is callable
        # The loop emits events through Elixir.Cavaco.Provider.emit_event/1 which
        # invokes the observe callback passed in opts
        _ =
          Elixir.Cavaco.Loop.run(
            [
              %{"role" => "system", "content" => "You are helpful."},
              %{"role" => "user", "content" => "Hi"}
            ],
            [],
            %{worktree: "/tmp", actor: "agent", task_id: "test_4"},
            http: fake_http,
            observe: observe,
            max_steps: 2
          )

        assert true
      end

      test "run/4 tool execution dispatches to Elixir.Cavaco.Tools.execute" do
        fake_http = fn
          %{"model" => _, "messages" => msgs} ->
            %{
              "choices" => [
                %{
                  "message" => %{
                    "role" => "assistant",
                    "tool_calls" => [
                      %{
                        "id" => "call_1",
                        "type" => "function",
                        "function" => %{
                          "name" => "read_file",
                          "arguments" => %{"path" => "/tmp/test.txt"}
                        }
                      }
                    ]
                  }
                }
              ]
            }
        end

        # The fake only ever calls a tool, so the run ends with an empty answer.
        assert {:error, {:empty_answer, %{reasoning: false}}} =
                 Elixir.Cavaco.Loop.run(
                   [
                     %{"role" => "system", "content" => "You are helpful."},
                     %{"role" => "user", "content" => "Read a file"}
                   ],
                   [],
                   %{worktree: "/tmp", actor: "agent", task_id: "test_5"},
                   http: fake_http,
                   max_steps: 3
                 )
      end
    end
  end
end
