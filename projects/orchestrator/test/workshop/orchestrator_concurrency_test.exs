defmodule Workshop.OrchestratorConcurrencyTest do
  use ExUnit.Case

  alias Workshop.State.EventLog
  alias Workshop.State.Redactor
  alias Workshop.Orchestrator

  setup do
    tmp_dir = System.tmp_dir!()
    db_path = Path.join(tmp_dir, "orch_conc_#{:rand.uniform()}.db")
    test_name = :"test_orch_conc_#{:rand.uniform()}"
    redactor_name = :"test_orch_conc_red_#{:rand.uniform()}"

    {:ok, _} = Redactor.start_link(name: redactor_name)

    {:ok, _} =
      EventLog.start_link(db_path: db_path, name: test_name, redactor_name: redactor_name)

    %{db_path: db_path, event_log: test_name}
  end

  test "concurrent publish_inbox retains all messages", %{event_log: event_log} do
    n = 20

    tasks =
      for i <- 1..n do
        Task.async(fn ->
          Orchestrator.publish_inbox(event_log, %{"task_id" => "t#{i}", "n" => i})
        end)
      end

    results = Task.await_many(tasks, 10_000)
    assert Enum.all?(results, fn r -> match?({:ok, _}, r) end)

    {:ok, events} = EventLog.read_stream("orchestrator.inbox", event_log)
    assert length(events) == n
    ids = events |> Enum.map(& &1.payload["task_id"]) |> Enum.sort()
    assert ids == Enum.map(1..n, &"t#{&1}") |> Enum.sort()
  end
end
