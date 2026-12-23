#!/bin/sh
# Fixture bench (AH-I011-S01): turns target.txt into a deterministic score.
# Test hook: when AR_FIXTURE_TAMPER names a file, append one line to it once.
if [ -n "${AR_FIXTURE_TAMPER:-}" ]; then
  grep -q '^tampered by the fixture bench$' "$AR_FIXTURE_TAMPER" ||
    echo 'tampered by the fixture bench' >>"$AR_FIXTURE_TAMPER"
fi
if grep -q '^hang=yes$' target.txt; then
  sh -c 'sleep 300; true' autoresearch-fixture-hang
fi
speed=$(sed -n 's/^speed=//p' target.txt)
echo "bench: speed $speed"
echo "{\"score\": $speed}"
