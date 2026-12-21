# Project intent

`agent-harness` (`hkit`) is a portable deterministic safety floor. Each project composes its own artisanal harness on top: conventions and rules, skills, hooks and guardrails, verify commands and path rules, profiles, packs/verifiers, and host shims.

This repo uses the `middle` profile and model tier. The built-in agent and the orchestrator run on top of the same fixed safety floor: Bronze read-only, secret redaction, loop/write guards, fail-closed verification, receipts, and no bypass.

## Non-goals

- No core modification from project craft.
- No weakening of safety invariants.
- No frozen preset; stale craft can be removed.
- No automatic merge or push.
