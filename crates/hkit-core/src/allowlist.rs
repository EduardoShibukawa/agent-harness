//! Closed SPEC-H08 allowlists for recovery, agent memory and verify-then-commit.

use crate::shell_policy::{split_shell_lists, split_shell_segments, tokenize_shell};

/// Closed allowlist used on a config error: allow recovery reads/builds only.
pub fn recovery_allowed(tool_name: &str, command: Option<&str>) -> bool {
    let Some(cmd) = command else {
        return crate::loop_guard::is_read_only_tool(tool_name);
    };
    if recovery_has_unsafe_operator(cmd) {
        return false;
    }
    let segments = split_shell_segments(cmd);
    if segments.len() != 1 {
        return false;
    }
    let tokens = tokenize_shell(&segments[0]);
    let Some(head) = tokens.first() else {
        return false;
    };
    if head.contains('/') {
        return false;
    }
    match head.as_str() {
        "git" => recovery_git_allowed(&tokens[1..]),
        "cargo" => recovery_cargo_allowed(&tokens[1..]),
        "hkit" => match &tokens[1..] {
            [sub] => sub == "doctor",
            [sub, flag, path] => sub == "doctor" && flag == "--repo" && !path.is_empty(),
            _ => false,
        },
        _ => false,
    }
}

fn recovery_has_unsafe_operator(cmd: &str) -> bool {
    cmd.contains(|c: char| {
        matches!(
            c,
            '|' | ';' | '&' | '>' | '<' | '`' | '\n' | '\r' | '(' | ')' | '{' | '}'
        )
    }) || cmd.contains("$(")
}

fn recovery_git_allowed(rest: &[String]) -> bool {
    let Some(sub) = rest.first() else {
        return false;
    };
    let args = &rest[1..];
    match sub.as_str() {
        "status" | "diff" | "log" | "show" | "rev-parse" | "ls-files" => !args.iter().any(|arg| {
            arg.starts_with("-c")
                || arg == "-C"
                || arg.starts_with("--config-env")
                || arg.starts_with("--output")
                || arg.starts_with("--ext-diff")
                || arg.starts_with("--exec-path")
                || arg.starts_with("--git-dir")
                || arg.starts_with("--work-tree")
        }),
        "branch" => args.len() == 1 && args[0] == "--show-current",
        _ => false,
    }
}

fn recovery_cargo_allowed(rest: &[String]) -> bool {
    if rest.iter().any(|arg| {
        arg == "--config"
            || arg.starts_with("--config=")
            || arg.starts_with("-Z")
            || arg == "--manifest-path"
            || arg.starts_with("--manifest-path=")
    }) {
        return false;
    }
    let Some(sub) = rest.first() else {
        return false;
    };
    let args = &rest[1..];
    match sub.as_str() {
        "check" | "build" | "test" => true,
        "fmt" => args.iter().any(|arg| arg == "--check"),
        "clippy" => !args
            .iter()
            .any(|arg| arg.starts_with("--fix") || arg.starts_with("--allow-dirty")),
        _ => false,
    }
}

/// True when the segments before a Bronze-looking anchor already sit inside
/// another protected root (e.g. `<alti>/.claude/projects/...`).
fn prefix_hits_protected(prefix: &[&str], protected: &[String]) -> bool {
    crate::bronze::path_hits_protected(&prefix.join("/"), protected)
}

