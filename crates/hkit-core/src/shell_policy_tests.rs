//! SPEC-H08 T01: closed allowlists for recovery, agent memory and verify-then-commit.

use crate::hooks::{evaluate_pre_tool_use, evaluate_pre_tool_use_with_override};
use crate::shell_policy::{
    is_agent_memory_path, is_sleep_polling_loop, is_verify_then_commit, recovery_allowed,
    split_shell_segments, strip_inert_heredoc,
};
use crate::{Decision, PreToolInput};

fn bash(cmd: &str) -> PreToolInput {
    PreToolInput {
        tool_name: "Bash".into(),
        command: Some(cmd.into()),
        target_path: None,
        target_paths: Vec::new(),
        protected_paths: Vec::new(),
        host: None,
    }
}

fn file(tool: &str, path: &str, command: Option<&str>) -> PreToolInput {
    PreToolInput {
        tool_name: tool.into(),
        command: command.map(str::to_string),
        target_path: Some(path.into()),
        target_paths: Vec::new(),
        protected_paths: Vec::new(),
        host: None,
    }
}

fn bronze_shell(cmd: &str) -> PreToolInput {
    PreToolInput {
        tool_name: "Bash".into(),
        command: Some(cmd.into()),
        target_path: None,
        target_paths: Vec::new(),
        protected_paths: vec!["data/".into()],
        host: None,
    }
}

#[test]
fn recovery_allowed_read_only_tools_without_command() {
    // SPEC-H08:AC-1
    for tool in ["Read", "grep", "Glob", "view_file"] {
        assert!(recovery_allowed(tool, None), "expected allow: {tool}");
    }
    for tool in ["Bash", "Write", "Edit"] {
        assert!(!recovery_allowed(tool, None), "expected deny: {tool}");
    }
}

#[test]
fn recovery_allowed_git_allowlist() {
    // SPEC-H08:AC-1
    for cmd in [
        "git status",
        "git diff",
        "git log",
        "git show",
        "git rev-parse",
        "git ls-files",
        "git status --porcelain",
        "git log -n 3",
        "git diff HEAD",
        "git branch --show-current",
    ] {
        assert!(recovery_allowed("Bash", Some(cmd)), "expected allow: {cmd}");
    }
    for cmd in [
        "git",
        "git branch",
        "git branch --show-current --foo",
        "git diff --output=x",
        "git diff --output x",
        "git -c core.pager=x log",
        "git log -ccore.pager=x",
        "git log --config-env=x",
        "git log --ext-diff",
        "git log --exec-path=x",
        "git log --git-dir=x",
        "git log --work-tree=x",
        "git log -C /x",
        "git status -c",
        "git status -C",
        "git status && rm -rf x",
        "git status | cat",
        "git status ; rm x",
        "git status &",
        "git status > /tmp/x",
        "git status < /tmp/x",
        "git status $(rm x)",
        "git status `rm x`",
        "git status\nrm x",
        "git status\rid",
        "git status (x)",
        "git status {x}",
        "FOO=1 git status",
        "env git status",
    ] {
        assert!(
            !recovery_allowed("Bash", Some(cmd)),
            "expected deny: {cmd:?}"
        );
    }
}

#[test]
fn recovery_allowed_cargo_allowlist() {
    // SPEC-H08:AC-1
    for cmd in [
        "cargo check",
        "cargo build",
        "cargo test",
        "cargo test -- --ignored",
        "cargo fmt --check",
        "cargo fmt --all -- --check",
        "cargo clippy",
    ] {
        assert!(recovery_allowed("Bash", Some(cmd)), "expected allow: {cmd}");
    }
    for cmd in [
        "cargo",
        "cargo fmt",
        "cargo fmt --all",
        "cargo clippy --fix",
        "cargo clippy --allow-dirty",
        "cargo run -p hkit-cli",
        "cargo clean",
        "cargo build --config build.rustc-wrapper=/tmp/evil",
        "cargo build --config=build.rustc-wrapper=/tmp/evil",
        "cargo --config build.rustc-wrapper=/tmp/evil build",
        "cargo check -Z unstable-options",
        "cargo check -Zunstable-options",
        "cargo test -Zhelp",
        "cargo build --manifest-path /tmp/evil/Cargo.toml",
        "cargo test --manifest-path=/tmp/evil/Cargo.toml",
        "cargo --manifest-path /tmp/evil/Cargo.toml test",
    ] {
        assert!(!recovery_allowed("Bash", Some(cmd)), "expected deny: {cmd}");
    }
}

