# `workshop_agent` — Agent Map & Invariants

> SPEC-H73: standalone Elixir agent app. Read `README.md` first.

## Scope

- Standalone Mix app at `projects/agent/`: app `:workshop_agent`, module prefix `Agent`.
- Zero dependency on hkit or Workshop; built-in `JSON` only (no jason).
- Elixir `~> 1.20`, `warnings_as_errors: true`, empty supervisor at boot.

## Repository Map

- `mix.exs` — project config; `deps` must stay empty of hkit/Workshop path deps.
- `lib/agent/application.ex` — OTP entry; boots `Agent.Supervisor` (one_for_one).
- `test/agent/` — vertical-slice tests mirrored under `lib/agent/<slice>/`.

## Non-Negotiable Invariants

1. No dependency on hkit or Workshop (AC-1); Workshop consumes this app by path (T09).
2. Files `<= 750` lines formatted; split at the cap, never squeeze.
3. `mix format --check-formatted` and `mix test` must pass (`mise run agent:check`).
4. Do not commit build artifacts (`_build/`, `deps/`); see `.gitignore`.

## NIF Policy (SPEC-H73:AC-6)

- Port/external Rust binary is the default.
- A NIF needs a profiled bottleneck, ships a pure-Elixir fallback, catches/logs/surfaces errors, uses dirty schedulers for long work, and its crate respects the two-Rust-crates invariant (root workspace unchanged unless the owner approves).
- `mix.exs` has no Rustler/NIF dependency.

## Verification

```bash
mise run agent:check   # deps, format, compile --warnings-as-errors, test
```
