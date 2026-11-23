#!/usr/bin/env bash
# Start an OpenTelemetry Collector sidecar bound to one worktree/run pair.
# Usage: scripts/start_otelcol.sh <worktree> <run_id> [--dry-run]
# Requires `otelcol-contrib` on PATH; `--dry-run` only prints the resolved config.
set -euo pipefail

worktree="${1:?worktree required}"
run_id="${2:-}"
dry_run=0
[[ "${3:-}" == "--dry-run" ]] && dry_run=1

root="$(cd "$(dirname "$0")/.." && pwd)"
storage="$root/.storage/harness"
run_root="$storage/runs/$run_id"
config="$storage/otelcol/config.yaml"

if [[ -z "$run_id" ]]; then
  echo "usage: $0 <worktree> <run_id> [--dry-run]" >&2
  exit 2
fi
mkdir -p "$run_root"

resolved="$storage/otelcol/config.$worktree.$run_id.yaml"
OTELCOL_BIN="${OTELCOL_BIN:-otelcol-contrib}"
OTELCOL_JAEGER_ENDPOINT="${OTELCOL_JAEGER_ENDPOINT:-localhost:4317}"

# Substitute template variables. Only the two documented placeholders are
# replaced; everything else is passed through to the collector unchanged.
sed \
  -e "s|\${RUN_ROOT}|$run_root|g" \
  -e "s|endpoint: localhost:4317|endpoint: $OTELCOL_JAEGER_ENDPOINT|" \
  "$config" > "$resolved"

if [[ "$dry_run" -eq 1 ]]; then
  echo "$resolved"
  cat "$resolved"
  exit 0
fi

if ! command -v "$OTELCOL_BIN" >/dev/null 2>&1; then
  echo "otelcol: '$OTELCOL_BIN' not found on PATH (set OTELCOL_BIN)" >&2
  exit 127
fi

echo "otelcol: worktree=$worktree run=$run_id config=$resolved"
exec "$OTELCOL_BIN" --config "$resolved"
