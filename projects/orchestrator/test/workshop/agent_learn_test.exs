defmodule Workshop.AgentLearnTest do
  use ExUnit.Case, async: true

  setup do
    dir = System.tmp_dir!() |> Path.join("agent_learn_#{:rand.uniform(100_000)}")
    File.mkdir_p!(dir)
    on_exit(fn -> File.rm_rf!(dir) end)
    {:ok, dir: dir}
  end

  test "SPEC-H71:AC-1 ok runs count as success", %{dir: dir} do
    jsonl = Path.join(dir, "runs.jsonl")

    File.write!(jsonl, """
    {"status":"ok","steps":3,"tools":["write_file"],"model":"openai/gpt-4o-mini","timestamp":"2024-01-01T00:00:00Z"}
    {"status":"ok","steps":5,"tools":[],"model":"openai/gpt-4o-mini","timestamp":"2024-01-02T00:00:00Z"}
    """)

    result = Workshop.Agent.learn(jsonl)
    assert result.success == 2
    assert result.total == 2
    assert result.success_rate == 1.0
  end

  test "SPEC-H71:AC-2 forced runs reported in forced and NOT counted as success", %{dir: dir} do
    jsonl = Path.join(dir, "runs.jsonl")

    File.write!(jsonl, """
    {"status":"forced","steps":2,"tools":[],"model":"openai/gpt-4o-mini","timestamp":"2024-01-01T00:00:00Z"}
    {"status":"ok","steps":3,"tools":[],"model":"openai/gpt-4o-mini","timestamp":"2024-01-02T00:00:00Z"}
    """)

    result = Workshop.Agent.learn(jsonl)
    assert result.forced == 1
    assert result.success == 1
    assert result.total == 2
    assert result.success_rate == 0.5
  end

  test "SPEC-H71:AC-3 error runs reported in errors and NOT counted as success", %{dir: dir} do
    jsonl = Path.join(dir, "runs.jsonl")

    File.write!(jsonl, """
    {"status":"error","steps":1,"tools":[],"model":"openai/gpt-4o-mini","timestamp":"2024-01-01T00:00:00Z"}
    {"status":"ok","steps":3,"tools":[],"model":"openai/gpt-4o-mini","timestamp":"2024-01-02T00:00:00Z"}
    """)

    result = Workshop.Agent.learn(jsonl)
    assert result.errors == 1
    assert result.success == 1
    assert result.total == 2
    assert result.success_rate == 0.5
  end

  test "SPEC-H71:AC-4 success_rate equals success / total", %{dir: dir} do
    jsonl = Path.join(dir, "runs.jsonl")

    File.write!(jsonl, """
    {"status":"ok","steps":3,"tools":[],"model":"openai/gpt-4o-mini","timestamp":"2024-01-01T00:00:00Z"}
    {"status":"forced","steps":2,"tools":[],"model":"openai/gpt-4o-mini","timestamp":"2024-01-02T00:00:00Z"}
    {"status":"error","steps":1,"tools":[],"model":"openai/gpt-4o-mini","timestamp":"2024-01-03T00:00:00Z"}
    {"status":"ok","steps":4,"tools":[],"model":"openai/gpt-4o-mini","timestamp":"2024-01-04T00:00:00Z"}
    """)

    result = Workshop.Agent.learn(jsonl)
    assert result.success == 2
    assert result.forced == 1
    assert result.errors == 1
    assert result.total == 4
    assert result.success_rate == 0.5
  end

  test "SPEC-H71:AC-5 missing file returns zeros without crashing", %{dir: _dir} do
    result = Workshop.Agent.learn("/nonexistent/path.jsonl")
    assert result.total == 0
    assert result.success == 0
    assert result.forced == 0
    assert result.errors == 0
    assert result.success_rate == 0.0
  end

  # SPEC-H63:AC-4 — token usage and latency are aggregated from run records.
  test "learn aggregates token usage and duration", %{dir: dir} do
    jsonl = Path.join(dir, "runs.jsonl")

    File.write!(jsonl, """
    {"status":"ok","steps":3,"tools":[],"total_tokens":100,"duration_ms":1000}
    {"status":"ok","steps":5,"tools":[],"total_tokens":300,"duration_ms":3000}
    """)

    result = Workshop.Agent.learn(jsonl)
    assert result.total_tokens == 400
    assert result.avg_tokens == 200.0
    assert result.avg_duration_ms == 2000.0
  end
end
