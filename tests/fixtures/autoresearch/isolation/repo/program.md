---
target_file: target.txt
frozen: [gate.pl, program.md, program-env.md]
gate_cmds:
  - perl gate.pl env
  - perl gate.pl loopback
  - perl gate.pl outbound
  - perl gate.pl credentials
  - perl gate.pl bind
  - perl gate.pl dns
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
# Fixture contract: what gate and bench code cannot reach (AH-I011-S04)

Every gate passes only under Seatbelt (macOS) with the cleaned environment. The candidate is
a plain gain, so the verdict is `KEEP` when the isolation holds.
