#!/bin/sh
# hkit host-level agent trace shim for @AGENT_NAME@ (installed by `hkit install-user`).
# Orca launches `@AGENT_NAME@` from PATH; this shim ensures the agent process is
# born inside `hkit run wrap` when the session is traceable. Four gates, all fail-open:
#   1. HKIT_NO_WRAP=1 or hkit missing          -> exec real binary
#   2. no ORCA_AGENT_SESSION_ID (plain CLI)    -> exec real binary
#   3. no harness.yaml within 12 levels upward -> exec real binary
#   4. otherwise -> exec hkit run wrap -- <real binary> "$@"
# Install contract: the real binary lives at @REAL_PATH@.
HKIT_AGENT_SHIM=@AGENT_NAME@
HKIT="${HKIT_BIN:-$HOME/.local/bin/hkit}"
REAL="${HKIT_AGENT_REAL:-@REAL_PATH@}"

if [ -n "$HKIT_NO_WRAP" ] || [ ! -x "$HKIT" ]; then
  exec "$REAL" "$@"
fi

[ -n "$ORCA_AGENT_SESSION_ID" ] || exec "$REAL" "$@"

dir="$PWD"
i=0
while [ "$dir" != "/" ] && [ $i -lt 12 ]; do
  [ -f "$dir/harness.yaml" ] && exec "$HKIT" run wrap -- "$REAL" "$@"
  dir=$(dirname "$dir")
  i=$((i + 1))
done

exec "$REAL" "$@"
