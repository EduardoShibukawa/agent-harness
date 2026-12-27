#!/bin/sh
score=$(sed -n 's/^score = //p' target.txt)
echo "bench: score $score"
echo "{\"score\": $score}"
