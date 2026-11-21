# ADR-H03: Dynamic Model Pools, Escalate-Only Local ML, and Mandatory Schemas

- **Status:** Accepted
- **Context:** Free model endpoints (`cent-ai/*-free`, `opencode/*-free`) rotate frequently and frontier quotas (`claude`, `codex`, `antigravity` buckets) fluctuate dynamically. Meanwhile, agent outputs without strict schemas invite prose drift and test theater.
- **Decision:**
  1. Never hardcode decaying model slugs in core policy; bind roles (`pool:bulk_coder`, `pool:frontier_reasoner`, `pool:vision_judge`) via live runtime discovery (`orca account list`, `opencode models`, `pi --list-models`, `ollama list`) starting `MVP-1`, while verifying Orca launch invariants (`opencode` omits `--effort`, requires `worktree create` first).
  2. Enforce canonical JSON Schemas (`schemas/*.schema.json`) with `"additionalProperties": false` for `MiningCandidate`, `TaskReport`, and `EpicReport` (and anti-gaming `verdict` + `score_interval` + P0 caps).
  3. Keep local ML (`Laya`) strictly `escalate_only` and deferred to `Visão Ideal` (`>= 200` real `routing_outcomes`).
- **Consequences:** Zero stale model lock-in and machine-verifiable deliverables at every wave.