#[test]
fn recovery_allowed_hkit_allowlist_and_bare_head() {
    // SPEC-H08:AC-1
    for cmd in [
        "hkit doctor",
        "hkit doctor --repo .",
        "hkit doctor --repo /tmp/x",
    ] {
        assert!(recovery_allowed("Bash", Some(cmd)), "expected allow: {cmd}");
    }
    for cmd in [
        "/tmp/fake/hkit doctor",
        "./hkit doctor",
        "hkit",
        "hkit verify",
        "hkit doctor --repo",
        "hkit doctor --repo=.",
        "hkit doctor --repos .",
        "hkit doctor --repo . --verbose",
        "hkit doctor && git status",
    ] {
        assert!(!recovery_allowed("Bash", Some(cmd)), "expected deny: {cmd}");
    }
}

#[test]
fn agent_memory_path_accepts_memory_docs() {
    // SPEC-H08:AC-3
    for path in [
        ".claude/projects/p/memory",
        ".claude/projects/p/memory/note.md",
        "/Users/u/.claude/projects/p/memory/note.md",
        "a/b/.claude/projects/proj/memory/deep/n.md",
    ] {
        assert!(is_agent_memory_path(path), "expected allow: {path}");
    }
}

#[test]
fn agent_memory_path_rejects_bypasses() {
    // SPEC-H08:AC-3
    for path in [
        ".claude/projects/p/memory/../t.jsonl",
        ".claude/projects/p/memory/../t.md",
        "../.claude/projects/p/memory/x.md",
        ".claude/projects/../p/memory/x.md",
        ".claude/projects/memory/x.md",
        ".claude/projects/subagents/x.md",
        ".claude/projects/p/memory/x.jsonl",
        ".claude/projects/p/s.jsonl",
        ".claude/projects/p/subagents/x.md",
        ".claude/projects//memory/x.md",
        ".claude/projects/./memory/x.md",
        ".claude/projects/p/memory2/x.md",
        ".claude/projects/p",
        ".claude/projects",
        ".claude/projects/memory/x/.claude/projects/p/memory/n.md",
        "",
    ] {
        assert!(!is_agent_memory_path(path), "expected deny: {path}");
    }
}

#[test]
fn verify_then_commit_accepts_only_the_closed_grammar() {
    // SPEC-H08:AC-5
    for cmd in [
        "hkit verify && git commit -m x",
        "hkit verify --diff && git commit -m x",
        "hkit verify --ratchet && git commit -m x",
        "hkit verify --layer all && git commit -m x",
        "hkit verify --diff --ratchet --layer all && git commit -q -m x",
        "hkit verify && git commit --quiet",
        "hkit verify && git commit --message hello",
        "hkit verify && git commit --message=hello",
        "hkit verify && git commit -m hello -m world",
        "hkit verify && git commit -F msg.txt",
        "hkit verify && git commit --file msg.txt",
        "hkit verify && git commit --file=msg.txt",
    ] {
        assert!(is_verify_then_commit(cmd), "expected allow: {cmd}");
    }
}

#[test]
fn verify_then_commit_rejects_bypasses() {
    // SPEC-H08:AC-5
    for cmd in [
        "/tmp/fake/hkit verify --diff && git commit -m x",
        "./hkit verify && git commit -m x",
        "hkit verify --help && git commit -m x",
        "hkit verify --repo /tmp && git commit -m x",
        "hkit verify --layer=all && git commit -m x",
        "hkit verify --diff --diff && git commit -m x",
        "hkit verify && git -C /x commit -m y",
        "hkit verify && git commit --no-verify -m y",
        "hkit verify && git commit --git-dir=/x -m y",
        "hkit verify && git commit -n -m y",
        "hkit verify && git commit -a -m y",
        "hkit verify && git commit -mx",
        "hkit verify && git commit -m",
        "hkit verify && git commit --message=",
        "hkit verify && git commit --file=",
        "hkit verify && git commit pathspec.rs",
        "hkit verify && git status",
        "hkit verify",
        "git status && rm -rf x",
        "FOO=1 hkit verify && git commit -m x",
        "env hkit verify && git commit -m x",
        "hkit verify || git commit -m x",
        "hkit verify ; git commit -m x",
        "hkit verify | git commit -m x",
        "hkit verify & git commit -m x",
        "hkit verify && git commit -m x && echo x",
        "hkit verify && git commit -m x | cat",
        "hkit verify --diff && git commit -m x > /tmp/x",
        "hkit verify $(id) && git commit -m x",
        "hkit verify `id` && git commit -m x",
        "hkit verify\n&& git commit -m x",
        "hkit (verify) && git commit -m x",
        "hkit verify && git commit -m 'x' --no-verify",
    ] {
        assert!(!is_verify_then_commit(cmd), "expected deny: {cmd:?}");
    }
}

