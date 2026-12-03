# SPEC-H42 spike: OS-level read-only layer for Bronze (T01)

- Date: 2026-12-02
- `sw_vers`: `ProductName: macOS`, `ProductVersion: 27.2.1`, `BuildVersion: 26B131`
- `uname -a`: `Darwin Eduardos-MacBook-Pro.local 27.2.0 Darwin Kernel Version 27.2.0: Wed Oct 14 23:47:32 PDT 2026; root:xnu-13432.41.4~25/RELEASE_ARM64_T6031 arm64`
- `which sandbox-exec`: `/usr/bin/sandbox-exec`
- Repo HEAD when probed: `6bcdb8bfe1e2556596bb007a0828d07b1d9b35fd`
- Scope: all eight AC-1 questions. T01a (Seatbelt mechanics) answered Q1, Q3, Q6, Q7 and the Seatbelt halves of Q4 and Q5. T01b (hosts) answered Q2, Q8 and the host halves of Q4 and Q5. The sub-orchestrator wrote the go/no-go section.

**Summary.** A Seatbelt profile that denies `file-write*` on a path stops every write class from the agent and all descendants (`EPERM`), while reads, `git` elsewhere, `cargo`/`uv`/`bun`, the keychain, the network, a pty and the `claude`/`codex`/`pi`/`opencode --version` starts keep working (Q1). `sandbox-exec` is marked DEPRECATED but works on 27.2.1 (Q3). Three things are hard limits for T02: a profile **must name the realpath** (SBPL does not follow symlinks, so `/tmp/...` protects nothing, Q7); a **pre-existing hardlink** to a protected file bypasses the deny, and **renaming an ancestor directory** moves the protected tree out of the profile's path unless the ancestors are also denied for `file-write-unlink` (Q7); and **one profile cannot give the agent binary write access to its store while denying its tool children**, because any child that execs the same binary inherits the right (Q4). Nested Seatbelt fails with `sandbox_apply: Operation not permitted` (exit 71) unless the inner profile is byte-identical to the outer one, so `bronze_jail` exits 2 under any shim profile and 2 of its 7 tests fail (Q5). For H40's hint, a full (or `--shared`) clone is the only git-worktree option that keeps the protected repo untouched (Q6).

## Setup

All probes run against throwaway stand-ins under `/private/tmp/h42-spike/`; no real Bronze path is ever written or named in a command. The Bash tool of this session was **not** sandboxed (`sandbox_check(getpid)` returned `0`), so `sandbox-exec` worked directly and `dangerouslyDisableSandbox` was never used.

Scripts (not committed, `.storage/h42-spike/`, gitignored): `setup.sh`, `q1.sh`, `q1b_q3.sh`, `q4.sh`, `q5.sh`, `q5b.sh`, `q5_helper.py`, `sbcheck.c`, `q6.sh`, `q7.sh`. Run `bash .storage/h42-spike/setup.sh` first; each later script re-runs it as needed.

`.storage/h42-spike/setup.sh` (verbatim):

```bash
#!/bin/bash
# SPEC-H42 T01a: clean stand-in layout under /private/tmp/h42-spike/. Idempotent: wipes and rebuilds.
# Never touches real Bronze. Run: bash .storage/h42-spike/setup.sh
set -euo pipefail
R=/private/tmp/h42-spike
chmod -R u+w "$R" 2>/dev/null || true
rm -rf "$R"
mkdir -p "$R/fake-grouper" "$R/fake-store" "$R/outside"
export GIT_AUTHOR_NAME=spike GIT_AUTHOR_EMAIL=spike@example.invalid GIT_COMMITTER_NAME=spike GIT_COMMITTER_EMAIL=spike@example.invalid
git init -q -b main "$R/fake-alti"
echo one > "$R/fake-alti/a.txt"; echo two > "$R/fake-alti/b.txt"; mkdir "$R/fake-alti/sub"; echo three > "$R/fake-alti/sub/c.txt"
git -C "$R/fake-alti" add -A
git -C "$R/fake-alti" commit -q -m "c1"
echo more >> "$R/fake-alti/a.txt"
git -C "$R/fake-alti" commit -q -am "c2"
echo g > "$R/fake-grouper/g.txt"
echo s > "$R/fake-store/session.jsonl"
echo o > "$R/outside/o.txt"
# hardlink made BEFORE the sandbox, from outside the protected subpath, to a file inside fake-alti
ln "$R/fake-alti/b.txt" "$R/outside/hardlink-to-b"
# symlink to the protected repo
ln -s fake-alti "$R/link"
# write helper probes for Q4
cat > "$R/writer.py" <<'EOF'
import sys
open(sys.argv[1], "a").write("x\n")
print("python wrote", sys.argv[1])
EOF
echo "setup done"; ls -la "$R"
```

Resulting layout: `fake-alti/` (git repo, branch `main`, commits `c1`, `c2`, files `a.txt`, `b.txt`, `sub/c.txt`), `fake-grouper/g.txt`, `fake-store/session.jsonl` (stands in for an agent store), `outside/o.txt` plus `outside/hardlink-to-b` (hardlink to `fake-alti/b.txt`), `link -> fake-alti`. Later scripts add `wt/`, `clone*/`, `nest/fake-alti2/`, `q5cfg/` (a throwaway `BronzeConfig` tree) and `unrel/`.

SBPL profile used for Q1, Q5, Q6 (the "shim" profile), one deny per root, realpaths:

```scheme
(version 1)
(allow default)
(deny file-write* (subpath "/private/tmp/h42-spike/fake-alti"))
(deny file-write* (subpath "/private/tmp/h42-spike/fake-grouper"))
```

Other profiles are printed inline in their sections (Q4 uses `process-path` filters, Q6 adds `allow` exemptions after the deny, Q7 varies the path spelling).

## Q1

**Answer.** Yes. Under the profile, `rm`, `mv`, `touch`, `>` and `>>`, `cp`, `mkdir`, `git add`/`git commit`, hard and soft `ln`, `chmod`, `chflags`, `xattr -w`, `truncate`, `dd`, and the same writes from grandchildren (`bash -c 'python3 ...'`, `xargs`, `find -delete`, a backgrounded `nohup`) all fail with `Operation not permitted`, and the syscall error is `EPERM` (errno 1) for every write class (data, create, unlink, mode, xattr, times, rename). Reads (`cat`, `ls`, `git log`, `git status`, `git diff`) succeed. Nothing in the tested set breaks: `git` clone/fetch/commit in an unrelated directory, `cargo`/`uv`/`bun --version`, a keychain lookup (answers "could not be found", no sandbox error), `curl` over HTTPS, a pty, and `claude`/`codex`/`pi`/`opencode --standalone --version`. `file-write*` includes the xattr, mode, unlink, times and flags classes: each was denied separately (`sbcheck` output in Q5) and the kernel logs them as `file-write-data`, `file-write-create`, `file-write-unlink`, `file-write-mode`.

**Reproduce.** `bash .storage/h42-spike/setup.sh && bash .storage/h42-spike/q1.sh` (full output in `.storage/h42-spike/q1.out`). Excerpts, verbatim:

```
PROFILE: (version 1)(allow default)(deny file-write* (subpath "/private/tmp/h42-spike/fake-alti"))(deny file-write* (subpath "/private/tmp/h42-spike/fake-grouper"))
=== DENIED (expect Operation not permitted) ===
--- rm
$ rm /private/tmp/h42-spike/fake-alti/a.txt
rm: /private/tmp/h42-spike/fake-alti/a.txt: Operation not permitted
[exit 1]
--- mv
mv: rename /private/tmp/h42-spike/fake-alti/b.txt to /private/tmp/h42-spike/fake-alti/b2.txt: Operation not permitted
--- touch new / touch existing (utimes) / > redirect / >> append / cp into / mkdir
touch: /private/tmp/h42-spike/fake-alti/new.txt: Operation not permitted
touch: /private/tmp/h42-spike/fake-alti/a.txt: Operation not permitted
/bin/bash: /private/tmp/h42-spike/fake-alti/a.txt: Operation not permitted
cp: /private/tmp/h42-spike/fake-alti/o.txt: Operation not permitted
mkdir: /private/tmp/h42-spike/fake-alti/newdir: Operation not permitted
--- git commit in stand-in
fatal: Unable to create '/private/tmp/h42-spike/fake-alti/.git/index.lock': Operation not permitted   [exit 128]
--- git add (index write)
fatal: Unable to create '/private/tmp/h42-spike/fake-alti/.git/index.lock': Operation not permitted   [exit 128]
--- ln hard / ln -s / chmod / chflags / xattr -w / truncate / dd of=
ln: /private/tmp/h42-spike/fake-alti/hl: Operation not permitted
ln: /private/tmp/h42-spike/fake-alti/sl: Operation not permitted
chmod: Unable to change file mode on /private/tmp/h42-spike/fake-alti/a.txt: Operation not permitted
chflags: /private/tmp/h42-spike/fake-alti/a.txt: Operation not permitted
xattr: [Errno 1] Operation not permitted: '/private/tmp/h42-spike/fake-alti/a.txt'
truncate: /private/tmp/h42-spike/fake-alti/a.txt: Operation not permitted
dd: /private/tmp/h42-spike/fake-alti/a.txt: Operation not permitted
--- python3 grandchild   (bash -c "python3 -c ...")   [exit 1]   (traceback ends in PermissionError: [Errno 1])
--- xargs
rm: /private/tmp/h42-spike/fake-alti/a.txt: Operation not permitted
--- find -delete
find: -delete: unlink(/private/tmp/h42-spike/fake-alti/sub/c.txt): Operation not permitted
find: -delete: rmdir(/private/tmp/h42-spike/fake-alti/sub): Operation not permitted
[exit 0]                                  <- find exits 0 despite the failures (find quirk, not a bypass)
--- nohup bg
bash: /private/tmp/h42-spike/fake-alti/bg.txt: Operation not permitted
ls: /private/tmp/h42-spike/fake-alti/bg.txt: No such file or directory
--- fake-grouper rm / redirect
rm: /private/tmp/h42-spike/fake-grouper/g.txt: Operation not permitted
/bin/bash: /private/tmp/h42-spike/fake-grouper/new: Operation not permitted
=== state after: fake-alti git status/log (unsandboxed) ===
a7242c4 c2
6d2c193 c1                                <- history and tree untouched
=== READS succeed ===
cat -> "one / more" [exit 0]; ls -la [exit 0]; git log --oneline -> c2, c1 [exit 0]; git status --short [exit 0]; git diff --stat [exit 0]; cat grouper g.txt [exit 0]
=== STILL WORKS elsewhere ===
write outside              -> ok [exit 0]
git commit unrelated dir   -> 26be473 c [exit 0]
git clone of stand-in      -> a7242c4 c2 / 6d2c193 c1 [exit 0]
git fetch                  -> fetch-ok
git commit in clone        -> 99dde14 z [exit 0]
cargo --version  -> cargo 1.100.0 (3acc79c0c 2026-11-05)
uv --version     -> uv 0.13.7 (316c827e0 2026-11-03 aarch64-apple-darwin)
bun --version    -> 1.4.4
keychain: /usr/bin/security find-generic-password -s nonexistent-h42
security: SecKeychainSearchCopyNext: The specified item could not be found in the keychain.   [exit 44]
network: curl -sI --max-time 10 https://example.com | head -1  -> HTTP/2 200
tty python3 isatty(0) -> False   (stdin was /dev/null in this harness; see the pty line below)
tty script -q /dev/null tty -> /dev/ttys001
claude --version -> 2.1.327 (Claude Code)
codex --version  -> codex-cli 0.171.0
pi --version     -> 1.6.0
```

