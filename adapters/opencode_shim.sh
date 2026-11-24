#!/bin/sh
# hkit host-level opencode trace shim (installed by `hkit install-user`).
# Orca launches `opencode` from PATH; this shim ensures the opencode process is
# born inside `hkit run wrap` when the session is traceable, closing the gap
# where TRACEPARENT only existed after plugin load. Four gates, all fail-open:
#   1. HKIT_NO_WRAP=1 or hkit missing          -> exec real binary
#   2. no ORCA_AGENT_SESSION_ID (plain CLI)    -> exec real binary
#   3. no harness.yaml within 12 levels upward -> exec real binary
#      (mirrors the plugin's findHarnessRoot)
#   4. otherwise -> exec hkit run wrap -- <real binary> "$@"
# Install contract: the real binary lives at ~/.opencode/bin/opencode.real.
HKIT_OPENCODE_SHIM=1
HKIT="${HKIT_BIN:-$HOME/.local/bin/hkit}"
REAL="${HKIT_OPENCODE_REAL:-$HOME/.opencode/bin/opencode.real}"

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