#[test]
fn staged_verify_then_commit_accepts_leading_add_forms() {
    // SPEC-H09:AC-3
    for cmd in [
        "git add a.rs && hkit verify --diff && git commit -m x",
        "git add -A && hkit verify && git commit -m x",
        "git add --all && hkit verify --diff --ratchet --layer all && git commit -q -m x",
        "git add -u && hkit verify && git commit -m x",
        "git add --update src/a.rs && hkit verify && git commit -m x",
        "git add -- -weird.rs && hkit verify && git commit -m x",
        "git add a.rs b.rs && hkit verify && git commit -F msg.txt",
    ] {
        assert!(is_verify_then_commit(cmd), "expected allow: {cmd}");
    }
}

#[test]
fn staged_verify_then_commit_rejects_add_bypasses() {
    // SPEC-H09:AC-3
    for cmd in [
        "git add a.rs && git commit -m x",
        "git add && hkit verify && git commit -m x",
        "git add -- && hkit verify && git commit -m x",
        "git add -f a.rs && hkit verify && git commit -m x",
        "git add --force a.rs && hkit verify && git commit -m x",
        "git add -Au && hkit verify && git commit -m x",
        "git add -fA && hkit verify && git commit -m x",
        "git add -p && hkit verify && git commit -m x",
        "git add --chmod=+x a.rs && hkit verify && git commit -m x",
        "git add -N a.rs && hkit verify && git commit -m x",
        "/usr/bin/git add a.rs && hkit verify && git commit -m x",
        "FOO=1 git add a.rs && hkit verify && git commit -m x",
        "git -C /x add a.rs && hkit verify && git commit -m x",
        "git add a.rs && hkit verify && git commit -m x && echo y",
        "git add a.rs & hkit verify && git commit -m x",
        "git add a.rs; hkit verify && git commit -m x",
        "hkit verify && git add a.rs && git commit -m x",
        "git add a.rs && hkit verify --help && git commit -m x",
        "git add a.rs && hkit verify && git commit --no-verify -m x",
    ] {
        assert!(!is_verify_then_commit(cmd), "expected deny: {cmd:?}");
    }
}

#[test]
fn evaluate_pre_tool_use_memory_carve_out() {
    // SPEC-H08:AC-3
    let note = evaluate_pre_tool_use(&file(
        "Write",
        "/Users/u/.claude/projects/p/memory/note.md",
        None,
    ));
    assert_eq!(note.decision, Decision::Allow);
    assert_eq!(note.rule_id, "HG-PRE-OK");

    let transcript =
        evaluate_pre_tool_use(&file("Write", "/Users/u/.claude/projects/p/s.jsonl", None));
    assert_eq!(transcript.rule_id, "HG-BRONZE-READONLY");

    let with_command = evaluate_pre_tool_use(&file(
        "Write",
        "/Users/u/.claude/projects/p/memory/note.md",
        Some("echo hi"),
    ));
    assert_eq!(with_command.rule_id, "HG-BRONZE-READONLY");

    let shell = evaluate_pre_tool_use(&bash("echo x > /Users/u/.claude/projects/p/memory/n.md"));
    assert_eq!(shell.rule_id, "HG-BRONZE-READONLY");
}

#[test]
fn moved_items_are_reexported_from_shell_policy() {
    // SPEC-H09:AC-4
    assert!(crate::shell_policy::is_verify_then_commit(
        "hkit verify --diff && git commit -m x"
    ));
    assert!(crate::allowlist::is_verify_then_commit(
        "hkit verify --diff && git commit -m x"
    ));
    assert_eq!(
        crate::shell_policy::recovery_allowed("Bash", Some("git status")),
        crate::allowlist::recovery_allowed("Bash", Some("git status"))
    );
    assert_eq!(
        crate::shell_policy::is_agent_memory_path(".claude/projects/p/memory/n.md"),
        crate::allowlist::is_agent_memory_path(".claude/projects/p/memory/n.md")
    );
    assert!(crate::bronze::INLINE_INTERPRETERS.contains(&"python3"));
}

