defmodule Workshop.DemoTest do
  # Not async: the PATH shim below replaces the external `hkit` binary for this module only.
  use ExUnit.Case

  alias Mix.Tasks.Workshop.{Answer, Demo}
  alias Workshop.Review.PrContract
  alias Workshop.State.{EventLog, Redactor}

  @moduletag :redact_cli
  @moduletag timeout: 300_000

  setup do
    root =
      Path.join(
        System.tmp_dir!(),
        "demo_test_#{System.pid()}_#{:erlang.unique_integer([:positive])}_#{Base.encode16(:rand.bytes(4), case: :lower)}"
      )

    fixture = Path.join(root, "fixture")
    bin_dir = Path.join(root, "bin")
    File.mkdir_p!(bin_dir)
    File.ln_s!(Path.join([__DIR__, "verify", "fake_hkit.exs"]), Path.join(bin_dir, "hkit"))
    original_path = System.get_env("PATH")
    System.put_env("PATH", bin_dir <> ":" <> original_path)
    redactor = :"demo_redactor_#{System.unique_integer([:positive])}"
    log = :"demo_log_#{System.unique_integer([:positive])}"
    {:ok, _} = Redactor.start_link(name: redactor)

    {:ok, _} =
      EventLog.start_link(
        db_path: Path.join(root, "events.db"),
        name: log,
        redactor_name: redactor
      )

    for dir <- ["lib", "test"], do: File.mkdir_p!(Path.join(fixture, dir))

    project =
      ~s|defmodule Fixture.MixProject do\n  use Mix.Project\n  def project, do: [app: :fixture, version: "0.1.0"]\nend\n|

    File.write!(Path.join(fixture, "mix.exs"), project)
    File.write!(Path.join(fixture, ".gitignore"), "_build\n.storage\n")
    File.write!(Path.join(fixture, "test/test_helper.exs"), "ExUnit.start()\n")
    File.write!(Path.join(fixture, "test/smoke_test.exs"), test_module("Smoke", "true"))

    for args <- [
          ~w(init -q),
          ~w(add .),
          ~w(-c user.name=demo -c user.email=demo@example.invalid commit -qm init)
        ],
        do: {_, 0} = System.cmd("git", args, cd: fixture)

    on_exit(fn ->
      System.put_env("PATH", original_path)
      File.rm_rf!(root)
    end)

    # :direct launcher exists only in the test build; the demo task itself uses the sandbox.
    %{fixture: fixture, opts: [event_log: log, host_opts: [launcher: :direct]]}
  end

  defp test_ac do
    %{
      "id" => "AC-1",
      "statement" => "demo AC-1",
      "kind" => "cli",
      "given" => "fixture",
      "when" => "demo runs",
      "then" => "evidence is bound",
      "recipe" => "mix test",
      "oracle" => "exit 0",
      "evidence" => "receipt",
      "risk_class" => "low",
      "milestone" => "MVP",
      "independent_verifier" => "verifier"
    }
  end

  defp test_module(name, assertion),
    do:
      "defmodule #{name}Test do\n  use ExUnit.Case\n  test \"#{name}\", do: assert #{assertion}\nend\n"

  # SPEC-H62:AC-3 SPEC-H62:AC-4 SPEC-H62:AC-8 — full slice, escalation packet, PR contract, trace tree.
  # SPEC-H61:AC-2 — intent -> design -> JUDGE -> dispatch -> verify -> review -> merge loop.
  # SPEC-H63:AC-8 — O1-O4 observability spans and completeness in the demo trace.
  test "drives the slice to a local PR contract and records the escalation", %{
    fixture: fixture,
    opts: opts
  } do
    assert {:ok, report} = Demo.run(fixture, opts)

    assert report.stopped_at == nil and report.verify.verdict == "PASS" and
             report.ac_verdict == :pass

    expected =
      ~w(intent.contract design.submitted judge.passed task.materialized TaskCreated attempt.started) ++
        ~w(signal.emitted attempt.finished risk.recorded escalation.opened escalation.answered pr.opened)

    assert Enum.filter(Enum.uniq(report.event_types), &(&1 in expected)) == expected
    refute "merge.recorded" in report.event_types

    packet_fields =
      ~w(question options recommendation summary spec_links task_links evidence_hashes)

    packet_fields = packet_fields ++ ~w(paths_tried risk rollback deadline)
    assert Enum.all?(packet_fields, &(report.escalation_packet[&1] not in [nil, "", []]))

    body = File.read!(report.pr_path)

    assert body =~ "SPEC-H62:AC-1 evidence #{report.verify.receipt_hash}" and
             body =~ "Review tier: L1"

    spans =
      for resource <- JSON.decode!(File.read!(report.trace_path))["resourceSpans"],
          scope <- resource["scopeSpans"],
          span <- scope["spans"],
          into: %{},
          do: {span["name"], span}

    assert spans["workshop.capability"]["parentSpanId"] == spans["workshop.task"]["spanId"]
    assert spans["hkit.verify"]["parentSpanId"] == spans["workshop.capability"]["spanId"]
    assert report.span_completeness == 100
  end

  # SPEC-H62:AC-8 — a failing focused test stops at harness.fast_check: escalation, no verify receipt.
  test "a failing focused test stops at fast_check before harness.verify", %{
    fixture: fixture,
    opts: opts
  } do
    File.write!(
      Path.join(fixture, "test/failing_test.exs"),
      test_module("Failing", ":expected == :actual")
    )

    assert {:ok, report} = Demo.run(fixture, opts)
    assert report.stopped_at == :fast_check

    {:ok, events} = EventLog.read_all(0, opts[:event_log])

    failed_at =
      Enum.find_index(events, &(&1.type == "signal.emitted" and &1.payload["status"] == "error"))

    assert is_integer(failed_at)
    after_failure = Enum.drop(events, failed_at)

    assert Enum.any?(
             after_failure,
             &(&1.type == "escalation.opened" and &1.payload["task_id"] == "demo-primary")
           )

    refute Enum.any?(after_failure, &(inspect(&1.payload) =~ "harness.verify"))
    refute File.exists?(Path.join(fixture, ".storage/receipts/latest.json"))
  end

  # SPEC-H66:AC-8 — recipes and DoD mapped to milestones; no auto-merge outside SPEC-H64.
  # SPEC-H62:AC-4 — merge.recorded only via the human command; the contract fails closed without evidence.
  # SPEC-H64:AC-3 — human command is the only merge path; no auto-merge in MVP.
  # SPEC-H65:AC-3 — reviewer is independent from the implementer and review tier follows risk.
  test "human command is the only merge path and evidence is mandatory", %{
    fixture: fixture,
    opts: opts
  } do
    {:ok, _report} = Demo.run(fixture, opts)
    log = opts[:event_log]
    assert {:error, :actor_required} = Answer.record_merge("abc123", "demo-primary", nil, log)
    assert {:error, :task_id_required} = Answer.record_merge("abc123", "", "owner", log)

    assert {:ok, %{type: "merge.recorded"}} =
             Answer.record_merge("abc123", "demo-primary", "owner", log)

    unbound = [%{ac_id: "AC-1", recipe: "mix test", evidence_hash: ""}]

    params = %{
      task_id: "t",
      intent_id: "i",
      spec_id: "S",
      acs: unbound,
      risk_class: :low,
      what: "w",
      why: "y",
      risk: "r",
      rollback: "b",
      question: "q",
      commit_sha: "c",
      trace_id: "x",
      implementer: "alice",
      reviewer: "bob"
    }

    assert {:error, {:missing_fields, [:evidence_hash]}} = PrContract.new(params)

    bound = [%{ac_id: "AC-1", recipe: "mix test", evidence_hash: "abc123"}]
    assert {:error, :same_actor} = PrContract.new(%{params | acs: bound, reviewer: "alice"})
  end

  # The judge is the fail-closed gate: --real with a judge that does not pass stops here.
  test "--real stops at the judge stage when the judge does not pass", %{
    fixture: fixture,
    opts: opts
  } do
    dir = Path.join(System.tmp_dir!(), "demo_judge_#{System.unique_integer([:positive])}")
    File.mkdir_p!(dir)
    judge = Path.join(dir, "fake_judge.exs")

    File.write!(judge, """
    #!/usr/bin/env elixir
    System.argv() |> List.last() |> File.read!()
    IO.puts(~s|{"verdict":"fail","confidence":0.9,"reason":"nope","model":"google/judge-x"}|)
    """)

    File.chmod!(judge, 0o755)

    on_exit(fn -> File.rm_rf!(dir) end)
    System.put_env("OPENAI_API_KEY", "test-key-not-real")

    packet =
      JSON.encode!(%{
        design: "d",
        fr: ["f"],
        nfr: ["n"],
        stack: ["elixir"],
        milestones: ["MVP"],
        draft_tasks: [
          %{id: "t1", title: "T", acs: [test_ac()], risk_class: :low, depends: []}
        ],
        open_question_answers: %{},
        design_agent_model: "nvidia/design"
      })

    http = fn _body -> {:ok, %{"choices" => [%{"message" => %{"content" => packet}}]}, %{}} end

    try do
      assert {:error, report} =
               Demo.run(fixture, Keyword.merge(opts, real: true, command: judge, http: http))

      assert report.stopped_at == :judge
      assert report.judge.verdict == :fail
      assert report.judge.source == :external
      assert report.judge_reason =~ "nope"
      refute "task.materialized" in report.event_types
      refute "judge.passed" in report.event_types
    after
      System.delete_env("OPENAI_API_KEY")
    end
  end

  # --real preserves the judge result's :source (:external) rather than labelling
  # everything :stub.
  test "--real keeps the judge result's source :external", %{
    fixture: fixture,
    opts: opts
  } do
    dir = Path.join(System.tmp_dir!(), "demo_judge_#{System.unique_integer([:positive])}")
    File.mkdir_p!(dir)
    judge = Path.join(dir, "fake_judge_pass.exs")

    File.write!(judge, """
    #!/usr/bin/env elixir
    System.argv() |> List.last() |> File.read!()
    IO.puts(~s|{"verdict":"pass","confidence":0.95,"reason":"ok","model":"google/judge-x"}|)
    """)

    File.chmod!(judge, 0o755)

    on_exit(fn -> File.rm_rf!(dir) end)
    System.put_env("OPENAI_API_KEY", "test-key-not-real")

    packet =
      JSON.encode!(%{
        design: "d",
        fr: ["f"],
        nfr: ["n"],
        stack: ["elixir"],
        milestones: ["MVP"],
        draft_tasks: [
          %{id: "t1", title: "T", acs: [test_ac()], risk_class: :high, depends: []},
          %{id: "t2", title: "U", acs: [test_ac()], risk_class: :high, depends: []}
        ],
        open_question_answers: %{},
        design_agent_model: "nvidia/design"
      })

    http = fn _body -> {:ok, %{"choices" => [%{"message" => %{"content" => packet}}]}, %{}} end

    try do
      assert {:ok, report} =
               Demo.run(fixture, Keyword.merge(opts, real: true, command: judge, http: http))

      assert report.stopped_at == nil
      assert "judge.passed" in report.event_types

      {:ok, events} = EventLog.read_all(0, opts[:event_log])

      verdict_event =
        Enum.find(events, fn e ->
          e.type == "judge.verdict" and e.payload["verdicts"] != nil
        end)

      refute is_nil(verdict_event)

      verdicts = verdict_event.payload["verdicts"]
      assert is_list(verdicts) and length(verdicts) > 0
      assert List.first(verdicts)["source"] == "external"
    after
      System.delete_env("OPENAI_API_KEY")
    end
  end

  # A judge script that records that it ran; the design failures below must never start it.
  defp marking_judge(name) do
    dir = Path.join(System.tmp_dir!(), "demo_judge_#{System.unique_integer([:positive])}")
    File.mkdir_p!(dir)
    judge = Path.join(dir, name)
    marker = Path.join(dir, "judge_ran")

    File.write!(judge, """
    #!/usr/bin/env elixir
    File.write!(#{inspect(marker)}, "ran")
    IO.puts(~s|{"verdict":"pass","confidence":1.0,"reason":"should not run","model":"google/judge-x"}|)
    """)

    File.chmod!(judge, 0o755)
    on_exit(fn -> File.rm_rf!(dir) end)
    {judge, marker}
  end

  test "AH-I002-S06:AC-3 --real provider error -> design_model_failed with the reason, judge not run",
       %{fixture: fixture, opts: opts} do
    {judge, marker} = marking_judge("fake_judge_provider_error.exs")
    System.put_env("OPENAI_API_KEY", "test-key-not-real")
    http = fn _body -> {:error, "request failed (HTTP 401)"} end

    try do
      assert {:error, {:design_model_failed, "request failed (HTTP 401)"}} =
               Demo.run(fixture, Keyword.merge(opts, real: true, command: judge, http: http))

      refute File.exists?(marker)
    after
      System.delete_env("OPENAI_API_KEY")
    end
  end

  test "AH-I002-S06:AC-3 --real empty answer -> design_model_failed :empty_answer, judge not run",
       %{fixture: fixture, opts: opts} do
    {judge, marker} = marking_judge("fake_judge_empty_answer.exs")
    System.put_env("OPENAI_API_KEY", "test-key-not-real")

    http = fn _body ->
      {:ok,
       %{"choices" => [%{"message" => %{"content" => nil, "reasoning_content" => "hidden"}}]},
       %{}}
    end

    try do
      assert {:error, {:design_model_failed, {:empty_answer, %{reasoning: true}}}} =
               Demo.run(fixture, Keyword.merge(opts, real: true, command: judge, http: http))

      refute File.exists?(marker)
    after
      System.delete_env("OPENAI_API_KEY")
    end
  end

  test "--real packet wrapped in json fence -> ok report with judge.passed", %{
    fixture: fixture,
    opts: opts
  } do
    dir = Path.join(System.tmp_dir!(), "demo_judge_#{System.unique_integer([:positive])}")
    File.mkdir_p!(dir)
    judge = Path.join(dir, "fake_judge_pass_fence.exs")

    File.write!(judge, """
    #!/usr/bin/env elixir
    System.argv() |> List.last() |> File.read!()
    IO.puts(~s|{"verdict":"pass","confidence":0.95,"reason":"ok","model":"google/judge-x"}|)
    """)

    File.chmod!(judge, 0o755)

    on_exit(fn -> File.rm_rf!(dir) end)
    System.put_env("OPENAI_API_KEY", "test-key-not-real")

    packet =
      JSON.encode!(%{
        design: "d",
        fr: ["f"],
        nfr: ["n"],
        stack: ["elixir"],
        milestones: ["MVP"],
        draft_tasks: [
          %{
            id: "t1",
            title: "T",
            acs: [test_ac()],
            risk_class: "high",
            depends: []
          },
          %{
            id: "t2",
            title: "U",
            acs: [test_ac()],
            risk_class: "high",
            depends: []
          }
        ],
        open_question_answers: %{},
        design_agent_model: "nvidia/design"
      })

    fence_packet = "```json\n#{packet}\n```"

    http =
      fn _body ->
        {:ok, %{"choices" => [%{"message" => %{"content" => fence_packet}}]}, %{}}
      end

    try do
      assert {:ok, report} =
               Demo.run(fixture, Keyword.merge(opts, real: true, command: judge, http: http))

      assert report.stopped_at == nil
      assert "judge.passed" in report.event_types
    after
      System.delete_env("OPENAI_API_KEY")
    end
  end

  test "--real packet with bogus risk_class is invalid and never reaches the judge", %{
    fixture: fixture,
    opts: opts
  } do
    dir = Path.join(System.tmp_dir!(), "demo_judge_#{System.unique_integer([:positive])}")
    File.mkdir_p!(dir)
    judge = Path.join(dir, "fake_judge_never_reached.exs")

    File.write!(judge, """
    #!/usr/bin/env elixir
    IO.puts(~s|{"verdict":"pass","confidence":1.0,"reason":"should not run","model":"google/judge-x"}|)
    """)

    File.chmod!(judge, 0o755)

    on_exit(fn -> File.rm_rf!(dir) end)
    System.put_env("OPENAI_API_KEY", "test-key-not-real")

    packet =
      JSON.encode!(%{
        design: "d",
        fr: ["f"],
        nfr: ["n"],
        stack: ["elixir"],
        milestones: ["MVP"],
        draft_tasks: [
          %{
            id: "t1",
            title: "T",
            acs: [test_ac()],
            risk_class: "bogus",
            depends: []
          }
        ],
        open_question_answers: %{},
        design_agent_model: "nvidia/design"
      })

    http = fn _body -> {:ok, %{"choices" => [%{"message" => %{"content" => packet}}]}, %{}} end

    try do
      assert {:error, {:invalid_design_packet, _}} =
               Demo.run(fixture, Keyword.merge(opts, real: true, command: judge, http: http))
    after
      System.delete_env("OPENAI_API_KEY")
    end
  end

  test "--real packet missing draft_tasks is invalid", %{
    fixture: fixture,
    opts: opts
  } do
    dir = Path.join(System.tmp_dir!(), "demo_judge_#{System.unique_integer([:positive])}")
    File.mkdir_p!(dir)
    judge = Path.join(dir, "fake_judge_never_reached2.exs")

    File.write!(judge, """
    #!/usr/bin/env elixir
    IO.puts(~s|{"verdict":"pass","confidence":1.0,"reason":"should not run","model":"google/judge-x"}|)
    """)

    File.chmod!(judge, 0o755)

    on_exit(fn -> File.rm_rf!(dir) end)
    System.put_env("OPENAI_API_KEY", "test-key-not-real")

    packet =
      JSON.encode!(%{
        design: "d",
        fr: ["f"],
        nfr: ["n"],
        stack: ["elixir"],
        milestones: ["MVP"],
        open_question_answers: %{},
        design_agent_model: "nvidia/design"
      })

    http = fn _body -> {:ok, %{"choices" => [%{"message" => %{"content" => packet}}]}, %{}} end

    try do
      assert {:error, {:invalid_design_packet, _}} =
               Demo.run(fixture, Keyword.merge(opts, real: true, command: judge, http: http))
    after
      System.delete_env("OPENAI_API_KEY")
    end
  end

  test "--real packet with extra unknown key still produces a report", %{
    fixture: fixture,
    opts: opts
  } do
    dir = Path.join(System.tmp_dir!(), "demo_judge_#{System.unique_integer([:positive])}")
    File.mkdir_p!(dir)
    judge = Path.join(dir, "fake_judge_pass_unknown_key.exs")

    File.write!(judge, """
    #!/usr/bin/env elixir
    System.argv() |> List.last() |> File.read!()
    IO.puts(~s|{"verdict":"pass","confidence":0.95,"reason":"ok","model":"google/judge-x"}|)
    """)

    File.chmod!(judge, 0o755)

    on_exit(fn -> File.rm_rf!(dir) end)
    System.put_env("OPENAI_API_KEY", "test-key-not-real")

    packet =
      JSON.encode!(%{
        design: "d",
        fr: ["f"],
        nfr: ["n"],
        stack: ["elixir"],
        milestones: ["MVP"],
        draft_tasks: [
          %{id: "t1", title: "T", acs: [test_ac()], risk_class: :high, depends: []},
          %{id: "t2", title: "U", acs: [test_ac()], risk_class: :high, depends: []}
        ],
        open_question_answers: %{},
        design_agent_model: "nvidia/design",
        zz_unknown_key_d6f: "should be dropped"
      })

    http = fn _body -> {:ok, %{"choices" => [%{"message" => %{"content" => packet}}]}, %{}} end

    try do
      assert {:ok, report} =
               Demo.run(fixture, Keyword.merge(opts, real: true, command: judge, http: http))

      assert report.stopped_at == nil
      assert "judge.passed" in report.event_types
    after
      System.delete_env("OPENAI_API_KEY")
    end
  end

  # --- AH-I002-S07 ------------------------------------------------------------------------

  defp packet_json(first_task, claimed_model) do
    JSON.encode!(%{
      design: "d",
      fr: ["f"],
      nfr: ["n"],
      stack: ["elixir"],
      milestones: ["MVP"],
      draft_tasks: [
        Map.merge(%{id: "t1", title: "T", acs: [test_ac()], risk_class: :high}, first_task),
        %{id: "t2", title: "U", acs: [test_ac()], risk_class: :high, depends: []}
      ],
      open_question_answers: %{},
      design_agent_model: claimed_model
    })
  end

  defp answering(packet),
    do: fn _body -> {:ok, %{"choices" => [%{"message" => %{"content" => packet}}]}, %{}} end

  # A judge that passes and names `model`.
  defp named_judge(model) do
    dir = Path.join(System.tmp_dir!(), "demo_judge_#{System.unique_integer([:positive])}")
    File.mkdir_p!(dir)
    judge = Path.join(dir, "named_judge.exs")
    json = ~s|{"verdict":"pass","confidence":0.95,"reason":"ok","model":"#{model}"}|
    File.write!(judge, "#!/usr/bin/env elixir\nIO.puts(#{inspect(json)})\n")
    File.chmod!(judge, 0o755)
    on_exit(fn -> File.rm_rf!(dir) end)
    judge
  end

  defp real_run(fixture, opts, judge, packet) do
    System.put_env("OPENAI_API_KEY", "test-key-not-real")

    try do
      Demo.run(fixture, Keyword.merge(opts, real: true, command: judge, http: answering(packet)))
    after
      System.delete_env("OPENAI_API_KEY")
    end
  end

  test "AH-I002-S07:AC-2 depends false or null is rejected before the judge; missing is accepted",
       %{fixture: fixture, opts: opts} do
    for bad <- [false, nil] do
      {judge, marker} = marking_judge("fake_judge_depends_#{inspect(bad)}.exs")
      packet = packet_json(%{depends: bad}, "nvidia/design")

      assert {:error, {:invalid_design_packet, reason}} = real_run(fixture, opts, judge, packet)
      assert reason =~ "depends"
      refute File.exists?(marker)
    end

    # A missing depends passes the packet check and the judge.
    judge = named_judge("google/judge-x")
    _ = real_run(fixture, opts, judge, packet_json(%{}, "nvidia/design"))
    {:ok, events} = EventLog.read_all(0, opts[:event_log])
    assert Enum.any?(events, &(&1.type == "judge.passed"))
  end

  test "AH-I002-S07:AC-4 a packet that lies about its model does not pass a judge of the real family",
       %{fixture: fixture, opts: opts} do
    # The packet claims google, but the model called is nvidia: an nvidia judge cannot pass it.
    liar = packet_json(%{depends: []}, "google/design")
    nvidia_judge = named_judge("openrouter/nvidia/judge")
    assert {:error, report} = real_run(fixture, opts, nvidia_judge, liar)
    assert report.stopped_at == :judge
    assert report.judge_reason =~ "same family (nvidia)"
  end

  test "AH-I002-S07:AC-4 the verdict records the model the judge named",
       %{fixture: fixture, opts: opts} do
    judge = named_judge("google/judge-x")
    _ = real_run(fixture, opts, judge, packet_json(%{depends: []}, "x/y"))
    {:ok, events} = EventLog.read_all(0, opts[:event_log])

    verdict =
      Enum.find_value(events, fn e ->
        e.type == "judge.verdict" and List.first(e.payload["verdicts"] || [])
      end)

    assert verdict["validator_model"] == "google/judge-x"
    assert Enum.any?(events, &(&1.type == "judge.passed"))
  end

  # SPEC-H65:AC-4 — workshop.eval rejects a stage outside the role manifest with exit 2.
  test "workshop.eval rejects an unknown role with exit 2" do
    {output, exit_code} =
      System.cmd("mix", ["workshop.eval", "--role", "unknown", "--agent", "true"],
        cd: File.cwd!(),
        env: [{"MIX_ENV", "test"}],
        stderr_to_stdout: true
      )

    assert exit_code == 2
    assert output =~ "unknown role"
  end
end
