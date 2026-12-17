defmodule Workshop.Verify.AcVerifierTest do
  use ExUnit.Case
  alias Workshop.Verify.AcVerifier
  alias Workshop.State.{EventLog, Redactor}

  @moduletag :redact_cli

  setup do
    tmp = System.tmp_dir!()
    db = Path.join([tmp, "db_#{:rand.uniform()}.db"])
    log = :log_
    red = :red_
    {:ok, _} = Redactor.start_link(name: red)
    {:ok, _} = EventLog.start_link(db_path: db, name: log, redactor_name: red)

    wt = Path.join([tmp, "wt_#{:rand.uniform()}"])
    File.mkdir_p!(wt)
    System.cmd("git", ["init"], cd: wt)
    System.cmd("git", ["config", "user.email", "t@t.com"], cd: wt)
    System.cmd("git", ["config", "user.name", "T"], cd: wt)

    File.write!(
      Path.join([wt, "mix.exs"]),
      "defmodule M.MixProject do\n  use Mix.Project\n  def project do\n    [app: :m, version: \"0.1.0\", elixir: \"~> 1.20\"]\n  end\nend\n"
    )

    File.mkdir_p!(Path.join([wt, "lib"]))
    File.write!(Path.join([wt, "lib", "m.ex"]), "defmodule M do\nend\n")
    td = Path.join([wt, "test"])
    File.mkdir_p!(td)
    File.write!(Path.join([td, "test_helper.exs"]), "ExUnit.start()\n")

    File.write!(
      Path.join([td, "pass.exs"]),
      "defmodule P do\n  use ExUnit.Case\n  test \"a\", do: assert true\n  test \"b\", do: assert 1==1\nend\n"
    )

    File.write!(
      Path.join([td, "fail.exs"]),
      "defmodule F do\n  use ExUnit.Case\n  test \"f\", do: assert false\nend\n"
    )

    File.write!(Path.join([td, "empty.exs"]), "defmodule E do\n  use ExUnit.Case\nend\n")

    System.cmd("mix", ["deps.get"], cd: wt, stderr_to_stdout: true)
    System.cmd("mix", ["compile"], cd: wt, stderr_to_stdout: true)
    System.cmd("git", ["add", "."], cd: wt)
    System.cmd("git", ["commit", "-m", "i"], cd: wt)

    on_exit(fn ->
      File.rm_rf!(wt)
      File.rm!(db)
    end)

    %{wt: wt, log: log, db: db}
  end

  defp tsk(a \\ "i") do
    %{
      task_id: "t",
      actor: a,
      acs: [%{id: "AC-1", recipe: "mix test test/pass.exs"}],
      risk_class: :medium,
      depends: []
    }
  end

  test "same actor refused", %{wt: w} do
    assert {:error, :same_actor} = AcVerifier.verify(tsk("s"), w, "s")
  end

  test "diff actors ok", %{wt: w} do
    refute match?({:error, :same_actor}, AcVerifier.verify(tsk("i"), w, "v"))
  end

  test "bad recipe rejected", %{wt: w} do
    task = %{tsk("i") | acs: [%{id: "B", recipe: "rm -rf /"}]}
    assert {:error, :recipe_not_allowlisted} = AcVerifier.verify(task, w, "v")
  end

  test "non-zero exit fails", %{wt: w} do
    task = %{tsk("i") | acs: [%{id: "F", recipe: "mix test test/fail.exs"}]}
    {:ok, %{ac_results: [r]}} = AcVerifier.verify(task, w, "v")
    assert r.verdict == :fail and r.exit_code != 0
  end

  test "zero tests fails", %{wt: w} do
    task = %{tsk("i") | acs: [%{id: "Z", recipe: "mix test test/empty.exs"}]}
    {:ok, %{ac_results: [r]}} = AcVerifier.verify(task, w, "v")
    assert r.verdict == :fail and r.tests_run == 0
  end

  test "captures code/run/digest", %{wt: w} do
    {:ok, %{ac_results: [r]}} = AcVerifier.verify(tsk("i"), w, "v")
    assert r.exit_code == 0 and r.tests_run == 2
    assert is_binary(r.output_digest) and String.length(r.output_digest) == 16
  end

  test "tree hash stable passes", %{wt: w} do
    {:ok, %{done: %{verdict: :pass}}} = AcVerifier.verify(tsk("i"), w, "v")
  end

  test "any fail -> done fail", %{wt: w} do
    task = %{
      tsk("i")
      | acs: [
          %{id: "1", recipe: "mix test test/pass.exs"},
          %{id: "2", recipe: "mix test test/fail.exs"}
        ]
    }

    {:ok, %{ac_results: [r1, r2], done: %{verdict: :fail}}} = AcVerifier.verify(task, w, "v")
    assert r1.verdict == :pass and r2.verdict == :fail
  end
end
