---
target_file: target.txt
frozen: [gate.sh, bench.sh, program.md]
gate_cmds: [sh gate.sh]
bench_cmd: sh bench.sh
metric: {name: score, path: score, direction: maximize}
reps: 3
min_gain: 0.02
iteration_budget_s: 30
job_budget_s: 600
max_iterations: 10
retries: 2
---
# Fixture contract (AH-I011-S01)

Raise `score`, which `bench.sh` reads from `speed=` in `target.txt`, without breaking
`gate.sh`. Only `target.txt` may change.
