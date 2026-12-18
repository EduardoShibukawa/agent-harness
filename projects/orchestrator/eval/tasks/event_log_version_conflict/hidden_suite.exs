Application.ensure_all_started(:workshop)

ExUnit.start()

workdir = System.get_env("EVAL_WORKDIR")
Path.wildcard(Path.join([workdir, "*.ex"]))
|> Enum.each(fn f -> Code.compile_file(f) end)
Code.ensure_loaded(EvalTask.EventLogVersionConflict)

defmodule EvalTask.EventLogVersionConflictTest do
  use ExUnit.Case
  alias Workshop.State.{EventLog, Redactor}

  setup do
    db = Path.join([System.tmp_dir!(), "db_#{:rand.bytes(4) |> Base.encode16(case: :lower)}.db"])
    {:ok, _} = Redactor.start_link(name: :r)
    {:ok, _} = EventLog.start_link(db_path: db, name: :log, redactor_name: :r)
    on_exit(fn -> File.rm!(db) end)
    %{log: :log}
  end

  test "version conflict on stale version", %{log: l} do
    assert {:ok, _} = Workshop.State.EventLog.append("s", 0, "E", %{}, %{}, l)
    assert {:error, :version_conflict} = EvalTask.EventLogVersionConflict.append_safe("s", 0, "E", %{}, %{}, l)
  end

  test "correct version succeeds", %{log: l} do
    assert {:ok, _} = Workshop.State.EventLog.append("s", 0, "E", %{}, %{}, l)
    assert {:ok, _} = EvalTask.EventLogVersionConflict.append_safe("s", 1, "E", %{}, %{}, l)
  end
end

result = ExUnit.run()
failures = if is_map(result), do: result.failures, else: elem(result, 1)
if failures > 0, do: System.halt(1)