defmodule Workshop.Channel.Peer do
  @moduledoc """
  Peer identity gate for the channel: an allowlist on the owner uid plus a
  filesystem second gate on the socket and its directory.

  Peer credentials come from the transport; this module only decides. It never
  wraps `getpeereid` and never opens the socket.
  """

  @spec owner_uid() :: non_neg_integer()
  def owner_uid do
    %File.Stat{uid: uid} = File.stat!(System.user_home!())
    uid
  end

  @spec authorize(non_neg_integer(), non_neg_integer()) :: :ok | {:error, :CHANNEL_PEER_DENIED}
  def authorize(peer_uid, owner_uid \\ owner_uid()) do
    if peer_uid == owner_uid, do: :ok, else: {:error, :CHANNEL_PEER_DENIED}
  end

  @spec socket_permissions_ok?(Path.t()) :: boolean()
  def socket_permissions_ok?(path) do
    with {:ok, socket} <- File.stat(path),
         {:ok, dir} <- File.stat(Path.dirname(path)) do
      owner_only?(socket.mode, 0o600) and owner_only?(dir.mode, 0o700) and
        socket.uid == owner_uid() and dir.uid == owner_uid()
    else
      _ -> false
    end
  end

  defp owner_only?(mode, owner_bits), do: Bitwise.band(mode, 0o777) == owner_bits
end