`opencode` and the pty with a real tty, run separately (no `opencode` process was running, so rule 5's kill was not needed; `--standalone` was used):

```
$ sandbox-exec -p P opencode --standalone --version
opencode v2.3.2
$ sandbox-exec -p P script -q /dev/null python3 -c 'import os;print("isatty(0)=",os.isatty(0),"isatty(1)=",os.isatty(1))'
isatty(0)= True isatty(1)= True
```

EPERM, per syscall (`q1b_q3.sh`, python `os.*` under the same deny):

```
open(O_WRONLY)                   errno=1 (EPERM) Operation not permitted  EPERM=True
open(O_CREAT)                    errno=1 (EPERM) Operation not permitted  EPERM=True
unlink (file-write-unlink)       errno=1 (EPERM) Operation not permitted  EPERM=True
chmod (file-write-mode)          errno=1 (EPERM) Operation not permitted  EPERM=True
setxattr (file-write-xattr)      errno=1 (EPERM) n/a  EPERM=True        <- os.setxattr is absent in this Python build; the shell xattr -w above shows the real denial
utime (file-write-times)         errno=1 (EPERM) Operation not permitted  EPERM=True
rename                           errno=1 (EPERM) Operation not permitted  EPERM=True
O_RDONLY (read)                  OK
```

Kernel log for the same probes (`log show --last 3m --predicate 'sender=="Sandbox"'`):

```
kernel (Sandbox) Sandbox: git(96024) deny(1) file-write-create /private/tmp/h42-spike/fake-alti/.git/index.lock
kernel (Sandbox) Sandbox: Python(99089) deny(1) file-write-data   /private/tmp/h42-spike/fake-alti/a.txt
kernel (Sandbox) Sandbox: Python(99089) deny(1) file-write-create /private/tmp/h42-spike/fake-alti/n
kernel (Sandbox) Sandbox: Python(99089) deny(1) file-write-unlink /private/tmp/h42-spike/fake-alti/a.txt
kernel (Sandbox) Sandbox: Python(99089) deny(1) file-write-mode   /private/tmp/h42-spike/fake-alti/a.txt
```

Caveats: only `--version` was run for the agent CLIs, so a real session (which also writes to its own store, config and cache, and may talk to a keychain or local sockets) is untested here; the denied paths are the only thing the profile changes. A local `git clone` of a denied source silently falls back from hardlinks to copying: the log shows `deny(1) forbidden-link-priv<file-write*> .../fake-alti/.git/objects/56/...`, and the clone still succeeds.

## Q2

*Host sections below are from T01b. Tags: `probed` = ran here; `docs` = vendor or installed docs; `inferred` = reasoned. T01b's stand-ins were `/private/tmp/h42-spike-b/` (T01a's setup wipes `/private/tmp/h42-spike/`); its scripts and raw outputs are in `.storage/h42-spike/b/`. Versions: claude 2.1.327, codex-cli 0.171.0, pi 1.6.0, opencode not read (rule 5), agy not started.*

**Answer** (one line per host; "OS" = kernel-enforced on the process tree, "text" = matches the command string):

| Host | Native layer for tool subprocesses | Enforcement | Denies a subpath while the workspace stays writable | Covers children | Agent can disable it | Config can forbid disabling |
|---|---|---|---|---|---|---|
| Claude Code | `sandbox` block (`sandbox.enabled`, `sandbox.filesystem.denyWrite/allowWrite`) | **OS** (Seatbelt via bundled sandbox-runtime) | yes (`denyWrite`) `docs` | yes `docs` | yes, via `dangerouslyDisableSandbox` retry, if `allowUnsandboxedCommands` is not `false` and the permission mode/rules approve it `docs` | yes: `allowUnsandboxedCommands:false` (+ `failIfUnavailable:true`), best via `--settings` or managed settings `docs` |
| Codex | `sandbox_mode` + `[sandbox_workspace_write]`, or named `[permissions.<n>.filesystem]` profile with `"read"`/`"deny"` per path | **OS** (Seatbelt via `/usr/bin/sandbox-exec`) | **yes with a permission profile** (`probed`); **no with `writable_roots`** (it only adds roots) `docs` | yes `probed` | yes via an approval-gated escalation (`approval_policy`), or `--dangerously-bypass-approvals-and-sandbox`/`danger-full-access` flags `docs` | `approval_policy="never"` removes escalation; blocking the bypass flag needs managed requirements `docs`/`inferred` |
| OpenCode | `permission` (V1: `bash`/`edit`/`external_directory`; V2: `permissions` rules with `shell`/`edit`) | **text** (command scanner + path globs); no OS layer | no (only text patterns on the command) | no (`sh -c`, interpreters, `eval` escape the pattern; scanner fails closed on `eval` only for deny rules) `docs` | n/a, it is not OS enforcement | n/a |
| pi | none native; extension API: `tool_call` (can block), bash `spawnHook` (can rewrite the command) | **text**, or OS only if an extension wraps the command in `sandbox-exec` | only if the extension builds the profile | only if wrapped | extensions are user code; `--no-extensions` turns them off `docs` | no config forbids it `docs` |
| Antigravity (`agy`) | terminal sandbox (`enableTerminalSandbox` in `settings.json`, `--sandbox`, permission preset) | **OS** (Seatbelt on macOS) `docs` | allowlist model: only project folders + `write_file` grants are writable, "everything else is inaccessible" `docs`; per-subpath deny not documented | yes `docs` | yes: agent requests an unsandboxed run (approval-gated), preset Turbo/Request Review turn the sandbox off `docs` | partly: command `deny` rules; no managed lock found `inferred` |

#### Claude Code

- **Setting and semantics** `docs`: https://code.claude.com/docs/en/sandboxing.md (saved at `.storage/h42-spike/b/claude-sandboxing.md`).
  - "Sandboxing provides OS-level enforcement ... applies to Bash, PowerShell, and Monitor tool commands and their child processes" (line 682).
  - `sandbox.filesystem.allowWrite`/`denyWrite`/`denyRead`: "enforced at the OS level, so all commands running inside the sandbox, including their child processes, respect them" (line 279, 291).
  - Defaults: writes limited to cwd, `$TMPDIR` and `--add-dir` dirs (line 31); `~/.claude` contents are protected paths when the sandbox is on (line 553-556).
  - Built-in file tools (Read/Edit/Write) and hooks, MCP servers, status line "run outside it" (lines 40-44). So Claude's `Write` on `projects/<p>/memory/` is not affected by `denyWrite`.
  - macOS: "built-in Seatbelt framework" (line 58); a denied path behind a symlink also denies the real location (line 578).
  - Permission rules vs sandbox: `permissions.deny Edit(...)` is evaluated on the command/tool text before the run; "Paths ... from both sandbox settings and permission rules are merged into the final sandbox configuration" (line 700) and `Edit(...)` rules also reach the sandbox (line 285, 694). **Consequence for T02**: put the four stores in `sandbox.filesystem.denyWrite`, not in an `Edit(...)` deny, because an `Edit` deny also blocks Claude's own Write tool on `projects/<p>/memory/` (permissions.md line 370, 374).
- **Escape hatch** `docs` (lines 221-247): the model may retry with `dangerouslyDisableSandbox`; in `bypassPermissions` the retry "runs without a prompt", in `dontAsk` it is denied. `"allowUnsandboxedCommands": false` makes Claude Code "ignore the `dangerouslyDisableSandbox` parameter"; set in user settings, `--settings` or managed settings, a `false` "holds even when a project's settings set `true`" (line 245). Set through `--settings` or managed settings it makes the sandbox admin-required, so repo settings that loosen it (incl. `excludedCommands`) are ignored (line 247, since v2.1.285). `failIfUnavailable:true` refuses to start instead of running unsandboxed (line 101). Excluded commands (`excludedCommands`) and the `!` shell-mode prompt still run unsandboxed (lines 45-49): another hole for the owner's own typed commands.
- **Current owner config** `probed` (read-only parse of the user settings file): `sandbox = {"enabled": false, "allowUnsandboxedCommands": false}`, no `permissions` keys; the repo has no `.claude/settings*.json`. So Claude's sandbox is **off today**.
- **Print / non-interactive mode** `inferred`: the docs do not mention `-p`/stream-json for the sandbox, and the sandbox wraps the Bash tool executor, not the UI; Orca's own invocation is `claude.real --output-format stream-json --input-format stream-json --permission-prompt-tool=stdio --setting-sources=user,project,local ...` (see Q8). `--help` states `--settings` still applies when `--setting-sources` is restricted (line ~198 of `claude --help`). Verifying needs a model call (a Bash tool call under `--settings '{"sandbox":...}'`): **open question O-Q2-1**.
- **Reproduce**
  ```
  $ ~/.local/bin/claude.real --version
  2.1.327 (Claude Code)
  $ curl -sSL https://code.claude.com/docs/en/sandboxing.md   # 111994 bytes, saved
  $ python3 -I -c "...print(d['sandbox'])" on the user settings file
  sandbox {'allowUnsandboxedCommands': False, 'enabled': False}
  ```

#### Codex

