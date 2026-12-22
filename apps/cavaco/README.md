# cavaco

Standalone Elixir agent app (SPEC-H73): model loop, providers, sessions, tools,
config/trust, permissions, extension bus, Unix-socket API and parity extensions.

- App name: `:cavaco`; module prefix: `Cavaco`.
- Zero dependency on hkit or Workshop; built-in `JSON` only.
- Elixir `~> 1.20`, warnings as errors, empty supervisor at boot.

## Usage

```bash
mise run cavaco:check    # deps + format + compile + test
mise run cavaco:test     # tests only
```
