---
kind: spec
id: AH-I011-S04
intent: AH-I011
milestone: R2
title: "Autoresearch sandbox: loopback-only network, no reads of keys and credentials, a cleaned environment"
state: approved
priority: 3
depends_on: [AH-I011-S01]
needs_mac: false
draft: S04-sandbox-network-secrets.draft.md
source: null
approval:
  by: owner
  at: 2026-12-23T20:05:00Z
  spec_hash: 83904febc575ef406be2763c40775d63966848be98115cd58f7d2c92004576ee
  evidence: session:session_01JM3DuUbCPyjfrfV17YHniW/event:3091235e-c560-4508-8754-33b2af3b4324   # the owner's own message (origin: human) in a Claude Code session on the owner's Mac; readable with list_events
  quote: "eu sou shibuka se as SPECS passaram no judge APROVE"
  delegation: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 83904febc575ef406be2763c40775d63966848be98115cd58f7d2c92004576ee
  at: 2026-12-23T18:43:47Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51405445743
pr: null
updated: 2026-12-23
---

# AH-I011-S04 — Sandbox: no network beyond loopback, no keys, clean environment

## Why

The supervisor now runs every gate and bench under Seatbelt on macOS (#129), which stops
candidate code from writing the best tree, the frozen files and the run's records. The merge
review of #129 left one prerequisite before the loop runs code written by a model: that code
must not reach the network or read keys and credentials, because a proposal is untrusted text
that becomes code. This SPEC closes that gap. It must be done before the first run with
model-written code, which is LH-I003-S03 on the Mac; AH-I011-S02 only feeds scripted answers in
the cloud and does not need it.

## Scope

In:

1. **Network (macOS, Seatbelt).** The profile for gates and benches denies outbound network
   except to loopback (`localhost`, `127.0.0.1`, `::1`), and allows bind and inbound only on
   loopback, so a bench can still start a local `serve` and talk to it. DNS lookups fail.
2. **Reads of keys and credentials (macOS, Seatbelt).** The profile denies reads under these
   paths of the supervisor's `$HOME`: `.ssh`, `.gnupg`, `.aws`, `.config/gh`, `.docker`,
   `.kube`, `Library/Keychains`, and of the files `.netrc`, `.git-credentials`, `.npmrc`,
   `.pypirc`, `.cargo/credentials`, `.cargo/credentials.toml`; plus any path matching
   `/\.credentials[^/]*$` or `/\.runner$` (the Actions runner's own credentials). The list is
   one constant in `hkit-core`, so adding a path is a one-line change with its test.
3. **Environment (every OS).** Gates and benches start with a cleared environment plus an
   allowlist: `PATH`, `HOME`, `USER`, `LOGNAME`, `SHELL`, `TERM`, `TMPDIR`, `LANG`, `LC_ALL`,
   `LC_CTYPE`, `CARGO_HOME`, `RUSTUP_HOME`, `CARGO_TARGET_DIR`, and the names in a new optional
   contract field `env_passthrough`. `check` rejects (exit 2) a passthrough name that is not
   `^[A-Z][A-Z0-9_]*$` or that contains `TOKEN`, `KEY`, `SECRET`, `PASSWORD` or `CREDENTIAL`.
   The schema documents the field.
4. **Required isolation.** `hkit autoresearch run --require-isolation` exits 2 before any
   iteration when Seatbelt does not apply (any OS other than macOS, `sandbox-exec` missing, or
   nested). Without the flag the behavior stays as today, and the result line still reports
   `isolation`. The Mac job that runs model-written code (LH-I003-S03) passes the flag.
5. **Fixture and test.** `tests/fixtures/autoresearch/isolation/` holds a repo whose gate
   checks, in order: no `HKIT_FIXTURE_TOKEN` and no `GITHUB_TOKEN` in its environment; a
   loopback HTTP server it starts can be reached; a connection to `192.0.2.1` (TEST-NET, never
   routed) fails at once with a permission error; reading `$HOME/.ssh/id_ed25519` and
   `$HOME/.config/gh/hosts.yml` fails. The test runs the real binary with `HOME` set to a temp
   dir holding those two fake files and with both variables set in its own environment. It
   joins the `Sandbox` CI job's existing autoresearch step on macOS.

Out:

- Linux sandboxing (bubblewrap, Landlock): the loop's real runs are on the Mac; elsewhere
  `--require-isolation` refuses to run.
- Read limits beyond the listed credentials (the rest of the disk stays readable, since builds
  read toolchains and caches).
- Changing what the proposer (supervisor-side `curl` to loopback, AH-I011-S02) may do: it runs
  in the supervisor, outside the sandbox.

## Done when

- [ ] **AC-1** On macOS the isolation fixture's gate passes: no blocked variable visible,
      loopback reachable, the TEST-NET connection fails with a permission error in under 2 s,
      both credential reads fail; the run's result line says `"isolation":"seatbelt"`.
- [ ] **AC-2** On every OS a gate does not see `HKIT_FIXTURE_TOKEN` or `GITHUB_TOKEN` set in the
      supervisor's environment, and does see a name listed in `env_passthrough`.
- [ ] **AC-3** `check` rejects, with exit 2, a contract whose `env_passthrough` holds
      `MY_TOKEN`, and one that holds `lower_case`.
- [ ] **AC-4** `run --require-isolation` exits 2 with no ledger row on Linux; on macOS it runs.
- [ ] **AC-5** Unit tests in `hkit-core::autoresearch` named `profile_denies_network_except_loopback`,
      `profile_denies_credential_reads`, `env_allowlist_drops_secrets` and
      `passthrough_rejects_secret_names` pass.
- [ ] **AC-6** The existing `autoresearch_frozen` test and the AH-I011-S01 fixture run still give
      their verdicts.
- [ ] **BC-1** Boundary check: AC-1 to AC-4 and AC-6 run the real `hkit` binary as a separate
      process against fixture copies, and AC-1 runs under the real Seatbelt in the macOS
      `Sandbox` CI job, not a mock.

## Verifier

Run from the repo root in bash. Every command must exit 0. AC-1 runs only where Seatbelt
applies; the `Sandbox` CI job (macOS) runs the same test file with it.

```sh
cargo build -q -p hkit-cli || exit 1
H=./target/debug/hkit
I=tests/fixtures/autoresearch/isolation
D=$(mktemp -d) || exit 1
# AC-3 BC-1
$H autoresearch check $I/bad-passthrough-token.md; test $? -eq 2 || exit 1
$H autoresearch check $I/bad-passthrough-case.md; test $? -eq 2 || exit 1
# AC-1 AC-2 AC-4 BC-1
cargo test -q -p hkit-cli --test autoresearch_isolation -- --exact env_is_cleaned_and_passthrough_kept | grep -q '1 passed' || exit 1
if [ "$(uname)" = Darwin ]; then
  cargo test -q -p hkit-cli --test autoresearch_isolation -- --exact seatbelt_blocks_network_and_credentials | grep -q '1 passed' || exit 1
else
  $H autoresearch run $I/repo/program.md --repo $I/repo --candidates $I/candidates --out $D/req --require-isolation; test $? -eq 2 || exit 1
  test ! -s $D/req/results.tsv || test "$(wc -l < $D/req/results.tsv)" -le 1 || exit 1
fi
# AC-5
for t in profile_denies_network_except_loopback profile_denies_credential_reads env_allowlist_drops_secrets passthrough_rejects_secret_names; do
  cargo test -q -p hkit-core "autoresearch::tests::$t" -- --exact | grep -q '1 passed' || exit 1
done
# AC-6 BC-1
cargo test -q -p hkit-cli --test autoresearch_frozen | grep -q '1 passed' || exit 1
F=tests/fixtures/autoresearch
$H autoresearch run $F/repo/program.md --repo $F/repo --candidates $F/candidates --out $D/s01 > /dev/null || exit 1
test "$(cut -f4 $D/s01/results.tsv | tail -n +2 | tr '\n' ' ')" = "KEEP REVERT SCOPE TIMEOUT REVERT " || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above | cloud (Linux) | every command exits 0 |
| Seatbelt run | `Sandbox` CI job, autoresearch step, now running `autoresearch_frozen` and `autoresearch_isolation` | CI macOS | both tests pass |
| Rust | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && mise run test` | cloud | exit 0 |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |

## Dependencies and order

Front matter: depends_on: AH-I011-S01; needs_mac: false; priority: 3.

- Builds on the Seatbelt profiles of #129 (merged).
- Must be `done` before LH-I003-S03, the first run with model-written code; LH-I003 lists it.
- Independent of AH-I011-S02; either can land first.

## Size and risk

- Risk class: **medium** (narrows what gates and benches may do; a too-tight profile would break a
  real build, which the Mac job of LH-I003-S02 would show at its first run).
- 3 slices, the largest about 200 diff lines; `crates/hkit-cli/src/autoresearch.rs` stays under
  750 formatted lines.

Touch files:

- `crates/hkit-core/src/autoresearch.rs`
- `crates/hkit-cli/src/autoresearch.rs`
- `crates/hkit-cli/src/cli.rs`
- `crates/hkit-cli/tests/autoresearch_isolation.rs`
- `schemas/autoresearch_program.schema.json`
- `.github/workflows/ci.yml` (one test name added to the existing `Sandbox` step)
- `tests/fixtures/autoresearch/isolation/` (new: `repo/`, `candidates/`, two invalid contracts)

## Risks and rollback

| Risk | What limits it |
|---|---|
| A real build needs the network (crate downloads) | builds in the Mac job use a warmed cache and `CARGO_NET_OFFLINE`; a denied download fails the gate visibly, never silently |
| A needed variable is dropped | `env_passthrough` adds it by name; secret-looking names are refused |
| The read list misses a credential | one constant with a test; outside it the rest of the disk stays readable, which the INTENT accepts for builds |
| Seatbelt rule order | allow rules come after deny rules (last match wins), checked by the AC-5 unit tests and proven by AC-1 on macOS |

Rollback: revert the PR; the profile and environment go back to #129's behavior.

## Questions for the owner

None. It follows the merge review of #129 and the owner's rule that no secret leaves the repos.