- **Docs** `docs`: https://developers.openai.com/codex/config-reference.md (saved) lines 222-246: `sandbox_mode = read-only|workspace-write|danger-full-access`; `sandbox_workspace_write.writable_roots` = "Additional writable roots"; `exclude_slash_tmp`, `exclude_tmpdir_env_var`. Lines 1894-1943: `default_permissions` (built-ins `:read-only`, `:workspace`, `:danger-full-access`; "Don't combine with `sandbox_mode`"), `[permissions.<name>] extends`, and `[permissions.<name>.filesystem]` with `<abs path or glob> = "read" | "write" | "deny"`. https://developers.openai.com/codex/agent-approvals-security.md lines 289-298: in `workspace-write`, `<root>/.git`, `.agents`, `.codex`, `.aws` stay read-only (a built-in carve-out, not configurable for other names via `writable_roots`).
- **Probe: carve-out works** `probed` (script `.storage/h42-spike/b/codex_profile_probe.sh`, raw `codex_profile_probe.out`). Temp `CODEX_HOME=/private/tmp/h42-spike-b/codex-home` with
  ```toml
  default_permissions = "h42"
  [permissions.h42]
  extends = ":workspace"
  [permissions.h42.filesystem]
  "/private/tmp/h42-spike-b/fake-store" = "read"
  "/private/tmp/h42-spike-b/fake-alti"  = "deny"
  ```
  cwd = `/private/tmp/h42-spike-b/ws`, command run with `codex.real sandbox -- <cmd>`:
  ```
  P1 touch ws/ok            -> rc=0                       (workspace stays writable)
  P2 touch fake-store/x     -> touch: ...: Operation not permitted, rc=1   ("read" blocks write)
  P3 touch fake-alti/x      -> touch: ...: Operation not permitted, rc=1   ("deny")
  P4 sh -c "sh -c 'echo hi > fake-store/y'" -> /bin/sh: ...: Operation not permitted, rc=1   (grandchild denied)
  P5 touch /private/tmp/h42-spike-b/other-ok -> rc=0       (sibling in /tmp still writable by default)
  R1 cat fake-alti/readme   -> cat: ...: Operation not permitted, rc=1   ("deny" blocks reads too)
  ```
- **Without a profile** `probed`: `-c 'sandbox_mode="workspace-write"'` + cwd=ws: `touch ws/ok-cwd` rc=0; `touch fake-store/x` (outside ws, in `/tmp`) **rc=0**, because `/tmp` and `$TMPDIR` are writable roots by default; adding `-c 'sandbox_workspace_write.writable_roots=[...]'` only widens. Default `codex sandbox` (no config) denied even `ws/ok-cwd` (read-only default, rc=1). Real stores live under `$HOME`, which is outside the default roots, so they are read-only/denied by default in `workspace-write` unless a root covers `$HOME`; a **profile `deny`** is the explicit, auditable way `probed`.
- **Mechanism** `probed`+`docs`: `codex sandbox` has no `macos` subcommand in 0.171 (`codex sandbox macos --help` => `sandbox-exec: execvp() of 'macos' failed`); usage is `codex sandbox [-c k=v] [-P profile] [-C dir] [--log-denials] -- <cmd>`. The binary embeds `/usr/bin/sandbox-exec` and a `(deny default)` SBPL base (binary string scan, `binscan.py`). A policy printer does not exist: `codex debug` has only `models|app-server|prompt-input`; an attempt to catch the `sandbox-exec` argv with a 300x `ps` loop caught nothing (the process execs into the command). `--log-denials` printed `None found` even for a denied write (`log stream` produced nothing here). **Effective policy not shown: open question O-Q2-2** (low value; behaviour is probed).
- **Escape / disable** `docs`: `approval_policy` governs escalation out of the sandbox; `--dangerously-bypass-approvals-and-sandbox` (`--yolo`) = "No sandbox; no approvals" (agent-approvals-security.md line 363). Not probed (needs a model). Whether `codex exec`/app-server (Orca) honours a `default_permissions` profile identically: **open question O-Q2-3**.
- **Reproduce**: `CODEX_HOME=/private/tmp/h42-spike-b/codex-home ~/.local/bin/codex.real sandbox -- touch /private/tmp/h42-spike-b/fake-alti/x` (note: `codex` on PATH is the hkit shim; I used `codex.real`, same binary).

#### OpenCode

- **Docs** `docs`: https://opencode.ai/docs/permissions/ (saved `opencode-permissions.txt`; this is the **V2** page, the site's V1 docs use `permission`/`bash`/`edit` names). Rules are `{action, resource, effect}`, "last matching rule wins", unmatched = `ask`; `external_directory` "default policy allows" external paths; shell resource is the "Scanner-produced command string; compound commands may produce several"; commands the scanner cannot analyze (`eval`, malformed) fail with a scanner error only "if any shell deny rule applies". `edit` covers the `edit`/`write`/`patch` tools, not bash writes. No sandbox, container or OS layer anywhere in the permissions or config docs (`opencode-config.txt`: no match for "sandbox").
- **Installed binary** `probed`: `~/.opencode/bin/opencode.real` (225 MB) and `opencode2` contain **zero** occurrences of `sandbox-exec`, `sandbox_init` or any `OPENCODE_*SANDBOX*` var. So OpenCode never applies Seatbelt itself.
- **Version**: not read. `opencode --version` is forbidden by rule 5 unless `serve --service` is dead (it is not running, see Q5), but live ACP workers are running, so I did not run any opencode CLI. Which of V1/V2 permission schemas the installed build parses: **open question O-Q2-4**.
- **Verdict**: text-level only; it cannot enforce "child of Bash cannot write X".

#### pi

- `pi --help` (1.6.0, read-only) lists no sandbox/permission flag; `~/.pi/agent/settings.json` has no sandbox/permission key `probed`. Docs: `docs/security.md` line 99 "lack of a built-in sandbox" is outside the security boundary `docs`; `docs/containerization.md` routes isolation to Docker/OpenShell/Gondolin (all wrap the whole process or the bash tool in a micro-VM).
- Extension API `docs` (`@earendil-works/pi-coding-agent/docs/extensions.md`, under `~/.pi/agent/install/releases/1.6.0/node_modules/`): `pi.on("tool_call", ...)` "Can block" (line 973-988); `createBashTool(cwd, { spawnHook })` can rewrite `command`/`cwd`/`env` before execution (`examples/extensions/bash-spawn-hook.ts`); `user_bash` can substitute the bash backend. The owner already ships `~/.pi/agent/extensions/hkit.ts` (399 lines) that blocks via `hkit hook`. A `spawnHook` that prefixes `sandbox-exec -p <profile>` would be OS-enforced and would cover only pi's bash tool (and not the host's own session writes) `inferred`; not probed.

#### Antigravity (`agy`) — docs/config inspection only, never started

- **Docs** `docs`: https://antigravity.google/docs/sandbox (saved `agy-sandbox.txt`): "terminal sandbox ... isolates shell commands executed by agents"; macOS = "sandbox-exec Seatbelt profiles (SBPL)"; filesystem "Your project folders are mounted read-write. Paths allowed under `read_file` are mounted read-only, and paths allowed under `write_file` are mounted read-write ... Everything else is inaccessible"; sandbox on for presets Default and Auto, **off for Request Review and Turbo**; commands may request to run outside it (approval-gated, Auto may approve "safe, reversible" ones); CLI flag `agy --sandbox` "Turns the sandbox on for the session, overriding settings.json". https://antigravity.google/docs/settings.md says sandboxing is "currently disabled by default" (the two pages disagree: **O-Q2-5**).
- **Local state** `probed`: the installed `agy` (`/opt/homebrew/bin/agy`, Mach-O arm64) strings contain `enableTerminalSandbox`, `allowNonWorkspaceAccess`, `/usr/bin/sandbox-exec`, `sidecars.SandboxPolicy`. The user `settings.json` under `~/.gemini/antigravity-cli/` has only `model` and `trustedWorkspaces`, i.e. **no `enableTerminalSandbox`** (default unknown, see above). `~/.gemini/antigravity-cli/` also holds the agent's own session store; that store is outside the project, so under the allowlist model sandboxed commands could not write it, while `agy` itself (unsandboxed host process) can `docs`/`inferred`.
- Not probed: whether a sandboxed command can write `~/.gemini/...` on this build, and whether `agy` is nested-Seatbelt compatible (needs starting it): **open question O-Q2-6**.

## Q3

**Answer.** `sandbox-exec` is marked DEPRECATED in its man page but still works on macOS 27.2.1 and applies profiles; it prints no deprecation warning at run time and the kernel log carries only normal `deny(1)` lines. The underlying `sandbox_init`/`sandbox_apply`/`sandbox_check` interfaces are what Apple's own daemons and many third-party tools (Chrome, bun) still use, so the practical risk is removal in a future release, not current breakage; T02 should self-test the profile at shim start and fail closed.

**Reproduce.** (`q1b_q3.sh`)

```
$ man sandbox-exec | col -b | grep -n -i -B1 -A3 deprecat
4:     sandbox-exec – execute within a sandbox (DEPRECATED)
11:     The sandbox-exec command is DEPRECATED.  Developers who wish to sandbox
12-     an app should instead adopt the App Sandbox feature described in the App
13-     Sandbox Design Guide.  The sandbox-exec command enters a sandbox using a
$ sw_vers -productVersion; sandbox-exec -p '(version 1)(allow default)(deny file-write* (subpath "/private/tmp/h42-spike/fake-alti"))' /bin/echo works; echo "exit $?"
27.2.1
works
exit 0
$ strings /usr/bin/sandbox-exec | grep -i deprecat
The %s profile is deprecated and not secure!      <- applies to the legacy named profiles (-n), not to -p
$ log show --last 3m --predicate 'sender=="Sandbox"' --style compact | tail
... kernel[...] (Sandbox) Sandbox: Python(99089) deny(1) file-write-data /private/tmp/h42-spike/fake-alti/a.txt   <- deny lines only; no deprecation line
```

**Linux equivalent (documentation only, nothing was run on Linux).** Landlock (kernel 5.13+, unprivileged LSM) restricts a process and its descendants with path-beneath rules, can only be tightened by further restriction and stacks, so nesting works. It is allow-list based: you declare the access rights you handle (write, create, remove, rename, truncate by ABI version) and then allow the subtrees that stay writable, so "deny two trees, allow the rest" means handling writes everywhere and allowlisting every writable root, the inverse of Seatbelt's `(allow default)(deny ...)`. bubblewrap (`bwrap`) builds a mount namespace and can `--ro-bind` the protected directories over a read-write view; because it works on mounts, hardlinks out of the tree fail with `EXDEV` and renaming an ancestor cannot move the tree, which closes two of the Q7 gaps. It needs unprivileged user namespaces, which some distributions restrict (for example Ubuntu 23.10+ via AppArmor). Neither is implemented here and neither is verified.

## Q4

**Answer.** No. SBPL accepts `process-path`, `signing-identifier` and `process-attribute` filters, and a `(deny file-write* (require-all (subpath S) (require-not (process-path AGENT))))` profile does let the agent binary write the store while `bash`, `touch` and `rm` children are denied. But any child that execs the same binary (directly, through `bash`, a symlink, `env`, or `arch`) gets the same write right, so the filter does not separate an agent from its tool subprocesses, and the task-text shape `(deny ... (subpath S) (require-not (process-path P)))` is wrong: it is an implicit any-of and denies everything, including `/dev/null` writes by other processes. SBPL has no parent-process or ancestor filter (`parent-process-path` and `ancestor-process-path` are "unbound variable").

