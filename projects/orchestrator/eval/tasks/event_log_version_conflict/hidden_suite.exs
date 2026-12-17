defmodule T do
  use ExUnit.Case
  alias Workshop.State.{EventLog, Redactor}
  setup do
    db = Path.join([System.tmp_dir!(), "db_#{:rand.bytes(4) |> Base.encode16(case: :lower)}.db"])
    {:ok, _} = Redactor.start_link(name: :r)
    {:ok, _} = EventLog.start_link(db_path: db, name: :log, redactor_name: :r)
    on_exit(fn -> File.rm!(db) end)
    %{log: :log}
  end
  test "version conflict", %{log: l} do
    assert {:ok, _} = EventLog.append("s", 0, "E", %{}, %{}, l)
    assert {:error, :version_conflict} = EventLog.append_safe("s", 0, "E", %{}, %{}, l)
  end
end
ExUnit.run()