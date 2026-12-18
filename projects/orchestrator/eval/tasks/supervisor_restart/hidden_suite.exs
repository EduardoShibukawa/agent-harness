Application.ensure_all_started(:workshop)

ExUnit.start()

workdir = System.get_env("EVAL_WORKDIR")
Path.wildcard(Path.join([workdir, "*.ex"]))
|> Enum.each(fn f -> Code.compile_file(f) end)
Code.ensure_loaded(EvalTask.SupervisorRestart)

defmodule EvalTask.SupervisorRestartTest do
  use ExUnit.Case
  alias Workshop.State.{EventLog, Redactor}
  alias Workshop.Tasks.Supervisor

  setup do
    db = Path.join([System.tmp_dir!(), "db_#{:rand.bytes(4) |> Base.encode16(case: :lower)}.db"])
    {:ok, _} = Redactor.start_link(name: :r)
    {:ok, _} = EventLog.start_link(db_path: db, name: :log, redactor_name: :r)
    m = %{actor: "t", risk_class: :medium}
    Workshop.State.EventLog.append("task:t1", 0, "TaskCreated", %{task_id: "t1", risk_class: "medium"}, m, :log)
    Workshop.State.EventLog.append("task:t1", 1, "TaskAttemptIncremented", %{increment: 1}, m, :log)
    Workshop.State.EventLog.append("task:t1", 2, "attempt.finished", %{attempt: 1, result: %{ok: true}}, m, :log)
    on_exit(fn -> File.rm!(db) end)
    %{log: :log}
  end

  test "recovers completed task", %{log: l} do
    assert {:ok, %{status: :completed}} = EvalTask.SupervisorRestart.recover_task("t1", l, %{})
  end

  test "recovers partial attempt as running", %{log: l} do
    Workshop.State.EventLog.append("task:t2", 0, "TaskCreated", %{task_id: "t2", risk_class: "medium"}, %{actor: "t", risk_class: :medium}, :log)
    Workshop.State.EventLog.append("task:t2", 1, "TaskAttemptIncremented", %{increment: 1}, %{actor: "t"}, :log)
    Workshop.State.EventLog.append("task:t2", 2, "attempt.started", %{attempt: 1}, %{actor: "t"}, :log)
    assert {:ok, %{status: :running}} = EvalTask.SupervisorRestart.recover_task("t2", :log, %{})
  end
end

result = ExUnit.run()
failures = if is_map(result), do: result.failures, else: elem(result, 1)
if failures > 0, do: System.halt(1)