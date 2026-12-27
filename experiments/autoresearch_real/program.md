---
target_file: target.txt
frozen: [gate.sh, bench.sh, program.md]
gate_cmds: [sh gate.sh]
bench_cmd: sh bench.sh
metric: {name: score, path: score, direction: minimize}
reps: 3
min_gain: 0.02
iteration_budget_s: 30
job_budget_s: 600
max_iterations: 5
---
# Mini POC: run the autoresearch motor against a real target in this repo.

Minimise `score`. The candidate patch lowers it by 1.