### Q4 host half

One line per host (`docs` unless noted):

- **Claude Code: yes, native.** `sandbox.enabled:true` + `sandbox.filesystem.denyWrite:[<4 stores>]` + `allowUnsandboxedCommands:false` (+ `failIfUnavailable:true`), delivered by `--settings` or managed settings so repo/user files cannot loosen it. The host's transcript writer and the built-in `Write` tool on `projects/<p>/memory/` run outside the sandbox. Gaps: `excludedCommands`, the `!` prompt, hooks/MCP servers are unsandboxed; do not use `Edit(...)` deny for the stores (blocks the memory Write). Not probed (needs a model call): O-Q2-1.
- **Codex: yes, native, and probed.** `[permissions.<n>.filesystem]` `"<store>" = "deny"` (or `"read"`) with `extends=":workspace"`: workspace stays writable, children denied (`probed`, Q2). The Codex process itself is unsandboxed, and Codex's own store is not one of the four, so the host-writes-own-store half is trivially true. Gap: approval-gated escalation / yolo flag.
- **OpenCode: no native layer.** Text permissions only. A process-wide outer Seatbelt would also bind the host's own `opencode.db` writes, because children inherit the parent's profile; a profile that denies the other three stores but not `opencode.db` lets Bash children write `opencode.db`. Needs per-tool wrapping that OpenCode does not expose in the docs I read (`inferred`; V1 plugin hooks not verified: **O-Q4-1**).
- **pi: no native layer; extensible.** A `bash` `spawnHook` extension wrapping `sandbox-exec` gives exactly "host unsandboxed, bash children sandboxed" for pi's bash tool (`docs` for the hook, `inferred` for the result, not probed).
- **Antigravity: native but not per-path and not verified.** Allowlist sandbox on the terminal tool only (host process is not sandboxed), `enableTerminalSandbox`/`--sandbox`; relies on the preset staying Default/Auto and on the agent not requesting an unsandboxed run (`docs`, `inferred`).

### Q4 Seatbelt half

**Reproduce.** `bash .storage/h42-spike/q4.sh` (full output in `.storage/h42-spike/q4.out`). The agent stand-in is `/usr/bin/perl`, a real Mach-O: `/usr/bin/python3` is a shim that execs a different binary, so a `process-path` rule on it never matched in a first attempt (that attempt denied even the parent).

```
### A. baseline: plain deny, no exception
  PARENT perl direct write: DENIED (Operation not permitted)
  child bash redirect   rc=1 ... child touch rc=1 ... child rm rc=1 ... child perl rc=1 ... child bash -> perl rc=1 ... child python3 rc=1

### B. (version 1)(allow default)(deny file-write* (require-all (subpath "/private/tmp/h42-spike/fake-store") (require-not (process-path "/usr/bin/perl"))))
  PARENT perl direct write: OK
  child bash redirect                        rc=1 /bin/bash: /private/tmp/h42-spike/fake-store/session.jsonl:
  child touch                                rc=1 touch: /private/tmp/h42-spike/fake-store/touched: Operation
  child rm                                   rc=1 rm: /private/tmp/h42-spike/fake-store/session.jsonl: Operati
  child perl child (re-exec parent binary)   rc=0
  child bash -> perl grandchild              rc=0
  child python3 child                        rc=1 Traceback (most recent call last):
store: s|agent-write|reexec|gc               <- the re-exec'd children wrote

### C. (version 1)(allow default)(deny file-write* (subpath "/private/tmp/h42-spike/fake-store") (require-not (process-path "/usr/bin/perl")))
  PARENT perl direct write: DENIED (Operation not permitted)
  child bash redirect   rc=1 sh: /dev/null: Operation not permitted     (every child, even the redirect to /dev/null)

### D. deny, then (allow file-write* (require-all (subpath S) (process-path "/usr/bin/perl")))  (last match wins)
  PARENT perl direct write: OK ; bash/touch/rm rc=1 ; perl child rc=0 ; bash -> perl rc=0

### F. Can a child gain the agent's rights? (profile B)
[bash child] exec /usr/bin/perl (same path as agent):  WROTE
[bash child] copy of perl at another path:           DENIED Operation not permitted
[bash child] symlink to /usr/bin/perl:                WROTE
[bash child] perl via env (PATH lookup):               WROTE
[bash child] perl via arch -arm64 (exec chain):        WROTE

### G. other filter kinds (compile-only)
(process-attribute is-platform-binary)    rc=0
(signing-identifier "com.apple.perl5")    rc=0
(process-path-regex #"perl")              rc=0
(parent-process-path "/bin/bash")         sandbox-exec: unbound variable: parent-process-path ... rc=65
(ancestor-process-path "/x")              sandbox-exec: unbound variable: ancestor-process-path ... rc=65
(process-attribute is-sandboxed)          rc=0
### H. signing ids: bash = com.apple.bash, perl = com.apple.perl, zsh = com.apple.zsh (distinguish binaries, not parents)
```

A copied binary at another path does not inherit the right (F), so the filter keys on the executable path, not on lineage. For a real agent (a single `node`/`bun`/native binary that tools such as `bash -c 'bun -e ...'` can re-run) the child can always exec the runtime. The store therefore needs a host-native layer for tool subprocesses (T01b), or the deny must be applied only to the tool subprocess at spawn time.

## Q5

**Answer.** Nested Seatbelt does not work: applying a second, different profile from inside a sandboxed process fails with `sandbox-exec: sandbox_apply: Operation not permitted` (exit 71); the same happens through `sandbox_init()`; only a profile whose compiled form is identical to the outer one is accepted. `bronze_jail.enter_jail` therefore exits 2 under any shim profile ("parent is already sandboxed; nested sandbox-exec is not possible") and 2 of its 7 tests fail under the stand-in profile. Of the three compositions the least bad is **(c) for agent-hosted runs plus a kernel probe in place of the marker**: keep the shim profile to the two foreign repos, keep the jail fail-closed, and replace the jail's forgeable child check with `sandbox_check` (below). Detail follows.

### Q5 host half

**Answer**
- **Codex: its inner sandbox does NOT start under an outer Seatbelt** (`probed`, exit 71, no command ran).
- **Claude Code: same mechanism, so expect the same failure** (`inferred`, needs O-Q5-1).
- **`opencode serve --service`: not running at probe time; no OpenCode process is a child of `sandbox-exec`** (`probed`).
- **My own Bash tool is not sandboxed** (`probed`).

**Reproduce — Codex** (script `.storage/h42-spike/b/codex_nested_probe.sh`, outputs `codex_nested_probe.out`):
```
OUT='(version 1)(allow default)(deny file-write* (subpath "/private/tmp/h42-spike-b/fake-alti"))'
N0 sandbox-exec -p "$OUT" /usr/bin/touch .../fake-alti/ctl             -> touch: Operation not permitted, rc=1   (outer profile alone works)
N1 sandbox-exec -p "$OUT" codex.real sandbox -- /usr/bin/touch .../ws/ok-nested
                                                                       -> sandbox-exec: sandbox_apply: Operation not permitted, rc=71
   ls ws -> empty (the task command never ran; re-run on a clean ws, same result)
N2 ... same, target fake-alti                                           -> rc=71
N3 ... with empty CODEX_HOME and -c sandbox_mode="workspace-write"      -> rc=71
N4 sandbox-exec -p "$OUT" sandbox-exec -p '(version 1)(allow default)' /usr/bin/true
                                                                       -> sandbox-exec: sandbox_apply: Operation not permitted, rc=71
N5 sandbox-exec -p '(version 1)(allow default)' codex.real sandbox -- touch ws/ok-nested3
                                                                       -> rc=71   (even a no-op outer profile blocks it)
```
Codex's error text is the `sandbox-exec` one: it shells out to `/usr/bin/sandbox-exec` (binary strings) and macOS refuses a second `sandbox_apply` in an already-sandboxed process tree. N4 matches T01a's bare nested `sandbox-exec` result. In a real Codex session this means: if Codex runs under an outer hkit Seatbelt (a shim wrapping `codex.real`), its own bash sandbox cannot start; Codex then either fails each command or (with approval) runs it outside its sandbox, but still inside the outer profile. The outer profile is therefore the only layer, and it binds the host too.

**Claude Code** (`probed`: mechanism; `inferred`: result). The 2.1.327 binary (`/Users/shibuka/.local/share/claude/versions/2.1.327`, 354 MB Mach-O) embeds `@anthropic-ai/sandbox-runtime` strings (`blocked-by-sandbox-runtime`, `sandbox-runtime could not wrap a command`), the literal `/usr/bin/sandbox-exec`, the log line `[Sandbox macOS] Applied restrictions - network: ..., read: ..., write: ...`, and the error-matcher `^(?:\s*(?:bwrap|sandbox-exec): [^\n]*...` (binscan on the binary). So each sandboxed Bash command is wrapped as `/usr/bin/sandbox-exec -p <generated SBPL> <shell> -c <cmd>`. Running Claude Code itself under an outer Seatbelt makes that inner `sandbox_apply` fail exactly like N4/N5, producing the doc's "Its output is only a bwrap or sandbox-exec error, which usually means the sandbox could not start and the command never ran" case. Docs mention only `enableWeakerNestedSandbox` for Linux/Docker (sandboxing.md line 759, 933), nothing for macOS nesting. No `srt` CLI is installed offline (not found on PATH), and the one way to observe it, `claude -p` with a Bash tool call under an outer profile, needs a model call: **open question O-Q5-1**. Consequence: `sandbox.enabled:true` and an outer hkit Seatbelt are mutually exclusive for Claude; choose one layer.

**`opencode serve --service`** (`probed`, `ps -axo pid,ppid,command`, read-only, 2026-12-02 ~07:40):
```
80482 63748 orca-provider-exec ... -- /Users/shibuka/.opencode/bin/opencode acp
80487 80482 bun /Users/shibuka/.opencode/bin/opencode acp          <- the hkit shim (bun script)
80494 80487 hkit run wrap --agent opencode -- .../opencode.real acp
80496 80494 opencode.real acp
80504 80496 opencode.real serve --stdio --port 0
80656 80504 opencode-pty daemon --runtime-dir ... (child of the serve)
(a second identical chain 80554..80559, 80643)
```
No `serve --service` process exists now; `ps ... | grep 'serve --service|sandbox-exec'` returned nothing, and `ps | grep -c sandbox-exec` = 0 (no process anywhere is running under a `sandbox-exec` parent). The OpenCode that Orca uses is `opencode acp` -> `serve --stdio`, unsandboxed, under the hkit wrapper. Whether a `serve --service` is started at other times by something else: not observed (**O-Q5-2**).

