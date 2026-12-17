defmodule T do
  use ExUnit.Case
  alias Workshop.Harness.Hkit
  setup do
    wt = Path.join([System.tmp_dir!(), "wt_#{:rand.bytes(4) |> Base.encode16(case: :lower)}"])
    File.mkdir_p!(wt)
    bin = Path.join([wt, "bin"])
    File.mkdir_p!(bin)
    File.write!(Path.join([bin, "h"]), ~s|#!/bin/sh\necho '{"ok":true}'\n|)
    File.write!(Path.join([bin, "hf"]), ~s|#!/bin/sh\necho '{"ok":false}'\nexit 1\n|)
    File.chmod!(Path.join([bin, "h"]), 0o755)
    File.chmod!(Path.join([bin, "hf"]), 0o755)
    System.put_env("PATH", bin <> ":" <> System.get_env("PATH"))
    on_exit(fn -> File.rm_rf!(wt) end)
    %{wt: wt}
  end
  test "success parses JSON", %{wt: w} do
    assert {:ok, %{"ok" => true}} = Hkit.call_with_timeout(["h"], 5000, %{}, w)
  end
  test "non-zero returns error", %{wt: w} do
    assert {:error, {:non_zero_exit, 1, _}} = Hkit.call_with_timeout(["hf"], 5000, %{}, w)
  end
end
ExUnit.run()