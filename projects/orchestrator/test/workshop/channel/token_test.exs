defmodule Workshop.Channel.TokenTest do
  use ExUnit.Case, async: true
  alias Workshop.Channel.{Peer, Token}

  @claims %{
    task_id: "T02",
    role: "implementer",
    dispatch_id: "d1",
    job_kinds: ["sandbox.denial_suite"]
  }
  @request %{task_id: "T02", role: "implementer", kind: "sandbox.denial_suite"}

  setup do
    dir = Path.join(System.tmp_dir!(), "hkit_h67_t02_#{System.unique_integer([:positive])}")
    on_exit(fn -> File.rm_rf!(dir) end)
    %{dir: dir, opts: [dir: dir]}
  end

  defp mint!(state, overrides \\ %{}) do
    {:ok, token} = Token.mint(Map.merge(@claims, overrides), state.opts)
    token
  end

  test "mint then consume with matching claims, owner-only modes", state do
    # SPEC-H67:AC-5
    token = mint!(state)
    assert :ok = Token.consume(token, @request, state.opts)

    [file] = Path.wildcard(Path.join(state.dir, "*"))
    assert Bitwise.band(File.stat!(file).mode, 0o777) == 0o600
    assert Bitwise.band(File.stat!(state.dir).mode, 0o777) == 0o700
  end

  test "replayed token is denied", state do
    # SPEC-H67:AC-5
    token = mint!(state)
    assert :ok = Token.consume(token, @request, state.opts)
    assert {:error, :CHANNEL_TOKEN_REPLAYED} = Token.consume(token, @request, state.opts)
  end

  test "unknown token is invalid", state do
    # SPEC-H67:AC-5
    assert {:error, :CHANNEL_TOKEN_INVALID} = Token.consume("not-a-token", @request, state.opts)
  end

  test "expired token is denied", state do
    # SPEC-H67:AC-5
    opts = [dir: state.dir, ttl_ms: 10, now_ms: 1_000]
    {:ok, token} = Token.mint(@claims, opts)

    assert {:error, :CHANNEL_TOKEN_EXPIRED} =
             Token.consume(token, @request, dir: state.dir, now_ms: 1_010)
  end

  for {field, bad} <- [task_id: "other", role: "reviewer", kind: "code_mode.run"] do
    test "scope mismatch on #{field} is denied", state do
      # SPEC-H67:AC-5
      token = mint!(state)
      request = Map.put(@request, unquote(field), unquote(bad))
      assert {:error, :CHANNEL_TOKEN_SCOPE} = Token.consume(token, request, state.opts)
    end
  end

  test "mint rejects malformed or out-of-registry claims", state do
    assert {:error, :CHANNEL_TOKEN_INVALID} =
             Token.mint(Map.delete(@claims, :task_id), state.opts)

    assert {:error, :CHANNEL_TOKEN_SCOPE} = Token.mint(%{@claims | job_kinds: []}, state.opts)

    assert {:error, :CHANNEL_TOKEN_SCOPE} =
             Token.mint(%{@claims | job_kinds: ["code_mode.run"]}, state.opts)
  end

  test "raw token never appears in the repo tree", state do
    # SPEC-H67:AC-5
    token = mint!(state)

    {_out, code} =
      System.cmd("git", ["grep", "-q", "-F", token], cd: "../..", stderr_to_stdout: true)

    assert code == 1
  end

  test "bounded fixed-seed property: a token is consumable exactly once", state do
    # SPEC-H67:AC-5
    :rand.seed(:exsss, {1, 2, 3})

    for _ <- 1..20 do
      token = mint!(state)
      assert :ok = Token.consume(token, @request, state.opts)
      assert {:error, :CHANNEL_TOKEN_REPLAYED} = Token.consume(token, @request, state.opts)
    end
  end

  test "peer allowlist denies a foreign uid and allows the owner" do
    # SPEC-H67:AC-5
    assert {:error, :CHANNEL_PEER_DENIED} = Peer.authorize(0, 501)
    assert :ok = Peer.authorize(501, 501)
    assert :ok = Peer.authorize(Peer.owner_uid())
  end

  test "socket_permissions_ok? requires owner-only modes", state do
    File.mkdir_p!(state.dir)
    socket = Path.join(state.dir, "channel.sock")
    {:ok, listener} = :gen_tcp.listen(0, ifaddr: {:local, socket}, mode: :binary)
    on_exit(fn -> :gen_tcp.close(listener) end)

    File.chmod!(state.dir, 0o700)
    File.chmod!(socket, 0o600)
    assert Peer.socket_permissions_ok?(socket)

    File.chmod!(socket, 0o666)
    refute Peer.socket_permissions_ok?(socket)
  end
end
