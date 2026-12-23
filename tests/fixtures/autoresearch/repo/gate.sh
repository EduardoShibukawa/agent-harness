#!/bin/sh
# Fixture gate (AH-I011-S01): fails when target.txt says correct=no.
if grep -q '^correct=no$' target.txt; then
  echo "gate: target.txt says correct=no"
  exit 1
fi
echo "gate: ok"