// SPEC-H11:AC-1
#[test]
fn inert_heredoc_shell_policy_allow() {
    let cases = [
        "git commit -F - <<'EOF'\nfix the data loader\nEOF",
        "cat > /tmp/msg <<'EOF'\nmentions /Users/shibuka/Projetos/alti here\nEOF",
        "git add a && hkit verify --diff && git commit -F - <<'EOF'\nfix data\nEOF",
        "cat <<-'EOF'\n\ttabbed data\n\tEOF",
        "gh pr create --body-file - <<\"EOF\"\ndata notes\nEOF",
        "tee /tmp/x <<\\EOF\ndata\nEOF",
        "cat <<'EOF'\ndata\nEOF\n",
        "cat <<'EOF'\r\ndata\r\nEOF\r",
    ];
    for cmd in cases {
        let d = evaluate_pre_tool_use(&bronze_shell(cmd));
        assert_eq!(
            d.decision,
            Decision::Allow,
            "expected allow: {cmd:?}: {}",
            d.reason
        );
    }
}

// SPEC-H11:AC-1
#[test]
fn strip_inert_heredoc_shell_policy_unit() {
    let inert = "git commit -F - <<'EOF'\nfix the data loader\nEOF";
    assert_eq!(strip_inert_heredoc(inert), "git commit -F - <<'EOF'");
    let not_inert = "bash <<'EOF'\nrm -rf data\nEOF";
    assert_eq!(strip_inert_heredoc(not_inert), not_inert);
}

// SPEC-H11:AC-1
#[test]
fn inert_heredoc_shell_policy_deny() {
    let cases = [
        "bash <<'EOF'\nrm -rf data\nEOF",
        "cat <<EOF\n$(rm -rf data)\nEOF",
        "xargs rm <<'EOF'\ndata\nEOF",
        "cat > data/x <<'EOF'\nhi\nEOF",
        "cat <<'EOF' \\\n> /Users/shibuka/Projetos/alti/x\nhi\nEOF",
        "cat <<'EOF' \\\n| bash\nrm -rf /Users/shibuka/Projetos/alti\nEOF",
        "cat <<'EOF'; eval \"\nrm -rf /Users/shibuka/Projetos/alti\nEOF\n\"",
        "{\ncat <<'EOF'\nrm -rf /Users/shibuka/Projetos/alti\nEOF\n} | bash",
        "$(\ncat <<'EOF'\nrm -rf /Users/shibuka/Projetos/alti\nEOF\n)",
        "cat # <<'EOF'\nrm -rf /Users/shibuka/Projetos/alti\nEOF",
        "cat <<EOF\nEOF \ncat <<'X'\nEOF\nrm -rf /Users/shibuka/Projetos/alti\nX",
        "cat '<<' ; bash <<'EOF'\nrm -rf /Users/shibuka/Projetos/alti\nEOF",
        "bash <<'EOF'bar\nEOF\ncat <<'X'\nEOFbar\nrm -rf /Users/shibuka/Projetos/alti\nX",
        "cat & bash <<'EOF'\nrm -rf /Users/shibuka/Projetos/alti\nEOF",
        "cat $'\\'' ; bash -s \\' <<'EOF'\nrm -rf /Users/shibuka/Projetos/alti\nEOF",
        "cat <<'EOF'\nEOF\nrm -rf data\nEOF",
        "cat <<'EOF'\ndata",
        "cat <<'EOF' > /tmp/x\ndata\nEOF",
        "git -C r commit -F - <<'EOF'\ndata\nEOF",
        "cat <<'EOF' \"$X\"\ndata\nEOF",
    ];
    for cmd in cases {
        let d = evaluate_pre_tool_use(&bronze_shell(cmd));
        assert_eq!(
            d.rule_id, "HG-BRONZE-READONLY",
            "expected deny: {cmd:?}: {}",
            d.reason
        );
    }
}