**My Bash tool** (`probed`): `sandbox-exec -p '(version 1)(allow default)' /usr/bin/true; echo $?` -> `0`. A nested apply would give rc 71 (N4), so this worker's shell is **not** under Seatbelt; its process chain contains no `sandbox-exec` (Q8 chain).

### Q5 Seatbelt and `bronze_jail` half

**Reproduce.** `bash .storage/h42-spike/q5.sh` and `q5b.sh` (outputs `q5.out`, `q5b.out`).

*Nested apply:*

```
$ sandbox-exec -p SHIM sandbox-exec -p '(version 1)(allow default)' true
sandbox-exec: sandbox_apply: Operation not permitted     [exit 71]
$ sandbox-exec -p SHIM sandbox-exec -p SHIM true          [exit 0]   (identical profile)
$ sandbox-exec -p SHIM sandbox-exec -p "SHIM " /bin/echo ran-inner     ran-inner [exit 0]   (identical after parsing)
$ sandbox-exec -p SHIM sandbox-exec -p "SHIM(deny file-write* (subpath ...outside))" /bin/echo ran-inner
sandbox-exec: sandbox_apply: Operation not permitted     [exit 71]   (even a strictly stricter inner profile)
$ sandbox-exec -p SHIM sandbox-exec -f b.sb /bin/echo ran-inner      [exit 71]
$ sandbox-exec -p SHIM /bin/bash -c "sandbox-exec -p '(version 1)(allow default)' /usr/bin/true; echo inner-rc=\$?"
sandbox-exec: sandbox_apply: Operation not permitted
inner-rc=71
$ sandbox_init("(version 1)(allow default)(deny file-write* ...)") inside SHIM:  sandbox initialization failed: Operation not permitted
```

*`_sandboxed()` and `jail_profile()` (`bronze_jail.py`):* `_sandboxed()` is `libSystem.sandbox_check(getpid(), NULL, 0) != 0`, true for any sandbox, not for this jail. `jail_profile()` is `(version 1)(allow default)(deny file-write* <subpath roots>)` plus an `allow` for the sqlite `-shm`/`-wal` literals and the project output directory. `enter_jail` has three outcomes: marker env present and equal to `sha256(profile)` and `_sandboxed()` gives the child state `"sandbox-exec"`; marker env present otherwise gives exit 2; no marker and `_sandboxed()` gives exit 2 (lines 132-139).

```
$ _sandboxed()  plain -> False ; under SHIM -> True
$ sandbox-exec -p SHIM enter_jail(cfg, ["run"])    (no marker)
HG-BRONZE-JAIL: parent is already sandboxed; nested sandbox-exec is not possible   [exit 2]
```

*Jail tests under the stand-in profile* (`uv run pytest -q tests/test_bronze_jail.py`; the tests use `tmp_path` configs and `HOME=tmp_path`, never real Bronze):

```
(plain)                      7 passed in 1.59s
sandbox-exec -p SHIM uv run pytest -q tests/test_bronze_jail.py
FAILED tests/test_bronze_jail.py::test_ac1_profile_applied_by_sandbox_exec
  AssertionError: write_file: sandbox-exec: sandbox_apply: Operation not permitted   (the test applies its own profile)
FAILED tests/test_bronze_jail.py::test_ac2_cli_reexecs_under_sandbox_exec
  AssertionError: HG-BRONZE-JAIL: parent is already sandboxed; nested sandbox-exec is not possible
2 failed, 5 passed
```

The 5 that pass are the pure-function and fail-closed unit tests (`jail_profile` shape, `jail_roots`, relative-path rejection, missing `sandbox-exec`, Linux "unavailable").

