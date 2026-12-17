defmodule Workshop.EvalTest do
  use ExUnit.Case
  alias Workshop.Eval.{Runner, Recorder}
  @moduletag :redact_cli

  setup do
    tmp = System.tmp_dir!()

    r =
      Path.join([
        tmp,
        "ev_#{System.pid()}_#{:erlang.unique_integer([:positive])}_#{Base.encode16(:rand.bytes(4), case: :lower)}"
      ])

    e = Path.join([r, "projects/orchestrator/eval/tasks"])
    File.mkdir_p!(Path.join([e, "t/starter"]))
    File.write!(Path.join([e, "t/prompt.md"]), "x")
    File.write!(Path.join([e, "t/hidden_suite.exs"]), "System.halt(0)\n")
    File.write!(Path.join([e, "t/starter/f.ex"]), "defmodule F do end\n")
    b = Path.join([r, "bin"])
    File.mkdir_p!(b)
    File.write!(Path.join([b, "f"]), "#!/bin/sh\nexit 0\n")
    File.chmod!(Path.join([b, "f"]), 0o755)
    original_path = System.get_env("PATH")
    System.put_env("PATH", b <> ":" <> original_path)
    Application.put_env(:workshop, :eval_dir, e)
    Application.put_env(:workshop, :storage_root, r)

    on_exit(fn ->
      System.put_env("PATH", original_path)
      File.rm_rf!(r)
    end)

    %{e: e, r: r}
  end

  test "load_task", %{e: e} do
    assert Runner.load_task("t").name == "t"
  end

  test "run_single_call", %{e: e} do
    r =
      Runner.run_single_call(
        %{
          name: "t",
          prompt: "x",
          starter_path: Path.join([e, "t/starter"]),
          hidden_suite_path: Path.join([e, "t/hidden_suite.exs"]),
          supports_code_mode: false
        },
        "f",
        %{}
      )

    assert r.pass_at_1
  end

  test "run_code_mode not_supported", %{e: e} do
    assert {:error, :not_supported} =
             Runner.run_code_mode(
               %{
                 name: "t",
                 prompt: "x",
                 starter_path: Path.join([e, "t/starter"]),
                 hidden_suite_path: Path.join([e, "t/hidden_suite.exs"]),
                 supports_code_mode: false
               },
               "f",
               %{}
             )
  end

  test "Recorder.append", %{e: e} do
    assert :ok =
             Recorder.append(%{
               task: "t",
               model: "m",
               profile: "p",
               role: "r",
               pass_at_1: true,
               pass_at_repair: true,
               attempts: 1,
               tokens: 100,
               wall_ms: 10,
               code_mode_tokens_ratio: nil
             })

    assert File.dir?(
             Path.join([
               Application.get_env(:workshop, :storage_root),
               ".storage/orchestrator/eval"
             ])
           )
  end

  test "decision keep when ratio ≤ 0.70 and success within 5pp", %{r: r} do
    Application.put_env(:workshop, :storage_root, r)
    d = Path.join([r, ".storage/orchestrator/eval"])
    File.mkdir_p!(d)

    File.write!(
      Path.join([d, "eval_#{Date.utc_today()}.jsonl"]),
      Enum.map_join(1..6, "\n", fn i ->
        JSON.encode!(
          if i <= 3,
            do: %{
              task: "p",
              model: "m",
              pass_at_1: true,
              pass_at_repair: true,
              tokens: 1000,
              code_mode_tokens_ratio: nil
            },
            else: %{
              task: "p",
              model: "m",
              pass_at_1: true,
              pass_at_repair: true,
              tokens: 650,
              code_mode_tokens_ratio: 0.65
            }
        )
      end) <> "\n"
    )

    assert {:ok, %{decision: :keep}} = Recorder.compute_decision("p")
  end
end