/// True only for Antigravity's own `.gemini/antigravity-cli/brain/<uuid>/<name>.md`
/// or `.../<uuid>/scratch/<name>` artifacts. Splits without collapsing so `..`,
/// `.`, `//` and a trailing `/` fail closed; never matches ETL-read files.
/// The path must be absolute or `~/`-rooted (a relative path resolves against
/// an unknown cwd) and must not sit inside any root in `protected`.
pub fn is_agy_brain_artifact(path: &str, protected: &[String]) -> bool {
    if !(path.starts_with('/') || path.starts_with("~/")) {
        return false;
    }
    let parts: Vec<&str> = path.split('/').collect();
    let last = parts.len() - 1;
    if path.ends_with('/')
        || parts
            .iter()
            .enumerate()
            .any(|(i, p)| matches!(*p, "." | "..") || (p.is_empty() && (i != 0 || last == 0)))
    {
        return false;
    }
    let Some(i) = parts
        .windows(3)
        .position(|w| w == [".gemini", "antigravity-cli", "brain"])
    else {
        return false;
    };
    if prefix_hits_protected(&parts[..i], protected) {
        return false;
    }
    let (id, name) = match &parts[i + 3..] {
        [id, name] if name.to_ascii_lowercase().ends_with(".md") => (*id, *name),
        [id, "scratch", name] => (*id, *name),
        _ => return false,
    };
    let groups: Vec<&str> = id.split('-').collect();
    let uuid_shaped = groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, n)| g.len() == n && g.bytes().all(|b| b.is_ascii_hexdigit()));
    let name = name.to_ascii_lowercase();
    uuid_shaped
        && !name.is_empty()
        && !name.starts_with("conversation")
        && !name.starts_with("transcript")
        && ![".jsonl", ".pb", ".db", ".sqlite"]
            .iter()
            .any(|ext| name.ends_with(ext))
}

/// True only for `<anything>/.claude/projects/<project>/memory` and below.
pub fn is_agent_memory_path(path: &str) -> bool {
    is_agent_memory_path_in(path, &crate::bronze::collect_protected_paths(&[]))
}

/// Same as [`is_agent_memory_path`], also rejecting a memory dir nested inside
/// any root in `protected` (default roots plus `harness.yaml` extras).
pub(crate) fn is_agent_memory_path_in(path: &str, protected: &[String]) -> bool {
    if path.to_ascii_lowercase().ends_with(".jsonl") {
        return false;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.contains(&"..") {
        return false;
    }
    let pair = parts.iter().enumerate().find_map(|(i, part)| {
        (*part == ".claude" && parts.get(i + 1) == Some(&"projects")).then_some(i)
    });
    let Some(i) = pair else {
        return false;
    };
    if prefix_hits_protected(&parts[..i], protected) {
        return false;
    }
    let project = parts.get(i + 2).copied().unwrap_or("");
    if project.is_empty() || matches!(project, "." | ".." | "memory" | "subagents") {
        return false;
    }
    parts.get(i + 3) == Some(&"memory")
}

/// True only for `hkit verify ... && git commit ...`, optionally prefixed by a
/// bare `git add ... &&`, with no other operator.
///
/// Nuance (M5, atlas routable): unlike atlas, which keys off the *last*
/// `&&`-separated step, hkit evaluates the whole command text here. A tail
/// such as `|| echo ...` (atlas exit-mark) is therefore never accepted.
pub fn is_verify_then_commit(cmd: &str) -> bool {
    if cmd.contains(|c: char| {
        matches!(
            c,
            '|' | ';' | '>' | '<' | '`' | '\n' | '\r' | '(' | ')' | '{' | '}'
        )
    }) || cmd.contains("$(")
    {
        return false;
    }
    let mut operators = 0;
    let mut chars = cmd.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '&' {
            continue;
        }
        if chars.peek() == Some(&'&') {
            chars.next();
            operators += 1;
        } else {
            return false;
        }
    }
    if !(1..=2).contains(&operators) {
        return false;
    }
    let segments = split_shell_lists(cmd);
    if segments.len() != operators + 1 {
        return false;
    }
    match &segments[..] {
        [verify, commit] if operators == 1 => {
            verify_segment_allowed(&tokenize_shell(verify))
                && commit_segment_allowed(&tokenize_shell(commit))
        }
        [add, verify, commit] if operators == 2 => {
            add_segment_allowed(&tokenize_shell(add))
                && verify_segment_allowed(&tokenize_shell(verify))
                && commit_segment_allowed(&tokenize_shell(commit))
        }
        _ => false,
    }
}