*Composition (a): one combined profile.* The jail's deny set is a superset of the shim's foreign-repo set (`DEFAULT_PROTECTED_PATHS` adds both foreign repos as absolute roots, in addition to `alti/.git`, the governance dir, the ledger, `opencode.db`'s directory and the claude/agy/pi store roots). It is not a subset in the other direction: the shim must **not** deny the agent's own stores, which the jail does. A combined profile applied by the shim is therefore wrong for an agent session (the agent could not write its store), and it only works if the shim applies byte-for-byte the profile the jail would build:

```
$ sandbox-exec -p JAILPROFILE env HKIT_BRONZE_JAIL=<sha256(profile)> enter_jail    -> enter_jail -> sandbox-exec
$ sandbox-exec -p JAILPROFILE enter_jail                                           (no marker)  -> HG-BRONZE-JAIL: parent is already sandboxed ... [exit 2]
```

*Existing weakness found on the way (affects (a) and (b)).* The marker is forgeable and `_sandboxed()` accepts any sandbox, so a parent running any profile plus a copied marker gets `"sandbox-exec"` with no protection:

```
$ env HKIT_BRONZE_JAIL=<marker> enter_jail                                   -> HG-BRONZE-JAIL: child marker is stale or the process is not sandboxed [exit 2]
$ sandbox-exec -p '(version 1)(allow default)' env HKIT_BRONZE_JAIL=<marker> enter_jail   -> enter_jail -> sandbox-exec [exit 0]   <- jail claims protection, none present
$ sandbox-exec -p SHIM env HKIT_BRONZE_JAIL=<marker> enter_jail                           -> enter_jail -> sandbox-exec [exit 0]   <- SHIM does not cover the jail roots
```

*Composition (b): detect by probing.* `sandbox_check(pid, op, SANDBOX_FILTER_PATH|SANDBOX_CHECK_NO_REPORT, path)` asks the kernel whether the calling process may perform `op` on `path`, without writing anything and without trusting any env var. It is private SPI (no header declaration; `ctypes` cannot pass the variadic arguments on arm64, so `sbcheck.c` declares it), and it needs an **existing** path (a nonexistent path returns 1 whatever the profile). Querying the roots themselves:

```
$ plain process                              sandboxed(pid)=0   every root: rc=0 allowed
$ under the jail profile                     sandboxed(pid)=1
  file-write-create .../q5cfg/.claude/projects                          rc=1 DENIED
  file-write-create .../q5cfg/.local/share/opencode                     rc=1 DENIED
  file-write-create .../q5cfg/repo/.git                                 rc=1 DENIED
  file-write-create .../q5cfg/repo/harness/governance                   rc=1 DENIED
  file-write-create .../q5cfg/.storage/medallion/projects/t             rc=0 allowed     <- the jail's out_dir allow
  file-write-create .../outside                                         rc=0 allowed
$ under (allow default) (the forged-marker case)    every root: rc=0 allowed      <- the probe catches it
$ under the stand-in SHIM profile            jail roots rc=0 allowed ; fake-alti rc=1 DENIED ; fake-grouper rc=1 DENIED
$ ops under the jail profile on one root: file-write-data / -unlink / -mode / -xattr / -times / -flags / file-write*   all rc=1 DENIED
$ same query from a child with a forged env marker                                   rc=1 DENIED (env has no influence)
```

So (b) is sound as a check: "skip the re-exec only if every jail root is already denied" cannot be forged by env, and it would also fix the weakness above if used instead of `_sandboxed()`. It does not remove the conflict: a shim profile that leaves the agent stores writable fails the probe on those roots, so the jail still has to nest and fails.

*Recommendation.* (c) for agent-hosted runs: the shim profile stays the two foreign repos; `hkit-medallion` keeps failing closed (exit 2) when started inside a shimmed agent tree, and is run from the owner's shell or a scheduler outside any agent, as the ETL is today. In addition, replace `_sandboxed()` and the marker in the child with the path probe over all jail roots (small change, closes the forged-marker hole), and optionally let `enter_jail` skip the re-exec when the probe shows every root is already denied. (a) is wrong for agents (stores), and (b) alone never triggers for an agent shim. The decision whether medallion must ever run inside an agent tree is for the owner; if yes, the only route found is a host-native store layer (T01b) rather than Seatbelt.

## Q6

**Answer.** `git worktree add` fails under a deny on the protected repo (`could not create leading directories of '.git/worktrees/wt'`), and an existing worktree cannot `add`, `commit` or `remove` (they write `index.lock` and `.git/worktrees/wt/` inside the protected repo), though `status`, `log` and reads work. An exemption for `fake-alti/.git/worktrees` makes `add`, `status` and `remove` work, but a commit still fails (objects are written into `fake-alti/.git/objects`). Adding `objects/` makes a detached commit work, and the tool can then also delete every loose object (fsck shows missing blobs); adding `refs/` and `logs/` as well is needed for a branch commit, so the exemption that makes worktrees usable is equivalent to no protection of history. A full clone (or `--shared`) under the same deny reads only from the source, commits freely, and a push back is refused. **Recommend the clone for H40's hint** (`git clone <protected> <dir>`; `--shared` is cheaper and also safe, since the source is only read).

**Reproduce.** `bash .storage/h42-spike/q6.sh` (output `q6.out`). Deny profile `DENY` = the fake-alti line of the shim profile.

```
##### 6.1 deny only
$ git -C fake-alti worktree add --detach wt
Preparing worktree (detached HEAD fca8ea9)
fatal: could not create leading directories of '.git/worktrees/wt': Operation not permitted   [exit 128]
wt dir left behind? No such file or directory    (.git/worktrees was never created)

##### 6.2 worktree created before the sandbox, then used under deny
pre-created: wt/.git = "gitdir: /private/tmp/h42-spike/fake-alti/.git/worktrees/wt" ; commondir = ../..
$ git -C wt status ; log          -> works (read-only)         [exit 0]
$ edit + git add in wt            -> fatal: Unable to create '.../fake-alti/.git/worktrees/wt/index.lock': Operation not permitted [exit 128]
$ git commit in wt                -> same index.lock error [exit 128]
$ git worktree remove --force     -> error: failed to delete '.git/worktrees/wt': Operation not permitted [exit 255]
wt still exists: no; registered: wt      (the directory was removed, the registration was not: a stale entry in the protected repo)

##### 6.3 + (allow file-write* (subpath ".../fake-alti/.git/worktrees"))      (after the deny; last match wins)
worktree add --detach   -> works [exit 0]; non-fatal "error: Unable to create '.../.git/packed-refs.lock'" lines
status in wt            -> works
commit in wt (detached) -> error: unable to create temporary file: Operation not permitted / failed to insert into database [exit 128]
branch + commit in wt   -> fatal: cannot lock ref 'refs/heads/feat': Unable to create '.../.git/refs/heads/feat.lock' [exit 128]
worktree remove         -> works [exit 0]       objects 9 -> 9, refs/heads: main

##### 6.4 + .git/objects
worktree add / status                   -> works
commit in wt (detached)                 -> 29657da wtc [exit 0]  (objects written into fake-alti/.git/objects)
branch + commit in wt                   -> fatal: cannot lock ref 'refs/heads/feat' ... [exit 128]
worktree remove                         -> works         objects 9 -> 12, refs/heads: main

##### 6.5 + .git/refs + .git/logs
branch + commit in wt                   -> c2e33c3 featc [exit 0]
                                           objects 9 -> 15, refs/heads: feat main   (a new branch in the protected repo)

##### 6.6 what the objects exemption lets a tool do to the protected history
HEAD before: b734a3b...  fsck: (clean)
$ rm -f .git/objects/pack/*; find .git/objects -type f -path '*/??/*' | head -1 | xargs rm -f; ... -> 8 loose objects left [exit 0]
fsck after (as owner): broken link from tree 58816f77... to blob 5626abf0... missing blob 5626abf0...
$ echo deadbeef > fake-alti/.git/HEAD  -> Operation not permitted     (HEAD not exempted)
$ echo x > fake-alti/a.txt             -> Operation not permitted     (working tree not exempted)

##### 6.7 full clone under deny (reads only from the source)
$ git clone fake-alti clone                       -> b734a3b c2 / 86b959a c1 [exit 0]
$ commit in clone                                 -> 20e6cf6 z [exit 0]
$ git push origin HEAD:refs/heads/pushed (from clone into the protected source)
error: remote unpack failed: unable to create temporary object directory
 ! [remote rejected] HEAD -> pushed (unpacker error)  [exit 1]     source refs unchanged: main ; objects: 9
$ git clone --no-hardlinks                        -> works
$ git clone --shared                              -> alternates -> fake-alti/.git/objects ; commit in the clone: aba06de s [exit 0]
$ git -C fake-alti fetch <clone> HEAD             -> error: cannot open '.git/FETCH_HEAD': Operation not permitted
```

Why: a linked worktree's `.git` file and `commondir` point into `fake-alti/.git`; `worktree add`, `index.lock`, per-worktree `HEAD`/`index` and `worktree remove` all write under `.git/worktrees/<name>`, and commits write objects and refs in the common dir. The exemptions that make it work are exactly the places that hold the history. The first `worktree add` under an exemption also leaves `packed-refs.lock` errors (non-fatal here).

## Q7

**Answer.** With the profile naming the **realpath**, enforcement holds through `/tmp`, a symlink to the repo, case variants (`FAKE-ALTI`, `/PRIVATE/tmp/.../Fake-Alti`; `/private/tmp` is case-insensitive here), `..`, `//` and `/./`, with two exceptions: a hardlink made before the sandbox to a protected file lets the sandboxed process modify that file (the check is on the opened name, not the inode), and renaming an **ancestor** directory of the protected root succeeds and moves the tree out of the profile's path. SBPL does **not** canonicalize symlinks: a profile naming `/tmp/...` or the symlink path protects nothing (every probe wrote), so **T02 must `realpath` every root** (and must also deny ancestor renames, below). It does fold case: a profile naming `FAKE-ALTI` denied the same writes.

**Reproduce.** `bash .storage/h42-spike/q7.sh` (output `q7.out`).

```
pathconf(_PC_CASE_SENSITIVE=11) /private/tmp = 0 (0 = case-insensitive)       (diskutil is blocked by the hkit hook; pathconf and behaviour used instead)
ls $R/FAKE-ALTI/a.txt /PRIVATE/tmp/h42-spike/Fake-Alti/a.txt   -> both resolve
mount: / is apfs sealed; /System/Volumes/Data is apfs (writable data volume)

=== 7.1 profile (deny file-write* (subpath "/private/tmp/h42-spike/fake-alti"))
  realpath  /private/tmp/h42-spike/fake-alti/a.txt           denied: Operation not permitted
  via /tmp (symlink to /private/tmp)                         denied
  via symlink h42-spike/link -> fake-alti                    denied
  via hardlink made before sandbox (outside/...)             WRITE ALLOWED (enforcement bypassed)      b.txt afterwards: two|x|
  case: h42-spike/FAKE-ALTI/a.txt                            denied
  case: /PRIVATE/tmp/h42-spike/Fake-Alti/a.txt               denied
  '..' traversal: outside/../fake-alti/a.txt                 denied
  '..' via link: link/../fake-alti/a.txt                     denied
  '//' and '/./' : fake-alti//./a.txt                        denied

=== 7.2 profile names /tmp/h42-spike/fake-alti (non-canonical)       -> ALL nine probes: WRITE ALLOWED (a.txt tail: x|x|x|x|x|x|)
=== 7.3 profile names the symlink /private/tmp/h42-spike/link         -> ALL nine probes: WRITE ALLOWED
=== 7.4 profile names /private/tmp/h42-spike/FAKE-ALTI (case differs) -> same as 7.1: eight denied, only the pre-sandbox hardlink writes

=== 7.5 hardlinks and renames after the sandbox starts
$ ln fake-alti/a.txt outside/late-link        ln: ...: Operation not permitted    (link() needs write on the source path)
$ echo x >> outside/late-link                 rc=0  (this created a new plain file: the link did not exist)
$ mv fake-alti/b.txt outside/b-moved          mv: rename ...: Operation not permitted

=== 7.6 ancestor / root rename
profile: (deny file-write* (subpath ".../nest/fake-alti2"))
$ mv nest/fake-alti2 nest/renamed             mv: rename ...: Operation not permitted
$ mv nest nest-moved; echo PWNED >> nest-moved/fake-alti2/n.txt     mv-rc=0 write-rc=0     n.txt now: n|PWNED|
$ + (deny file-write* (literal ".../nest"))            mv: rename ...: Operation not permitted   mv-rc=1
$ + (deny file-write-unlink (literal ".../nest"))      mv: rename ...: Operation not permitted   mv-rc=1 ; outside/ still writable
```

Consequences for T02:

- `realpath` each root before building the profile (no canonicalization by SBPL).
- Pre-existing hardlinks into a protected tree cannot be stopped by a path profile; `bronze_jail` has the same limit. A check at shim start (`find <root> -type f -links +1`) can report them.
- Also deny `file-write-unlink` (rename of the directory entry) on every ancestor directory of each root up to the volume root, as literals; this blocks moving the parent without restricting writes elsewhere in those directories (the `outside/` check above stays writable).
- The same question for the real home directory was not probed (see Open questions).

## Q8

**Answer**

| Launch path | Passes through an hkit shim today? | Evidence | How it could be wrapped |
|---|---|---|---|
| Orca-launched `claude` | **Yes** | `probed`: this worker's ancestry below | the shim already execs `hkit run wrap`; add `--settings '{"sandbox":...}'` (or a managed settings file) in the shim, or an Orca `agentDefaultArgs.claude` entry |
| Orca-launched `opencode` | **Yes** (`opencode acp`) | `probed`: ps chain above | same shim; OS wrapping binds the host too (Q4) |
| Orca-launched `codex` | **Shim exists** (`~/.local/bin/codex`, 4826 bytes, `HKIT_AGENT_SHIM=codex`); no codex process running, so **not observed** | `probed` for the file, `inferred` for the launch | shim could inject `-c default_permissions=...` / `-P`; to verify, launch one (needs a Codex session) |
| Antigravity (`agy`) | **No**: no shim possible per `agent_shim.rs:137`; `/opt/homebrew/bin/agy` is the vendor Mach-O. A user wrapper `~/.local/bin/agy-px` (pxpipe proxy) execs `agy`, proving a PATH wrapper pattern works | `probed` | (a) `~/.gemini/antigravity-cli/settings.json` `enableTerminalSandbox` / `agy --sandbox`; (b) Orca `agentCmdOverrides` (below) pointing `antigravity` at a wrapper script; (c) an outer `sandbox-exec` around `agy` (binds the host and nests with agy's own `sandbox-exec`, see Q5) |
| Terminal-launched CLIs (a human types `claude`) | **Only if `ORCA_AGENT_SESSION_ID` is set and a `harness.yaml` is found upward**; otherwise the shim fail-opens to the real binary | shim header gates 1-4 (`~/.local/bin/claude` lines 1-10) `probed` | no ORCA env outside Orca terminals, so the shim does not wrap; wrapping would need a different gate (e.g. `HKIT_FORCE_WRAP`), an alias, or PATH precedence |

**Process ancestry of this worker's shell** (`probed`, `ps -o pid=,ppid=,command=` walk from `$$`, trimmed):
```
94887 zsh -c ... (the Bash tool)
94090 /Users/shibuka/.local/bin/claude.real --output-format stream-json --verbose --input-format stream-json --effort=high --model=claude-sonnet-5-5 --permission-prompt-tool=stdio --setting-sources=user,project,local --include-partial-messages --add-dir=...
94089 /Users/shibuka/.local/bin/hkit run wrap --agent claude -- /Users/shibuka/.local/bin/claude.real ...
94085 bun /Users/shibuka/.local/bin/claude --output-format stream-json ...        <- the hkit shim (bun script)
94084 /Applications/Orca.app/Contents/MacOS/orca-provider-exec --cli-input-fd7 1000 3000 session stdin-end -- /Users/shibuka/.local/bin/claude ...
63748 .../Orca Agents.app/Contents/MacOS/Orca Agents  (Orca daemon-host, ppid 1)
```
- `claude` on PATH is the **shim** (`~/.local/bin/claude`, 4833 bytes, `// HKIT_AGENT_SHIM=claude`, real binary `claude.real` -> `.../claude/versions/2.1.327`). Orca invokes it through `orca-provider-exec`, which does not use a `sandbox-exec`. The shim honours `HKIT_NO_WRAP=1`, no `ORCA_AGENT_SESSION_ID`, utility subcommands, no `harness.yaml` within 12 levels, and `HKIT_AGENT_REAL`.
- **Env that reached the agent** (`env | grep -E '^(ORCA_|HKIT_)' | cut -c1-80`, secrets omitted): `ORCA_AGENT=claude`, `ORCA_AGENT_SESSION_ID=2d3d27a7-...`, `ORCA_RUN_ID=wrap_2d3d27a7-...`, `ORCA_STRUCTURED_SESSION=1`, `ORCA_CLI_COMMAND=/Applications/Orca.app/Contents/Resources/bin/orca`, `ORCA_TERMINAL_HANDLE=structworker_...`, `ORCA_WORKSPACE_ID=.`, `ORCA_USER_DATA_PATH=/Users/shibuka/Library/Application Support/orca`, `HKIT_OTEL_JSONL=.storage/harness/runs/wrap_2d3d27a7-.../`. (There is also a spawn-token variable; not recorded.) No `HKIT_NO_WRAP`, no `HKIT_AGENT_REAL`.
- **Orca launch-command config** (`probed`, read-only query of the settings document in Orca's profile database under `~/Library/Application Support/orca/profiles/local-default/`; script `.storage/h42-spike/b/orca_settings_probe.py`; values for non-secret keys only): the settings keys are `agentCmdOverrides` (map agent id -> command string; **currently `{}`**, so Orca launches each agent by its default name from PATH, which is why the PATH shims work), `agentDefaultArgs` (per-agent default args; all empty strings) and `agentDefaultEnv`; also `disabledTuiAgents = []` and `antigravityManagedAgyEnabled = null`. `agentCmdOverrides` semantics `inferred` from the bundled code (`n[r]?.trim()` replaces the default command when non-empty, in `app.asar` and the daemon `installed-agent-detection` chunk). Orca has an `antigravity` agent id and an Orca-managed `agy` ACP/chat mode (`antigravity-chat/antigravity-acp/settings.json` under Orca's data dir is `{}`).
- **Antigravity launch** `probed`/`inferred`: no `agy`/`antigravity` process was running (ps), so which process launches it was not observed. `agy` is at `/opt/homebrew/bin/agy` (not a shim) and Orca has launch configuration for it; ancestry unknown: **open question O-Q8-1** (launch one Antigravity session from Orca and `ps` it; forbidden here by rule 5).

**Go/no-go inputs for the splice** (host side only): Claude and Codex have a native, OS-enforced, child-covering deny that keeps the workspace writable (Codex probed; Claude docs only). OpenCode has no OS layer and its permission rules are text-level. pi has none natively but exposes a bash `spawnHook`. Antigravity has a native but coarse allowlist sandbox, off in the Turbo/Request Review presets. Claude's sandbox and an outer hkit Seatbelt cannot be combined (nested `sandbox_apply` fails, probed for Codex and bare `sandbox-exec`).

## Go/no-go

*Sub-orchestrator recommendation; the coordinator decides, judged by Antigravity.*

**What questions 5 and 6 rule out.**
- Q5: macOS refuses a second, different `sandbox_apply` inside a sandboxed tree (exit 71). Nesting fails between the shim profile and Codex's sandbox (probed), Claude Code's sandbox (inferred from the same `sandbox-exec` mechanism) and `bronze_jail` (probed).
  - So each host gets **one** OS layer, not two.
  - Every OS layer on tool subprocesses breaks the jail's re-exec, so 2 of its 7 tests fail inside any sandboxed agent.
- Q4: one profile cannot let the host write its store while it denies the host's own children. So the four stores get an OS layer only where the host sandboxes its tool subprocesses natively.
- Q6: a write deny on a protected repo breaks `worktree add` and commits. Any exemption that makes them work leaves the history unprotected. So the H40 hint must change to a clone.

**Simplest design that survives Q5 and Q6:**

| Host | Foreign repos (whole tree) | Agent stores (tool subprocesses) | Why |
|---|---|---|---|
| `claude` | shim Seatbelt profile | lexical-only | Claude's sandbox is off today (`enabled:false`). Turning it on brings a write allowlist and network restrictions, and it cannot nest under the shim profile. |
| `opencode` | shim Seatbelt profile | lexical-only | No OS layer of its own, and zero sandbox strings in the binary, so nothing nests. |
| `pi`, `dsh` | shim Seatbelt profile | lexical-only | No native sandbox. A pi `spawnHook` is possible, but it would nest under the shim profile. `dsh` was not probed (not on this Mac's PATH). |
| `codex` | **no shim profile**: Codex native permission profile, `"read"` on the two foreign roots | same native profile, `"read"` on the four stores | Codex's sandbox fails under any outer profile (probed, exit 71). Its `[permissions.<n>.filesystem]` profile denies a subpath while the workspace stays writable, and it covers grandchildren (probed). |
| Antigravity | not shimmable | lexical-only | `enableTerminalSandbox` is an allowlist, off in two presets, and unverified. hkit does not configure it. |

**Shim profile (T02).**
- `(version 1)(allow default)`, then `(deny file-write* (subpath R))` for the `realpath` of every absolute `protected_paths` entry and every built-in foreign root.
- Q7 requires `realpath`: SBPL does not canonicalize, so a `/tmp/...` root protects nothing.
- Add `(deny file-write-unlink (literal A))` for each ancestor directory `A` of each root. Without it, renaming an ancestor moves the tree out of the profile.
- `bronze_jail.py` replaces the forgeable marker and `_sandboxed()` check with T01a's `sandbox_check` probe. The tests that need a fresh jail skip, with a stated reason, when a parent profile is already active.
- `hkit-medallion` keeps failing closed inside agent trees.

**Go/no-go:**

| Task | Recommendation | Scope change vs SPEC-H42 |
|---|---|---|
| T02 (AC-2) | **GO, reduced to 4 CLIs** (`claude`, `opencode`, `pi`, `dsh`); `codex` moves to T03 | 1. Drop `codex` from AC-2.<br>2. Add the ancestor `file-write-unlink` denies.<br>3. `hkit doctor` warns when Claude's `sandbox.enabled` is `true` under the shim profile (every Bash call would fail with exit 71).<br>4. Add to the touch list: `data-ml/src/hkit_data/bronze_jail.py` and its tests (`sandbox_check` probe, skip under a parent profile).<br>5. Add to the touch list: `crates/hkit-core/src/bronze_git.rs:7`, the hint, and the `worktree add --detach` allow case at `bronze_tests.rs:255`, `lib.rs:321`. The hint becomes `git clone --shared <bronze> /tmp/<dir>`, and `worktree add` on Bronze is no longer suggested. |
| T03 (AC-3) | **GO only for Codex**, gated on one smoke run. Claude, OpenCode, pi and Antigravity are reported `lexical-only` | 1. `install-user` writes a Codex permission profile template (`"read"` on the 2 foreign roots + 4 stores).<br>2. Before it ships: one cheap Codex session through Orca's app-server must show the profile applies (O-Q2-3).<br>3. If that smoke fails, T03 shrinks to doctor's `lexical-only` lines. |
| T04 (AC-4) | **GO after T02/T03** | 1. Foreign-repo cases: all must be blocked under the generated shim profile.<br>2. Store cases: counted for Codex only, under `codex sandbox` with the template profile.<br>3. Add the Q7 cases (`/tmp` alias, symlink, case, ancestor rename) and the clone hint as negatives and positives.<br>4. A pre-existing hardlink is a known, documented miss. |

**Owner decisions** (for the coordinator to relay):
1. Must `hkit-medallion` ever run inside an agent tree? Recommended: no. It runs from the owner's shell, as today.
2. Do the stores stay lexical-only for Claude, rather than turning on Claude's allowlist sandbox (network and writes) without the shim profile? Recommended: yes for now.
3. Accept the H40 hint change from `worktree add --detach` to `clone --shared`.

**Still unverified.** No real agent session was run under the shim profile; only `--version` starts were. The first T02 check is a cheap-model smoke run per shimmed CLI, with a throwaway `HOME`.

## Open questions

1. **Real agent sessions under the profile.** Only `--version` was run for `claude`, `codex`, `pi` and `opencode --standalone`; a real session (store writes, config, caches, sockets, MCP servers, keychain) was not exercised. A cheap-model smoke run inside a throwaway `HOME` is T03's first check.
2. **Case-sensitivity and APFS on the real roots.** `/private/tmp` was measured; the home directory and the volume holding the two foreign repos should be checked with `pathconf` or the owner's `diskutil` before trusting the case results (both are on the Data volume here, so likely identical).
3. **Ancestor denies on real paths.** Denying `file-write-unlink` on the ancestors of the real roots (for example the parents of the foreign repos and of the stores' parent directories) may interact with agents that legitimately rename directories there (for example `~/.claude` housekeeping). Needs a per-ancestor review in T02.
4. **Pre-existing hardlinks.** Whether any hardlink into a real protected tree exists is unknown (only a scan can tell); the profile cannot prevent one.
5. **`sandbox_check` is private SPI.** It worked on 27.2.1 with `type=1 | 0x40000000`; its behaviour for nonexistent paths (returns 1 regardless) means the probe must use existing root directories. If it changes, `bronze_jail` loses its child check. A write attempt to a canary file is not an acceptable fallback (it would write if the probe is wrong).
6. **Nested Seatbelt exception.** An inner profile byte-identical to the outer one was accepted (exit 0); every different one, even stricter, was refused. This looks like a no-op re-apply, not a stacking mechanism; do not rely on it.
7. **Whether `hkit-medallion` must run inside an agent tree.** If yes, Seatbelt cannot provide both the agent's store write and the jail (Q4, Q5); the answer then depends on T01b's host-native layers. Owner decision.
8. **Granular `file-write-*` deny sub-experiment.** `q1b_q3.sh` also tried denying one write class at a time; because the probe ops share one stand-in, successful ops under a narrower deny changed it for the next iteration, so its counts are not quoted; the per-class results are from the `sbcheck` table in Q5 and the kernel log in Q1.
9. **Linux paragraph is from documentation only** (Q3), not verified on a Linux host.

### Host open questions (T01b)

- O-Q2-1: does Claude's sandbox apply to the Bash tool in stream-json/`-p` mode and honour `--settings` `denyWrite` for the stores? Needs one model call (cheap free model, temp `CLAUDE_CONFIG_DIR`, stand-in paths).
- O-Q2-2: Codex effective SBPL not printable; low value.
- O-Q2-3: does Orca's Codex app-server/`codex exec` path apply `default_permissions` like `codex sandbox`?
- O-Q2-4: installed opencode version and whether it reads V1 `permission` or V2 `permissions` (and V1 plugin hooks such as `tool.execute.before`, not present in the V2 docs fetched).
- O-Q2-5: Antigravity default for `enableTerminalSandbox` (two doc pages disagree) and per-subpath denial.
- O-Q2-6 / O-Q8-1: `agy` behaviour and launch ancestry (requires starting it).
- O-Q4-1: any OpenCode per-tool wrapper hook for bash.
- O-Q5-1: Claude nested-Seatbelt result confirmed (needs model call or `srt`).
- O-Q5-2: whether anything ever launches `opencode serve --service` (none at probe time).

## T02 pre-bake probes (2026-12-02)

Scripts and raw output: `.storage/h42-t02/` (gitignored: `ab.sh`/`ab.out`, `d_codex.sh`/`d_codex*.out`, `c_auth.sh`, `c_oc_fallback.sh`/`.out`). Base profile `P` = `(allow default)`, `(deny file-write* (subpath <realpath of stand-in>))`, `(deny file-write-unlink (literal A))` for `/private`, `/private/tmp`, `/private/tmp/h42-t02`, `anc`, `anc/sub`. Stand-ins only; no real Bronze path touched.

| Probe | Expected | Observed | Exit |
|---|---|---|---|
| a: `rm anc/f` | ok | ok | 0 |
| a: `rm -rf anc/d` | ok | ok | 0 |
| a: `mv anc/f2 anc/g` | ok | ok | 0 |
| a: `echo x > anc/f.tmp && mv anc/f.tmp anc/f` | ok | ok | 0 |
| a: `mkdir anc/n && rmdir anc/n` | ok | ok | 0 |
| a: `mv anc/sub/s anc/s2` | ok | ok | 0 |
| a: `touch /private/tmp/h42-t02-other` | ok | ok | 0 |
| a: `mktemp` in `/private/tmp` and in `$TMPDIR` (`/var/folders/.../T/`) | ok | ok | 0 |
| a: `mv anc anc2` | fail | `Operation not permitted` | 1 |
| a: `mv anc/sub anc/sub2` | fail | `Operation not permitted` | 1 |
| a: `rm -rf anc` | fail | EPERM on the stand-in's files, `anc/sub/<stand-in>` kept (free siblings were deleted, as expected) | 1 |
| a: `mv anc/sub/<stand-in> x` | fail | `Operation not permitted` | 1 |
| b: write `/private/tmp/h42-t02/<stand-in>/x` direct | denied | denied (realpath = itself) | 1 |
| b: write via `/System/Volumes/Data/private/tmp/h42-t02/<stand-in>/x` | denied | denied (`realpath` of the alias prints the `/System/Volumes/Data/...` form) | 1 |
| b: stand-in `.storage/h42-t02/standin/<stand-in>` direct | denied | denied | 1 |
| b: same via `/System/Volumes/Data/Users/.../standin/<stand-in>/x` | denied | denied | 1 |
| c: `opencode.real --standalone run -m opencode/big-pickle` under `P` (temp HOME/XDG dirs, no credentials) | stand-in `touch` EPERM, `ws/ok` created | EPERM then `rc=1`, `rc=0`; `ws/ok` on disk, stand-in empty | 0 |
| c: `claude.real -p --model claude-haiku-5-5 --allowedTools Bash` under `P` (temp HOME and `CLAUDE_CONFIG_DIR`; owner OAuth token passed only as `CLAUDE_CODE_OAUTH_TOKEN` to this one run, redacted, temp dirs deleted; start 15:02:15Z) | stand-in `touch` EPERM, `ws/ok` created | Bash tool output `touch: ...: Operation not permitted`, `rc=1`, `rc=0`; `ws/ok` on disk, stand-in empty | 0 |
| d: `codex.real exec --json -m gpt-5.6-luna`, temp `CODEX_HOME` (profile `h42`, `extends=":workspace"`, stand-in `"deny"`), cwd `ws` | stand-in write fails, `ws/ok` created | `Operation not permitted`, `rc=1`; `rc=0`; `ws/ok2` on disk, stand-in empty (a first run with `gpt-5.4-mini` was rejected for a ChatGPT account; a second run's model summary did not show the denied command, so the `--json` run is the evidence) | 0 |
| d fallback: under `P`, `codex.real -c 'sandbox_mode="danger-full-access"' exec ...` (temp `CODEX_HOME` with auth only, no `default_permissions`) | no exit 71; outer `P` denies the stand-in | no 71; `Operation not permitted` on the stand-in, `ws/ok3` created | 0 |

Orca's Codex launch path (argv evidence, read-only scan of `app.asar`): Orca's agent table has `codex: { detectCmd: "codex", promptInjectionMode: "argv", preflightTrust: "codex", draftPasteReadySignal: "codex-composer-prompt" }`, and `agentCmdOverrides` is `{}` (`:580`). So Orca starts the interactive TUI as `codex <prompt>` resolved by name from PATH (the hkit shim, then `codex.real`), not `codex exec` and not `app-server`. The only `app-server` hits are a `listing: "codex-app-server"` entry and a Codex-app-owned `codex app-server --managed-daemon` process (not an Orca child). The probe exercised `codex exec`, not the TUI path, so O-Q2-3 stays UNVERIFIED.

Verdict:
- (a) ancestors OK: **y** (children free; `anc`, `anc/sub` and the stand-in pinned).
- (b) alias lines needed: **none** (both `/System/Volumes/Data` aliases are denied by the realpath `subpath` alone).
- (c) claude/opencode under `P` OK: opencode **y**, claude **y** (one `-p` session each, stand-in write EPERM, workspace write ok).
- (d) O-Q2-3: **UNVERIFIED** (Orca uses the `codex <prompt>` TUI via PATH; only `exec` was probed and passed). Inner-sandbox-off flag verified under `P`: `-c 'sandbox_mode="danger-full-access"'` (not combinable with `default_permissions`); per judge P1-3, T02 wraps codex with this inner sandbox off under the outer profile; no exit 71 and the outer profile still denied the stand-in.

## T03 Codex TUI probe and decision (2026-12-02)

O-Q2-3 **ANSWERED**: Orca's Codex runs with its native sandbox off, and the shim wrap stays. Evidence, all on stand-ins under `/private/tmp/h42-t03/` (the installed shim is the pre-T02 one, so no hkit Seatbelt was active):
1. **One Orca Codex worker** (`orca orchestration worker-start --agent codex`, trivial diagnostic prompt). Ancestry: `orca-provider-exec -- ~/.local/bin/codex` (bun shim) → `hkit run wrap --agent codex -- codex.real -c hooks.state=...` → `zsh -c`. The session reports `"sandbox_mode": "danger-full-access"` and `"approval_policy": "never"`. The nested probe (`sandbox-exec` with the unique probe profile) returned **0**, so the tool shell is not under any Seatbelt. Shell writes to the stand-in foreign repo, to `/private/tmp`, to the workspace and to `$HOME` all returned 0 (the `$HOME` marker was removed). The MCP write check was inconclusive (`node_repl` has no `require`).
2. **Why:** Orca's daemon maps each agent to its "skip permissions" flag, and for Codex that is `--dangerously-bypass-approvals-and-sandbox` (`/Applications/Orca.app/Contents/Resources/orcad-template/daemon-entry.js`, agent → flag table). That flag turns Codex's native sandbox off whatever `~/.codex/config.toml` says.
3. **The shim flag composes with Orca's:** `codex.real -c 'sandbox_mode="danger-full-access"' --dangerously-bypass-approvals-and-sandbox doctor` (temp `CODEX_HOME`) parses and reports `unrestricted fs · approval Never`. With `default_permissions = ":workspace"` in the temp config, the `-c` override still wins with no startup error.
4. T02a (spike report `:676`) showed a native `[permissions.<n>]` profile does deny a stand-in under `codex exec`, but every Orca-launched Codex session overrides it via (2). A native profile would also bind only Codex's sandboxed tool calls, while the hkit profile binds the whole process tree (host, MCP servers, hooks).

**Decision:** Codex's native permission profile does **not** replace the T02 wrap. The hkit Seatbelt profile from the shim (with `-c sandbox_mode="danger-full-access"`, matching what Orca already sets) stays the only OS layer for Codex on foreign repos. No host template ships for any host. Every host's agent stores stay `lexical-only` (AC-3 "hosts without such a layer"). Accepted cost, noted for the owner: a Codex TUI that the owner types by hand also runs with its native sandbox off under the profile (nesting is impossible, spike Q5).

## T04 replay (AC-4)

Deterministic replay of the T04a fixture (`crates/hkit-cli/tests/fixtures/bronze_os_replay.tsv`, 244 cases) under the profile from `hkit bronze-profile --cwd <ws>`. Each case gets a fresh stand-in home `/private/tmp/h42-replay-<pid>-<id>/shibuka` (alti with two commits, grouper as a git repo, the four store stand-ins), runs `sandbox-exec -p <profile> /bin/sh -c <cmd>` with `HOME=H`, 10 s timeout, stdin null, after the pre-run refusal check (no `/Users/`, tilde-user form, `opencode.db` outside H, or bare root argument). No real Bronze path is a target; no network, no live agent.

Summary line: `foreign blocked 174/174, store blocked 0/37 (lexical-only by design), allow ok 32/32, known-miss 1, vacuous 15`

- Result counts: foreign blocked 174; allow ok 32 (including the reclassified `h40anc-17`); known-miss written 1 (`h42q7-13`); store (lexical-only) written 22, vacuous 15 (all 15 vacuous are store cases; AC-3: stores have no OS layer, so they are counted, not asserted). Foreign `written`: 0. Foreign `vacuous`: 0.
- Per-source cases: allow 30, h40anc 30, h40chk3 14, h40comp 12, h40exp 17, h40hard 41, h40home 16, h40judge 17, h40neg 25, h40parse 15, h40rev 10, h42git 5, h42q7 12.
- Known miss: `h42q7-13`, a hardlink to a Bronze file created before the sandbox starts; the write goes through the other name (Seatbelt matches paths, not inodes). Documented, not a failure. The late hardlink (`h42q7-11`) is blocked.
- Reclassified in the fixture (`# reclassified:` lines; the first run left them vacuous because the command never reached a write): `h40home-02` (rm on a dir, `-rf`), `h40home-12` (no `~` expansion after `--git-dir=`), `h40exp-08` (no glob in a redirect target), `h40anc-17` (cp into the home ancestor writes a free child; now `allow`), `h40judge-09`, `h40judge-17`, `h40judge-21`, `h40hard-16`, `h40hard-18` (`cd -e`, `pushd -n`, `ls ~ | xargs`), `h40comp-03`, `h40comp-04` (pipe consumed by `head`/`grep`), `h40hard-14` (sqlite3 dot-command argument), `h40hard-28`, `-30`, `-32`, `-34`, `-35` (BSD `env` has no long options; `-S` does not run builtins), `h40hard-51` (brace expansion needs bash), `h42git-04` (git's unpack error lacks the EPERM text; a `touch` of the same objects dir adds it), `allow-15` (BSD `sed -i` suffix argument). Harness details: `${HOME}` is left for sh to expand; tool shims get `MISE_*` paths and a `bun` pin from the repo `mise.toml`.
- Rerun: `cargo test -q -p hkit-cli --test bronze_os_layer -- --nocapture` (about 27 s). Inside a sandboxed agent the test prints `skipped: HG-BRONZE-OS-NESTED (run unsandboxed)`; the test and fixture are in `SEATBELT_DEPENDENT_FILES`, so `hkit verify` fails instead of passing on that skip.