// SPEC-H15:AC-2
#[test]
fn worktree_removal_paths_table() {
    let cases: &[(&str, &[&str])] = &[
        (
            "orca worktree rm --worktree path:/tmp/child",
            &["/tmp/child"],
        ),
        (
            "orca worktree rm --worktree=path:/tmp/child",
            &["/tmp/child"],
        ),
        (
            "/usr/local/bin/orca worktree rm --worktree path:/tmp/child",
            &["/tmp/child"],
        ),
        ("orca worktree rm --worktree name:child", &[]),
        ("orca worktree rm --worktree id:child", &[]),
        ("git worktree remove -f /tmp/child", &["/tmp/child"]),
        ("git worktree remove --force /tmp/child", &["/tmp/child"]),
        ("orca worktree rm --worktree 'path:/tmp/a b'", &["/tmp/a b"]),
        ("git worktree remove -- /tmp/child", &["/tmp/child"]),
        ("git -C /repo worktree remove child", &["/repo/child"]),
        ("git worktree remove /abs/child", &["/abs/child"]),
        (
            "orca worktree rm --worktree path:/a && orca worktree rm --worktree path:/b",
            &["/a", "/b"],
        ),
        ("orca worktree list", &[]),
        ("git worktree add /tmp/child", &[]),
    ];
    for (cmd, want) in cases {
        let got = crate::shell_policy::worktree_removal_paths(cmd);
        let want: Vec<String> = want.iter().map(|s| s.to_string()).collect();
        assert_eq!(got, want, "{cmd}");
    }
}

fn bash_in(cmd: &str, protected: &str) -> PreToolInput {
    PreToolInput {
        protected_paths: vec![protected.into()],
        ..bash(cmd)
    }
}

// SPEC-H17:AC-2
#[test]
fn worktree_removal_requires_a_literal_path() {
    for cmd in [
        "orca worktree rm --worktree name:c",
        "orca worktree rm",
        "orca worktree rm --worktree path:/x/child?",
        "orca worktree rm --worktree path:/x/[ab]",
        "orca worktree rm --worktree path:$WT/c",
        "orca worktree rm --worktree path:/x/$(echo c)",
        "orca worktree rm --worktree path:/x/`c`",
        "orca worktree rm --worktree path:/x/*",
        "for n in a b; do orca worktree rm --worktree path:/x/$n; done",
        "git worktree remove /x/$n",
    ] {
        let d = evaluate_pre_tool_use(&bash(cmd));
        assert_eq!(
            d.decision,
            Decision::Deny,
            "expected deny: {cmd} ({}: {})",
            d.rule_id,
            d.reason
        );
        assert_eq!(d.rule_id, "HG-WORKTREE-RM-LITERAL", "rule for: {cmd}");
    }
    for cmd in [
        "orca worktree rm --worktree path:/x/child",
        "orca worktree rm --help",
        "git worktree remove -f /x/child",
        "orca worktree list",
    ] {
        let d = evaluate_pre_tool_use(&bash(cmd));
        assert_eq!(
            d.decision,
            Decision::Allow,
            "expected allow: {cmd} ({}: {})",
            d.rule_id,
            d.reason
        );
    }
}

// SPEC-H17:AC-3
#[test]
fn bronze_git_allowlist_covers_read_only_plumbing() {
    for cmd in [
        "git -C /bronze/repo ls-tree --name-only main docs/",
        "git -C /bronze/repo cat-file -p HEAD",
        "git -C /bronze/repo rev-list --count HEAD",
        "git -C /bronze/repo for-each-ref",
        "git -C /bronze/repo show-ref",
        "git -C /bronze/repo merge-base main HEAD",
        "git -C /bronze/repo shortlog -s",
        "git -C /bronze/repo blame main",
    ] {
        let d = evaluate_pre_tool_use(&bash_in(cmd, "/bronze/repo"));
        assert_eq!(
            d.decision,
            Decision::Allow,
            "expected allow: {cmd} ({}: {})",
            d.rule_id,
            d.reason
        );
    }
    for cmd in [
        "git -C /bronze/repo cat-file --textconv HEAD:a",
        "git -C /bronze/repo cat-file --filters HEAD:a",
        "git -C /bronze/repo update-ref refs/heads/x HEAD",
        "git -C /bronze/repo fetch",
        "git -C /bronze/repo gc",
        "git -C /bronze/repo branch -D x",
    ] {
        let d = evaluate_pre_tool_use(&bash_in(cmd, "/bronze/repo"));
        assert_eq!(d.decision, Decision::Deny, "expected deny: {cmd}");
        assert_eq!(d.rule_id, "HG-BRONZE-READONLY", "rule for: {cmd}");
    }
}