fn add_segment_allowed(tokens: &[String]) -> bool {
    if tokens.len() < 3 || tokens[0] != "git" || tokens[1] != "add" {
        return false;
    }
    let mut paths_only = false;
    let mut paths = 0;
    for token in &tokens[2..] {
        if paths_only {
            paths += 1;
        } else {
            match token.as_str() {
                "--" => paths_only = true,
                "-A" | "--all" | "-u" | "--update" => {}
                path if !path.starts_with('-') => {}
                _ => return false,
            }
        }
    }
    !paths_only || paths > 0
}

fn verify_segment_allowed(tokens: &[String]) -> bool {
    if tokens.len() < 2 || tokens[0] != "hkit" || tokens[1] != "verify" {
        return false;
    }
    let flags = &tokens[2..];
    let (mut i, mut seen) = (0, [false; 3]);
    while i < flags.len() {
        match flags[i].as_str() {
            "--diff" if !seen[0] => {
                seen[0] = true;
                i += 1;
            }
            "--ratchet" if !seen[1] => {
                seen[1] = true;
                i += 1;
            }
            "--layer" if !seen[2] && flags.get(i + 1).is_some_and(|v| v.as_str() == "all") => {
                seen[2] = true;
                i += 2;
            }
            _ => return false,
        }
    }
    true
}

fn commit_segment_allowed(tokens: &[String]) -> bool {
    if tokens.len() < 2 || tokens[0] != "git" || tokens[1] != "commit" {
        return false;
    }
    let args = &tokens[2..];
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-q" | "--quiet" => i += 1,
            "-m" | "--message" | "-F" | "--file" => {
                if args.get(i + 1).is_none_or(String::is_empty) {
                    return false;
                }
                i += 2;
            }
            arg if arg.starts_with("--message=") && arg.len() > "--message=".len() => i += 1,
            arg if arg.starts_with("--file=") && arg.len() > "--file=".len() => i += 1,
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::is_agy_brain_artifact;
    use crate::hook_payload::HostKind;
    use crate::{Decision, PreToolInput};

    const ID: &str = "0f1e2d3c-4b5a-6978-8a9b-0c1d2e3f4a5b";

    fn brain(root: &str) -> String {
        format!("{root}/.gemini/antigravity-cli/brain/{ID}/plan.md")
    }

    fn decide(host: HostKind, tool: &str, target: &str, extra: &[&str]) -> Decision {
        crate::evaluate_pre_tool_use(&PreToolInput {
            tool_name: tool.into(),
            command: None,
            target_path: Some(target.into()),
            target_paths: Vec::new(),
            protected_paths: extra.iter().map(|s| (*s).to_string()).collect(),
            host: Some(host),
        })
        .decision
    }

    /// The ETL reads only these two files (`connectors.py`); they must never be writable.
    #[test]
    fn agy_artifact_never_matches_etl_read_paths() {
        let base = "/home/u/.gemini/antigravity-cli/brain/0f1e2d3c-4b5a-6978-8a9b-0c1d2e3f4a5b";
        let none: &[String] = &[];
        assert!(is_agy_brain_artifact(&format!("{base}/plan.md"), none));
        for tail in [
            "transcript.jsonl",
            ".system_generated/logs/transcript.jsonl",
        ] {
            assert!(
                !is_agy_brain_artifact(&format!("{base}/{tail}"), none),
                "{tail}"
            );
        }
    }

    #[test]
    fn agy_artifact_requires_absolute_or_home_path() {
        let none: &[String] = &[];
        assert!(!is_agy_brain_artifact(
            &brain("").replacen('/', "", 1),
            none
        ));
        assert!(!is_agy_brain_artifact(&brain("sub"), none));
        assert!(is_agy_brain_artifact(&brain("~"), none));
    }

    #[test]
    fn extra_protected_root_blocks_nested_exemptions() {
        let nested_brain = brain("/w/data/x");
        let nested_memory = "/w/data/x/.claude/projects/p/memory/n.md";
        for extra in [&[][..], &["data/"][..]] {
            let want = if extra.is_empty() {
                Decision::Allow
            } else {
                Decision::Deny
            };
            assert_eq!(
                decide(HostKind::Agy, "write_file", &nested_brain, extra),
                want
            );
            assert_eq!(
                decide(HostKind::Claude, "Write", nested_memory, extra),
                want
            );
        }
    }
}
