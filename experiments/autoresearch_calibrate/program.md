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
# A/A calibration: measure noise floor for autoresearch.

Runs identity patches (candidate == baseline) to measure variance.
Sets min_gain = 2 * std of A/A gains.