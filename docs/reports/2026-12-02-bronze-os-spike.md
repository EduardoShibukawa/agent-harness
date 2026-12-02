# SPEC-H42 spike: OS-level read-only layer for Bronze (T01a, Seatbelt mechanics)

- Date: 2026-12-02
- `sw_vers`: `ProductName: macOS`, `ProductVersion: 27.2.1`, `BuildVersion: 26B131`
- `uname -a`: `Darwin Eduardos-MacBook-Pro.local 27.2.0 Darwin Kernel Version 27.2.0: Wed Oct 14 23:47:32 PDT 2026; root:xnu-13432.41.4~25/RELEASE_ARM64_T6031 arm64`
- `which sandbox-exec`: `/usr/bin/sandbox-exec`
- Repo HEAD when probed: `6bcdb8bfe1e2556596bb007a0828d07b1d9b35fd`
- Scope: this report answers AC-1 Q1, Q3, Q4 (Seatbelt half), Q5 (Seatbelt/`bronze_jail` half), Q6 and Q7. Q2, Q8 and the host halves of Q4 and Q5 are `TBD (T01b)`.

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

TBD (T01b)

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

Host half: TBD (T01b)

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

Host half (Claude Code, Codex, opencode serve): TBD (T01b)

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

TBD (T01b)

## Go/no-go

TBD (T01 sub-orchestrator)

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
