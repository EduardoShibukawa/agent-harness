defmodule T do
  use ExUnit.Case
  alias Workshop.State.{EventLog, Redactor}
  alias Workshop.Tasks.Supervisor
  setup do
    db = Path.join([System.tmp_dir!(), "db_#{:rand.bytes(4) |> Base.encode16(case: :lower)}.db"])
    {:ok, _} = Redactor.start_link(name: :r)
    {:ok, _} = EventLog.start_link(db_path: db, name: :log, redactor_name: :r)
    m = %{actor: "t", risk_class: :medium}
    EventLog.append("task:t1", 0, "TaskCreated", %{task_id: "t1", risk_class: "medium"}, m, :log)
    EventLog.append("task:t1", 1, "TaskAttemptIncremented", %{increment: 1}, m, :log)
    EventLog.append("task:t1", 2, "attempt.finished", %{attempt: 1, result: %{ok: true}}, m, :log)
    on_exit(fn -> File.rm!(db) end)
    %{log: :log}
  end
  test "recovers completed", %{log: l} do
    assert {:ok, %{status: :completed}} = Supervisor.recover_task("t1", l, %{})
  end
end
ExUnit.run()