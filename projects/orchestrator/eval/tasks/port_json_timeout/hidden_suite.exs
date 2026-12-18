Application.ensure_all_started(:workshop)

ExUnit.start()

workdir = System.get_env("EVAL_WORKDIR")
Path.wildcard(Path.join([workdir, "*.ex"]))
|> Enum.each(fn f -> Code.compile_file(f) end)
Code.ensure_loaded(EvalTask.PortJsonTimeout)

defmodule EvalTask.PortJsonTimeoutTest do
  use ExUnit.Case

  setup do
    wt = Path.join([System.tmp_dir!(), "wt_#{:rand.bytes(4) |> Base.encode16(case: :lower)}"])
    File.mkdir_p!(wt)
    bin = Path.join([wt, "bin"])
    File.mkdir_p!(bin)
    File.write!(Path.join([bin, "h"]), ~s|#!/bin/sh\necho '{"ok":true}'\n|)
    File.write!(Path.join([bin, "hf"]), ~s|#!/bin/sh\necho '{"ok":false}'\nexit 1\n|)
    File.write!(Path.join([bin, "hbad"]), ~s|#!/bin/sh\necho 'not json'\n|)
    File.chmod!(Path.join([bin, "h"]), 0o755)
    File.chmod!(Path.join([bin, "hf"]), 0o755)
    File.chmod!(Path.join([bin, "hbad"]), 0o755)
    original = System.get_env("PATH")
    System.put_env("PATH", bin <> ":" <> original)
    on_exit(fn -> System.put_env("PATH", original); File.rm_rf!(wt) end)
    %{wt: wt}
  end

  test "success parses JSON", %{wt: w} do
    assert {:ok, %{"ok" => true}} = EvalTask.PortJsonTimeout.call_with_timeout(["h"], 5000, %{}, w)
  end

  test "non-zero returns error", %{wt: w} do
    assert {:error, {:non_zero_exit, 1, _}} = EvalTask.PortJsonTimeout.call_with_timeout(["hf"], 5000, %{}, w)
  end

  test "invalid JSON returns error", %{wt: w} do
    assert {:error, {:invalid_json, _}} = EvalTask.PortJsonTimeout.call_with_timeout(["hbad"], 5000, %{}, w)
  end

  test "timeout kills process", %{wt: w} do
    bin = Path.join([w, "bin"])
    File.write!(Path.join([bin, "hhang"]), ~s|#!/bin/sh\nsleep 10\n|)
    File.chmod!(Path.join([bin, "hhang"]), 0o755)
    assert {:error, :timeout} = EvalTask.PortJsonTimeout.call_with_timeout(["hhang"], 50, %{}, w)
  end
end

result = ExUnit.run()
failures = if is_map(result), do: result.failures, else: elem(result, 1)
if failures > 0, do: System.halt(1)