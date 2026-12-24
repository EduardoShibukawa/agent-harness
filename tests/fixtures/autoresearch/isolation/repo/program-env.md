---
target_file: target.txt
frozen: [gate.pl, program.md, program-env.md]
gate_cmds: [perl gate.pl env]
bench_cmd: |
  perl gate.pl env && sed -n 's/^speed=\(.*\)/{"score": \1}/p' target.txt
metric: {name: score, path: score, direction: maximize}
reps: 1
min_gain: 0.02
iteration_budget_s: 60
job_budget_s: 60
max_iterations: 1
env_passthrough: [HKIT_FIXTURE_PASS]
---
# Fixture contract: the cleaned environment alone, for every OS (AH-I011-S04)
