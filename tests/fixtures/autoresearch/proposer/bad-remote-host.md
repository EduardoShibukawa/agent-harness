---
target_file: target.txt
frozen: [gate.sh, bench.sh, program.md]
gate_cmds: [sh gate.sh]
bench_cmd: sh ../bench-proposer.sh
metric: {name: score, path: score, direction: maximize}
reps: 3
min_gain: 0.02
iteration_budget_s: 30
job_budget_s: 600
max_iterations: 6
proposer:
  kind: openai_compatible
  base_url: http://api.example.com:18431/v1
  model: fixture-model
  max_context_tokens: 4096
  max_output_tokens: 512
  timeout_s: 5
  # Hooks run in this directory; the bench runs in a tree under AR_OUT_DIR, so
  # start_cmd leaves the bench variant next to the trees.
  start_cmd: |
    echo start >> "$AR_OUT_DIR/hooks.log"
    cp bench.sh "$AR_OUT_DIR/bench-proposer.sh"
    python3 fake_server.py --port 18431 --answers answers.jsonl --log "$AR_OUT_DIR/requests.jsonl" &
    echo $! > "$AR_OUT_DIR/server.pid"
  stop_cmd: |
    echo stop >> "$AR_OUT_DIR/hooks.log"
    kill "$(cat "$AR_OUT_DIR/server.pid")"
---
# Fixture contract with a model proposer (AH-I011-S02)

CONTRACT-MARKER-S02: raise `score`, which the bench reads from `speed=` in `target.txt`,
without breaking `gate.sh`. Only `target.txt` may change.
