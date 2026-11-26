//! SPEC-H08 T01: closed allowlists for recovery, agent memory and verify-then-commit.

use crate::hooks::evaluate_pre_tool_use;
use crate::shell_policy::{is_agent_memory_path, is_verify_then_commit, recovery_allowed};
use crate::{Decision, PreToolInput};

fn bash(cmd: &str) -> PreToolInput {
    PreToolInput {
        tool_name: "Bash".into(),
        command: Some(cmd.into()),
        target_path: None,
        protected_paths: Vec::new(),
    }
}

fn file(tool: &str, path: &str, command: Option<&str>) -> PreToolInput {
    PreToolInput {
        tool_name: tool.into(),
        command: command.map(str::to_string),
        target_path: Some(path.into()),
        protected_paths: Vec::new(),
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
