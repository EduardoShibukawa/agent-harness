# Workshop Eval Kit

Runs 5 Gauntlet-like tasks per SPEC-H62 T14 / AC-6, AC-8.

Tasks: event_log_version_conflict, supervisor_restart, port_json_timeout, escalation_packet, sandbox_denial.

Each has `prompt.md`, `starter/`, `hidden_suite.exs` (not copied to agent tmp).

Usage: `mix workshop.eval --task <name> --agent <cmd> --model <id> --profile <p> --role <r>`

Output: JSONL to `.storage/orchestrator/eval/` with task, model, profile, role, pass_at_1, pass_at_repair, attempts, tokens, wall_ms, code_mode_tokens_ratio.

Code-mode keep: median ratio ≤ 0.70 and success within 5pp of single-call.