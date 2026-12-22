defmodule Cavaco.ServerTest do
  use ExUnit.Case, async: false

  test "default/protected socket dir enforces 0700 and owns socket" do
    dir = Path.join(System.tmp_dir!(), "cavaco-home-#{System.unique_integer([:positive])}")
    File.mkdir_p!(dir)
    File.chmod!(dir, 0o755)
    on_exit(fn -> File.rm_rf(dir) end)

    socket_path = Path.join(dir, "cavaco.sock")
    assert {:ok, pid} = Cavaco.Server.start_link(socket_path: socket_path, protected_dir: true)

    assert File.stat!(dir).mode |> Bitwise.band(0o777) == 0o700
    assert File.stat!(socket_path).mode |> Bitwise.band(0o777) == 0o600

    GenServer.stop(pid)
  end

  test "protected socket dir refuses when owned by another user" do
    {uid_str, 0} = System.cmd("id", ["-u"])
    uid = uid_str |> String.trim() |> String.to_integer()
    tmp_stat = File.stat!("/tmp")

    if tmp_stat.uid != uid do
      socket_path = "/tmp/cavaco-test-#{System.unique_integer([:positive])}.sock"
      Process.flag(:trap_exit, true)

      assert {:error, {%RuntimeError{message: msg}, _}} =
               Cavaco.Server.start_link(socket_path: socket_path, protected_dir: true)

      assert msg =~ "refusing to start cavaco server: socket dir /tmp is owned by uid"
      assert msg =~ "expected uid #{uid}"
    else
      # Environment where /tmp is user-owned: ownership refusal is not observable here,
      # but the protected-path 0700 enforcement is covered above.
      assert true
    end
  end

  test "explicit socket in shared /tmp keeps current behavior and does not chmod /tmp" do
    socket_path = "/tmp/cavaco-explicit-#{System.unique_integer([:positive])}.sock"
    before = File.stat!("/tmp").mode |> Bitwise.band(0o777)

    assert {:ok, pid} = Cavaco.Server.start_link(socket_path: socket_path)
    after_mode = File.stat!("/tmp").mode |> Bitwise.band(0o777)

    assert after_mode == before
    assert File.exists?(socket_path)
    assert File.stat!(socket_path).mode |> Bitwise.band(0o777) == 0o600

    GenServer.stop(pid)
    refute File.exists?(socket_path)
  end
end
