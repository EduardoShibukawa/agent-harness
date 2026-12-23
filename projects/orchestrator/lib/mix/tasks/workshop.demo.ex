defmodule Mix.Tasks.Workshop.Demo do
  @moduledoc """
  mix workshop.demo --fixture <git repo> — drives the SPEC-H62 first vertical slice:
  intent -> design -> JUDGE -> task -> sandboxed runner edit -> harness.fast_check ->
  harness.verify receipt -> AC verifier -> risk -> injected failure + escalation ->
  human answer -> local PR contract. No model calls, no push, never merges.
  """
  use Mix.Task
  @requirements ["app.start"]
  @shortdoc "Run the workshop vertical-slice demo on a fixture repo (no push, no merge)"

  alias Mix.Tasks.Workshop.Answer
  alias Workshop.Capabilities.Registry
  alias Workshop.Intent.Workflow
  alias Workshop.Pipeline.Judge
  alias Workshop.Review.PrContract
  alias Workshop.Sandbox.Host
  alias Workshop.State.EventLog
  alias Workshop.Tasks.Runner
  alias Workshop.Trace.{Context, Span}
  alias Workshop.Verify.AcVerifier
  alias Cavaco.Loop, as: CavacoLoop

  @intent_id "demo-intent"
  @demo_edit "lib/demo_edit.ex"
  @default_model "openrouter/nvidia/nemotron-3-ultra-550b-a55b:free"

  @impl Mix.Task
  def run(args) do
    {opts, _rest, _invalid} =
      OptionParser.parse(args, strict: [fixture: :string, model: :string, real: :boolean])

    case run(Keyword.get(opts, :fixture, File.cwd!()), Keyword.take(opts, [:model, :real])) do
      {:ok, report} -> IO.puts(JSON.encode!(Map.drop(report, [:escalation_packet])))
      {:error, reason} -> Mix.raise("workshop.demo failed: #{inspect(reason)}")
    end
  end

  @doc """
  Runs the slice against `fixture`. Options: `:event_log` (name), `:host_opts` (passed to
  `Host.run_script/3`; the sandboxed launcher is the default), `:real` (external design model
  + external judge), `:command` (judge command for `Workshop.Pipeline.Judge`), `:http`
  (injected model boundary). Returns `stopped_at: :fast_check` when the focused tests fail;
  no `harness.verify` call happens in that case. Returns `stopped_at: :judge` when the
  external judge does not return `:pass` (fail closed).
  """
  @spec run(String.t(), keyword()) :: {:ok, map()} | {:error, term()}
  def run(fixture, opts) do
    real = Keyword.get(opts, :real, false)

    if real do
      key = System.get_env("OPENAI_API_KEY")

      if is_nil(key) or key == "" do
        Mix.raise("workshop.demo --real requires OPENAI_API_KEY (or run agent login)")
      end
    end

    log = Keyword.get(opts, :event_log, EventLog)
    meta = %{actor: "demo", human_approved: true}

    # One trace per attempt: workshop.intent is the root context. workshop.task is the
    # root span (no parentSpanId, so trace_coverage stays 1.0) and links to the intent
    # for intent-level correlation (SPEC-H63 §2.1).
    trace = Context.new()

    intent_span =
      Span.start(
        name: "workshop.intent",
        trace_id: trace.trace_id,
        attributes: %{
          "workshop.intent_id" => @intent_id,
          "workshop.spec_id" => "SPEC-H62",
          "workshop.autonomy_level" => "L1",
          "workshop.risk_class" => "high",
          "workshop.repo" => "fixture",
          "workshop.profile" => "demo"
        }
      )

    task_span =
      Span.start(
        name: "workshop.task",
        trace_id: trace.trace_id,
        links: [%{trace_id: trace.trace_id, span_id: intent_span.span_id}],
        attributes: %{
          "workshop.task_id" => "demo-primary",
          "workshop.intent_id" => @intent_id,
          "workshop.attempt" => 1
        }
      )

    packet =
      if real do
        generate_design_packet(opts)
      else
        {:ok, design_packet()}
      end

    with {:ok, packet} <- packet,
         {:ok, _} <- Workflow.record_intent(@intent_id, intent_params(), meta, log),
         {:ok, _} <- Workflow.submit_design(@intent_id, packet, meta, log),
         {:ok, judge_result} <- judge_gate(packet, real, opts, log),
         {:ok, _} <-
           Workflow.judge(@intent_id, packet, [validation_verdict(judge_result)], meta, log),
         {:ok, [primary, secondary]} <-
           Workflow.materialize(@intent_id, packet, meta, log),
         :ok <- create_task_streams([primary, secondary], log) do
      ctx = %{worktree: fixture, actor: "demo", task_id: primary.id, event_log: log}

      case Runner.run(primary.id, log, edit_work(ctx, opts), runner_meta(primary)) do
        {:ok, _} -> finish(fixture, primary, secondary, ctx, intent_span, task_span)
        {:error, _} -> {:ok, report(log, :fast_check, %{span_completeness: 0})}
      end
    end
  end

  # Runner work: sandboxed read, fixture edit, then the focused fast-check tier.
  defp edit_work(ctx, opts) do
    host_ctx = Map.merge(ctx, %{traceparent: nil, tracestate: nil})
    script = ~s|cap("repo.read_file", %{"path" => "mix.exs"})|

    fn _view ->
      with {:ok, _} <- Host.run_script(script, host_ctx, Keyword.get(opts, :host_opts, [])) do
        File.write!(Path.join(ctx.worktree, @demo_edit), "defmodule DemoEdit do\nend\n")
        request = %{"id" => "fast", "cap" => "harness.fast_check", "v" => 1}

        case Registry.call(Map.put(request, "args", %{"files" => [@demo_edit]}), ctx) do
          %{ok: true, result: %{diagnostics: []}} -> {:ok, :edited}
          failed -> {:error, {:fast_check_failed, failed}}
        end
      end
    end
  end

  defp finish(fixture, primary, secondary, ctx, intent_span, task_span) do
    capability_span =
      Span.start(
        name: "workshop.capability",
        trace_id: task_span.trace_id,
        parent_span_id: task_span.span_id,
        attributes: %{"gen_ai.tool.name" => "harness.verify"}
      )

    agent_span =
      Span.start(
        name: "agent.task",
        trace_id: task_span.trace_id,
        parent_span_id: task_span.span_id,
        attributes: %{
          "gen_ai.operation.name" => "invoke_agent",
          "gen_ai.system" => "hkit",
          "orca.agent" => "workshop-demo",
          "workshop.task_id" => primary.id
        }
      )

    traceparent = "00-#{task_span.trace_id}-#{capability_span.span_id}-01"
    request = %{"id" => "verify", "cap" => "harness.verify", "v" => 1, "args" => %{}}

    with %{ok: true, result: verify} <-
           Registry.call(request, Map.put(ctx, "traceparent", traceparent)),
         acs = Enum.map(primary.acs, &%{id: &1["id"], recipe: &1["recipe"]}),
         {:ok, ac_result} <-
           AcVerifier.verify(%{task_id: primary.id, acs: acs, actor: "demo"}, fixture, "verifier"),
         {:ok, _} <-
           append_task_event(ctx.event_log, primary.id, "risk.recorded", %{
             class: risk_class(fixture, primary)
           }),
         {:error, :work_failed} <-
           Runner.run(
             secondary.id,
             ctx.event_log,
             fn _ -> {:error, :injected_failure} end,
             runner_meta(secondary)
           ),
         {:ok, escalation} <- find_event(ctx.event_log, "escalation.opened"),
         # Emitted at the moment the escalation.opened event is recorded.
         escalation_span =
           Span.start(
             name: "workshop.escalation",
             trace_id: task_span.trace_id,
             parent_span_id: task_span.span_id,
             attributes: %{
               "workshop.escalation.reason" => "injected_failure",
               "workshop.escalation.risk_class" => Atom.to_string(primary.risk_class),
               "workshop.escalation.packet_hash" => packet_hash(escalation.payload["packet"])
             }
           ),
         {:ok, _} <-
           Answer.answer(escalation.payload["escalation_id"], "close", "owner", ctx.event_log),
         {:ok, pr_path} <- write_pr(fixture, primary, verify, ctx.event_log, task_span.trace_id) do
      hkit_span =
        Span.start(
          name: "hkit.verify",
          trace_id: task_span.trace_id,
          parent_span_id: capability_span.span_id,
          attributes: %{
            "hkit.verdict" => verify.verdict,
            "hkit.receipt_hash" => verify.receipt_hash
          }
        )

      escalation_span =
        Span.finish(
          escalation_span,
          attributes: %{
            "workshop.escalation.answer" => "close",
            "workshop.escalation.time_to_answer_ms" => 0
          },
          status: :ok
        )

      spans = [
        Span.finish(intent_span, status: :ok),
        Span.finish(task_span, status: :ok),
        Span.finish(capability_span, status: :ok),
        Span.finish(agent_span, status: :ok),
        escalation_span,
        Span.finish(hkit_span, status: :ok)
      ]

      trace_path = Path.join(fixture, ".storage/orchestrator/trace/demo.json")
      {:ok, ^trace_path} = Span.write_spans(spans, trace_path)
      complete = Enum.count(spans, &(&1._dropped_count == 0 and &1.status == :ok))

      extra = %{
        verify: verify,
        ac_verdict: ac_result.done.verdict,
        pr_path: pr_path,
        trace_path: trace_path
      }

      {:ok,
       report(
         ctx.event_log,
         nil,
         Map.put(extra, :span_completeness, div(complete * 100, length(spans)))
       )}
    end
  end

  defp report(log, stopped_at, extra) do
    {:ok, events} = EventLog.read_all(0, log)
    packet = Enum.find_value(events, &(&1.type == "escalation.opened" && &1.payload["packet"]))

    Map.merge(extra, %{
      stopped_at: stopped_at,
      event_types: Enum.map(events, & &1.type),
      escalation_packet: packet
    })
  end

  defp packet_hash(packet) when is_map(packet),
    do: :crypto.hash(:sha256, JSON.encode!(packet)) |> Base.encode16(case: :lower)

  defp packet_hash(_), do: ""

  defp create_task_streams(tasks, log) do
    Enum.reduce_while(tasks, :ok, fn task, :ok ->
      payload = %{task_id: task.id, risk_class: Atom.to_string(task.risk_class)}

      case EventLog.append("task:" <> task.id, 0, "TaskCreated", payload, %{actor: "demo"}, log) do
        {:ok, _} -> {:cont, :ok}
        {:error, reason} -> {:halt, {:error, {:task_stream, reason}}}
      end
    end)
  end

  defp runner_meta(task), do: %{actor: "demo", risk_class: task.risk_class}

  defp append_task_event(log, task_id, type, payload) do
    {:ok, events} = EventLog.read_stream("task:" <> task_id, log)

    EventLog.append(
      "task:" <> task_id,
      length(events),
      type,
      Map.put(payload, :task_id, task_id),
      %{actor: "demo"},
      log
    )
  end

  defp find_event(log, type) do
    {:ok, events} = EventLog.read_all(0, log)

    case Enum.find(events, &(&1.type == type)) do
      nil -> {:error, {:missing_event, type}}
      event -> {:ok, event}
    end
  end

  # `hkit risk --diff` is a true external; when it gives no class we keep the task's own.
  defp risk_class(fixture, task) do
    {output, _exit} =
      System.cmd("hkit", ["risk", "--diff", "--json", "--repo", fixture], stderr_to_stdout: true)

    case JSON.decode(output) do
      {:ok, %{"class" => class}} when is_binary(class) -> class
      _ -> Atom.to_string(task.risk_class)
    end
  end

  defp write_pr(fixture, task, verify, log, trace_id) do
    acs =
      Enum.map(
        task.acs,
        &%{ac_id: &1["id"], recipe: &1["recipe"], evidence_hash: verify.receipt_hash}
      )

    {:ok, contract} =
      PrContract.new(%{
        task_id: task.id,
        intent_id: @intent_id,
        spec_id: "SPEC-H62",
        acs: acs,
        risk_class: task.risk_class,
        what: "Adds lib/demo_edit.ex through the sandboxed runner.",
        why: "Proves the workshop slice end to end before any auto-merge is enabled.",
        risk: "Fixture-only edit; high risk class keeps an L1 human merge gate.",
        rollback: "git revert the fixture commit; nothing was pushed.",
        question: "Does the bound receipt prove AC-1 for this commit?",
        commit_sha: verify.git_sha,
        trace_id: trace_id,
        implementer: "demo-implementer",
        reviewer: "demo-reviewer"
      })

    path = Path.join(fixture, ".storage/orchestrator/pr/#{task.id}.md")
    File.mkdir_p!(Path.dirname(path))
    File.write!(path, PrContract.body(contract))

    with {:ok, _} <-
           append_task_event(log, task.id, "pr.opened", %{path: path, auto_merge: false}) do
      {:ok, path}
    end
  end

  defp intent_params do
    %{
      goal: "Demonstrate the workshop vertical slice",
      users: ["owner"],
      context: "fixture git repository",
      constraints: ["no push", "no auto-merge"],
      success: ["PR contract written with bound evidence"],
      non_goals: ["real model calls (stub demo)"],
      assumptions: [],
      open_questions: []
    }
  end

  defp design_packet do
    %{
      design: "single vertical slice on a fixture repository",
      fr: ["drive intent to PR contract"],
      nfr: ["no auto-merge"],
      stack: ["elixir"],
      milestones: ["MVP"],
      draft_tasks: [
        %{id: "demo-primary", title: "edit", acs: [ac("AC-1")], risk_class: :high, depends: []},
        %{id: "demo-secondary", title: "fail", acs: [ac("AC-2")], risk_class: :high, depends: []}
      ],
      open_question_answers: %{},
      design_agent_model: "nvidia/design"
    }
  end

  defp ac(id) do
    %{
      "id" => id,
      "statement" => "demo #{id}",
      "kind" => "cli",
      "given" => "fixture",
      "when" => "demo runs",
      "then" => "evidence is bound",
      "recipe" => "mix test",
      "oracle" => "exit 0",
      "evidence" => "receipt",
      "risk_class" => "high",
      "milestone" => "MVP",
      "independent_verifier" => "verifier"
    }
  end

  defp generate_design_packet(opts) do
    key = System.get_env("OPENAI_API_KEY")

    if is_nil(key) or key == "" do
      Mix.raise("no API key: set OPENAI_API_KEY or run agent login")
    end

    messages = [
      %{
        "role" => "system",
        "content" =>
          "You output only valid JSON for an Elixir design packet. Keys: design, fr, nfr, stack, milestones, draft_tasks, open_question_answers, design_agent_model. draft_tasks is a list of maps with id, title, acs, risk_class, depends."
      },
      %{
        "role" => "user",
        "content" =>
          "Produce a design packet for a vertical slice that adds lib/demo_edit.ex. Return JSON only."
      }
    ]

    model = Keyword.get(opts, :model, @default_model)

    case CavacoLoop.run(messages, [], %{}, Keyword.put(opts, :model, model)) do
      {:ok, text, _, _, _, _} when is_binary(text) ->
        text = strip_json_fence(text)

        case JSON.decode(text) do
          # The author is the model that was really called, not the packet's own claim.
          {:ok, parsed} when is_map(parsed) ->
            parsed |> Map.put("design_agent_model", model) |> validate_and_normalize_packet()

          _ ->
            {:error, {:invalid_design_packet, "model output is not a JSON object"}}
        end

      # A provider error and an empty answer both come back from the loop as errors.
      {:error, reason} ->
        {:error, {:design_model_failed, reason}}

      other ->
        {:error, {:design_model_failed, other}}
    end
  end

  defp strip_json_fence(text) do
    case Regex.run(~r/^```(?:json)?\s*\n?(.*?)\n?\s*```$/s, text) do
      nil -> text
      [_, inner] -> inner
    end
  end

  # Model output is JSON (string keys); DesignPacket/JudgeGate work on atom keys.
  # String-to-atom conversion is done only via explicit whitelists — never on arbitrary input.
  @packet_fields ~w(design fr nfr stack milestones draft_tasks open_question_answers design_agent_model)a
  @task_fields ~w(id title acs risk_class depends)a

  @risk_whitelist %{"low" => :low, "medium" => :medium, "high" => :high, "critical" => :critical}

  @packet_lookup Map.new(@packet_fields, &{Atom.to_string(&1), &1})

  defp validate_and_normalize_packet(parsed) do
    packet =
      Enum.reduce(parsed, %{}, fn {key, value}, acc ->
        case Map.get(@packet_lookup, key) do
          nil -> acc
          field -> Map.put(acc, field, value)
        end
      end)

    missing = Enum.reject(@packet_fields, &Map.has_key?(packet, &1))

    case missing do
      [] ->
        draft_tasks =
          case packet[:draft_tasks] do
            nil ->
              {:error, {:invalid_design_packet, "missing required field: :draft_tasks"}}

            tasks when is_list(tasks) ->
              if length(tasks) > 0 do
                results = Enum.map(tasks, &normalize_task/1)

                case Enum.find(results, fn
                       {:error, _} -> true
                       _ -> false
                     end) do
                  {:error, _reason} = error -> error
                  nil -> Enum.map(results, fn {:ok, t} -> t end)
                end
              else
                {:error, {:invalid_design_packet, "draft_tasks must be a non-empty list"}}
              end

            _ ->
              {:error, {:invalid_design_packet, "draft_tasks must be a list"}}
          end

        case draft_tasks do
          {:error, _reason} = error -> error
          tasks -> {:ok, Map.put(packet, :draft_tasks, tasks)}
        end

      fields ->
        {:error, {:invalid_design_packet, "missing required fields: #{inspect(fields)}"}}
    end
  end

  @task_lookup Map.new(@task_fields, &{Atom.to_string(&1), &1})

  defp normalize_task(task) when is_map(task) do
    task_task =
      Enum.reduce(task, %{}, fn {key, value}, acc ->
        case Map.get(@task_lookup, key) do
          nil -> acc
          field -> Map.put(acc, field, value)
        end
      end)

    id = task_task[:id]
    title = task_task[:title]
    acs = task_task[:acs]
    # A missing `depends` is no dependency; a present one must be a list (`null` too is invalid).
    depends = Map.get(task_task, :depends, [])

    cond do
      not is_binary(id) ->
        {:error, {:invalid_design_packet, "invalid task id: #{inspect(id)}"}}

      not is_binary(title) ->
        {:error, {:invalid_design_packet, "invalid task title: #{inspect(title)}"}}

      not is_list(acs) ->
        {:error, {:invalid_design_packet, "invalid task acs: #{inspect(acs)}"}}

      not is_list(depends) ->
        {:error, {:invalid_design_packet, "invalid task depends: #{inspect(depends)}"}}

      true ->
        risk_class =
          case task_task[:risk_class] do
            nil ->
              {:error, {:invalid_design_packet, "invalid risk_class: nil"}}

            risk when is_binary(risk) ->
              case Map.get(@risk_whitelist, risk) do
                nil -> {:error, {:invalid_design_packet, "invalid risk_class: #{risk}"}}
                risk_value -> {:ok, risk_value}
              end

            _ ->
              {:error,
               {:invalid_design_packet, "invalid risk_class: #{inspect(task_task[:risk_class])}"}}
          end

        case risk_class do
          {:error, reason} ->
            {:error, reason}

          {:ok, risk_value} ->
            {:ok,
             Map.put(task_task, :risk_class, risk_value)
             |> Map.put(:depends, depends)}
        end
    end
  end

  defp normalize_task(other) when not is_map(other) do
    {:error, {:invalid_design_packet, "task is not a map"}}
  end

  # Stub mode keeps a canned verdict (labelled :stub). --real runs the external judge and
  # fails closed: anything but :pass stops the slice at the judge stage.
  defp judge_gate(packet, real, opts, log) do
    if real do
      judge_opts =
        [author_model: packet.design_agent_model] ++ Keyword.take(opts, [:command, :timeout_ms])

      result = Judge.judge(packet, judge_opts)

      if result.verdict == :pass do
        {:ok, result}
      else
        {:error, report(log, :judge, %{judge: result, judge_reason: result.reason})}
      end
    else
      {:ok, stub_verdict_result()}
    end
  end

  defp stub_verdict_result do
    %{
      verdict: :pass,
      confidence: 1.0,
      escalated: false,
      reason: "stub",
      source: :stub,
      model: "google/stub-judge"
    }
  end

  # The verdict carries the model the judge named, whatever it is.
  defp validation_verdict(%{verdict: verdict, source: source, model: model}) do
    %{
      "schema_version" => "validation_verdict/1",
      "task_id" => "demo",
      "gate" => "G1",
      "validator_model" => model,
      "verdict" => if(verdict == :pass, do: "PASS", else: "FAIL"),
      "findings" => [],
      "scope_ok" => verdict == :pass,
      "slop_budget_ok" => verdict == :pass,
      "evidence_refs" => ["fixture"],
      "source" => source
    }
  end
end
