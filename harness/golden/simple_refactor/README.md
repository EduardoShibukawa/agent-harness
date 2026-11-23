# Golden: simple_refactor

Baseline for a clean ten-tool-call / three-LLM-call refactor task, matching the
WS7 reference values: 10 tool calls with no failures, 3 LLM calls with
15 000 input / 4 000 output tokens, 2 000 ms p50 / 4 700 ms p95 latency (LLM spans 1 000/2 000/5 000 ms), no hook denials and a
valid single-slot profile. A run is generated from this baseline with
`harness/eval_fixtures.write_run()`; `compare_golden()` fails any metric moving
more than 10% (or changing a categorical value).