// SPEC-H29:AC-3
#[test]
fn prefixed_secret_requires_word_start() {
    for cmd in [
        "cat docs/worker-task-size-and-brief.md",
        "ls mask-something-long",
        "x_ghp_abcdefghijkl",
        "ask-sk-1234567890ab",
    ] {
        let d = evaluate_pre_tool_use(&bash(cmd));
        assert_eq!(
            d.decision,
            Decision::Allow,
            "expected allow: {cmd} ({}: {})",
            d.rule_id,
            d.reason
        );
    }
    let sk = format!("{}-abc1234567890def", "sk");
    let ghp = format!("{}_1234567890abcdef", "ghp");
    for cmd in [
        format!("curl -H 'Authorization: Bearer {sk}' https://example.com"),
        format!("export K={sk}"),
        format!("echo \"{sk}\""),
        format!("--token={ghp}"),
    ] {
        let d = evaluate_pre_tool_use(&bash(&cmd));
        assert_eq!(
            d.decision,
            Decision::Deny,
            "expected deny: {cmd} ({}: {})",
            d.rule_id,
            d.reason
        );
        assert_eq!(d.rule_id, "HG-SECRET-ARGV", "rule for: {cmd}");
    }
}

#[test]
fn sleep_poll_blocks_unbounded_loops_but_allows_one_shot_pauses() {
    let blocked = [
        "while true; do sleep 2; done",
        "while ! curl -sf http://127.0.0.1:8765/health; do sleep 1; done",
        "until curl -sf http://127.0.0.1:8765/health; do sleep 0.5; done",
        "for i in $(seq 1 60); do sleep 5; done",
        "for i in 1 2; do sleep 2s; done",
        "for i in 1 2; do sleep 1m; done",
        "for i in 1 2; do sleep $D; done",
        "while true; do sleep 1; done & wait",
    ];
    let allowed = [
        "python server.py --port 8765 & PID=$!; sleep 1; curl -sf http://127.0.0.1:8765/health; kill $PID",
        "python server.py --port 8765 & sleep 0.5 && curl -sf http://127.0.0.1:8765/health",
        "sleep 1; curl -sf http://127.0.0.1:8765/health",
        "sleep 30",
        "for i in 1 2 3; do curl -sf http://127.0.0.1:8765/health && break; sleep 1; done",
        "for i in 1 2 3; do python main.py; done; sleep 1",
        "watch -n 2 curl -sf http://127.0.0.1:8765/health",
    ];
    for cmd in blocked {
        assert!(
            is_sleep_polling_loop(&split_shell_segments(cmd)),
            "must block: {cmd}"
        );
    }
    for cmd in allowed {
        assert!(
            !is_sleep_polling_loop(&split_shell_segments(cmd)),
            "must allow: {cmd}"
        );
    }
}

/// SPEC-H65:AC-1 — terminal control is denied; help and read-only subcommands stay allowed.
// SPEC-H67:AC-4 — shimmed agent shell running orca terminal control is denied.
#[test]
// SPEC-H67:AC-4
fn orca_terminal_escape_denies_control_and_allows_read_only() {
    let denied = [
        "orca terminal create --command \"rm -rf /\"",
        "orca terminal send --text x",
        "orca terminal split",
        "/usr/local/bin/orca terminal create -c id",
        "cd /tmp && orca terminal run -c id",
        "env FOO=bar orca terminal create -c id",
    ];
    for cmd in denied {
        let decision = evaluate_pre_tool_use(&bash(cmd));
        assert_eq!(decision.decision, Decision::Deny, "{cmd}");
        assert_eq!(decision.rule_id, "HG-ORCA-TERMINAL-ESCAPE", "{cmd}");
    }
    let allowed = [
        "orca terminal list",
        "orca terminal --help",
        "orca terminal read --id x",
        "orca terminal show",
        "orca terminal status",
        "echo 'orca terminal create'",
    ];
    for cmd in allowed {
        assert_eq!(
            evaluate_pre_tool_use(&bash(cmd)).decision,
            Decision::Allow,
            "{cmd}"
        );
    }
    let modes = crate::features::FeatureModes::default();
    assert_eq!(
        evaluate_pre_tool_use_with_override(&bash("orca terminal create"), &modes, true)
            .0
            .decision,
        Decision::Allow,
        "owner override allows terminal control"
    );
}
