# Fix conservative parsing of provider quota percentages

`parse_orca_account_list_json` converts provider `session.usedPercent` and
`weekly.usedPercent` into integer percentages. It currently rounds to nearest,
which can understate provider usage (for example, `90.1` becomes `90`) and let
the router select a model at a configured quota boundary. Round these provider
values upward, clamp them to 100, and keep bucket display percentages using the
existing rounding rule. Integer inputs must remain unchanged.

Add focused visible coverage in `quota.rs` and keep the existing tests green.
Do not change the public API or the routing threshold comparison.

## Required verification commands

Run these exact required-set commands from the repository root:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The `HG-STOP-SCOPED-RECEIPT` stop rule can accept these commands as scoped
verification for this Rust diff. The task's scoped suite is:

```sh
cargo fmt --all -- --check
cargo clippy -p hkit-core --all-targets -- -D warnings
cargo test -p hkit-core
```

Done when the scoped suite passes and the fractional provider case is covered.
