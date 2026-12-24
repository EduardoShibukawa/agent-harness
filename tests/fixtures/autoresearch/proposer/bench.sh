#!/bin/sh
# Fixture bench variant (AH-I011-S02): fails while the proposer's server is up,
# since the two must never share the GPU; otherwise scores target.txt.
curl -q -s --noproxy '*' -o /dev/null http://127.0.0.1:18431/v1/models
if [ $? -ne 7 ]; then # 7: connection refused
  echo "proposer port open"
  exit 1
fi
speed=$(sed -n 's/^speed=//p' target.txt)
echo "{\"score\": $speed}"
