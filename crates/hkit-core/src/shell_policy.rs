//! Shell/guard policies for PreToolUse: segmentation, tokenization, protected
//! Bronze paths, inline interpreters, git bypass detection, and sleep polling.

use crate::{HookDecision, DEFAULT_PROTECTED_PATHS};

/// Interpreter/runner command heads that can execute arbitrary inline code and
/// must never be allowed to touch a protected Bronze path via an inline script.
pub const INLINE_INTERPRETERS: &[&str] = &[
    "python", "python3", "node", "bash", "sh", "zsh", "ruby", "perl", "uv", "deno", "bun", "pwsh",
];

pub(crate) fn collect_protected_paths(extra: &[String]) -> Vec<String> {
    let mut paths: Vec<String> = DEFAULT_PROTECTED_PATHS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    for p in extra {
        if !p.is_empty() && !paths.iter().any(|existing| existing == p) {
            paths.push(p.clone());
        }
    }
    paths
}

pub(crate) fn path_hits_protected(candidate: &str, protected: &[String]) -> bool {
    let clean = candidate
        .trim()
        .trim_start_matches("./")
        .trim_end_matches('/');
    if clean.is_empty() {
        return false;
    }
    protected.iter().any(|prot| {
        let p = prot.trim().trim_start_matches("./").trim_end_matches('/');
        if p.is_empty() {
            return false;
        }
        if p.starts_with('/') {
            clean == p || clean.starts_with(&format!("{p}/"))
        } else {
            clean == p
                || clean.starts_with(&format!("{p}/"))
                || clean.ends_with(&format!("/{p}"))
                || clean.contains(&format!("/{p}/"))
        }
    })
}

fn segment_mentions_protected(raw_segment: &str, prot: &str) -> bool {
    let p = prot.trim().trim_start_matches("./").trim_end_matches('/');
    if p.is_empty() {
        return false;
    }
    let mut rest = raw_segment;
    while let Some(pos) = rest.find(p) {
        let before = rest[..pos].chars().last();
        let after = rest[pos + p.len()..].chars().next();
        let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        if p.starts_with('/')
            || (before.is_none_or(|c| !is_ident(c)) && after.is_none_or(|c| !is_ident(c)))
        {
            return true;
        }
        rest = &rest[pos + p.len()..];
    }
    false
}

pub fn split_shell_segments(cmd: &str) -> Vec<String> {
    split_shell_with(cmd, true)
}

/// Split shell command into top-level chains (`;`, `&&`, `||`, `\n`) while
/// keeping `|` pipelines intact inside each item.
pub fn split_shell_lists(cmd: &str) -> Vec<String> {
    split_shell_with(cmd, false)
}

fn split_shell_with(cmd: &str, split_pipes: bool) -> Vec<String> {
    let (mut segments, mut cur, mut chars) = (Vec::new(), String::new(), cmd.chars().peekable());
    let (mut in_single, mut in_double, mut escaped) = (false, false, false);
    while let Some(ch) = chars.next() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && !in_single {
            cur.push(ch);
            escaped = true;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            cur.push(ch);
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            cur.push(ch);
            continue;
        }
        if !in_single && !in_double {
            match ch {
                ';' | '\n' => {
                    push_segment(&mut segments, &mut cur);
                    continue;
                }
                '&' if chars.peek() == Some(&'&') => {
                    chars.next();
                    push_segment(&mut segments, &mut cur);
                    continue;
                }
                '|' => {
                    let is_or = chars.peek() == Some(&'|');
                    if is_or {
                        chars.next();
                        push_segment(&mut segments, &mut cur);
                        continue;
                    }
                    if split_pipes {
                        push_segment(&mut segments, &mut cur);
                        continue;
                    }
                }
                _ => {}
            }
        }
        cur.push(ch);
    }
    push_segment(&mut segments, &mut cur);
    segments
}

fn push_segment(segments: &mut Vec<String>, cur: &mut String) {
    let trimmed = cur
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .trim();
    if !trimmed.is_empty() {
        segments.push(trimmed.to_string());
    }
    cur.clear();
}

pub fn tokenize_shell(seg: &str) -> Vec<String> {
    let (mut tokens, mut cur) = (Vec::new(), String::new());
    let (mut in_single, mut in_double, mut escaped, mut had_token) = (false, false, false, false);
    for ch in seg.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            had_token = true;
            continue;
        }
        if ch == '\\' && !in_single {
            escaped = true;
            had_token = true;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            had_token = true;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            had_token = true;
            continue;
        }
        if !in_single && !in_double && ch.is_whitespace() {
            if had_token || !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
                had_token = false;
            }
            continue;
        }
        cur.push(ch);
        had_token = true;
    }
    if had_token || !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

pub fn find_command_head(tokens: &[String]) -> Option<(usize, &str)> {
    for (idx, tok) in tokens.iter().enumerate() {
        let t = tok.as_str();
        if matches!(
            t,
            "do" | "then" | "else" | "elif" | "if" | "!" | "{" | "env" | "command"
        ) {
            continue;
        }
        if is_env_assignment(t) {
            continue;
        }
        let base = t.rsplit('/').next().unwrap_or(t);
        return Some((idx, base));
    }
    None
}

fn is_env_assignment(tok: &str) -> bool {
    let Some((k, _)) = tok.split_once('=') else {
        return false;
    };
    !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub(crate) fn is_sleep_polling_loop(segments: &[String]) -> bool {
    let mut has_loop = false;
    let mut has_sleep = false;
    for seg in segments {
        let tokens = tokenize_shell(seg);
        if let Some(first) = tokens.first() {
            if matches!(first.as_str(), "while" | "until" | "for") {
                has_loop = true;
            }
        }
        if let Some((_, cmd_name)) = find_command_head(&tokens) {
            if cmd_name == "sleep" {
                has_sleep = true;
            }
        }
        if tokens.iter().any(|t| t == "while" || t == "until")
            && tokens.iter().any(|t| t == "sleep")
        {
            return true;
        }
    }
    has_loop && has_sleep
}

#[rustfmt::skip]
const GIT_2ARG_OPTS: &[&str] = &["--git-dir", "--work-tree", "--namespace", "--super-prefix", "--exec-path", "--config-env"];

#[rustfmt::skip]
fn hookspath(v: &str) -> bool { v.split('=').next().unwrap_or(v).trim().eq_ignore_ascii_case("core.hookspath") }

/// Walk git global options: `(repo_dir, hookspath_override, subcmd_idx)`.
fn scan_git_globals(a: &[String]) -> (Option<String>, bool, Option<usize>) {
    let (mut dir, mut hp, mut i) = (None, false, 0);
    while i < a.len() {
        let s = a[i].as_str();
        let val = |p: &str| {
            s.strip_prefix(p)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        };
        if s == "-C" {
            dir = a.get(i + 1).cloned();
            i += 2;
        } else if let Some(v) = val("-C")
            .or_else(|| val("--git-dir="))
            .or_else(|| val("--work-tree="))
        {
            dir = Some(v);
            i += 1;
        } else if s == "-c" {
            hp |= a.get(i + 1).is_some_and(|v| hookspath(v));
            i += 2;
        } else if let Some(v) = val("-c").or_else(|| val("--config-env=")) {
            hp |= hookspath(&v);
            i += 1;
        } else if GIT_2ARG_OPTS.contains(&s) {
            i += 2;
        } else if !s.starts_with('-') {
            return (dir, hp, Some(i));
        } else {
            i += 1;
        }
    }
    (dir, hp, None)
}

/// True when `cmd` runs a real `git commit` (not text inside `-m "git commit"`).
pub fn is_git_commit_command(cmd: &str) -> bool {
    split_shell_segments(cmd).into_iter().any(|seg| {
        let t = tokenize_shell(&seg);
        find_command_head(&t).is_some_and(|(i, n)| {
            let sub = scan_git_globals(&t[i + 1..]).2;
            n == "git" && sub.is_some_and(|j| t[i + 1 + j] == "commit")
        })
    })
}

/// Directory a `git commit` targets via `-C`/`--git-dir=`/`--work-tree=` or a
/// preceding `cd`, if that directory can be determined without shell expansion.
pub fn git_commit_target_dir(cmd: &str) -> Option<String> {
    let mut cd_dir: Option<String> = None;
    for seg in split_shell_segments(cmd) {
        let t = tokenize_shell(&seg);
        if let Some((i, n)) = find_command_head(&t) {
            if n == "git" {
                let args = &t[i + 1..];
                let (dir, _, sub) = scan_git_globals(args);
                if sub.is_some_and(|j| args[j] == "commit") {
                    return dir.or(cd_dir).map(|d| {
                        d.strip_suffix("/.git")
                            .filter(|p| !p.is_empty())
                            .unwrap_or(&d)
                            .to_string()
                    });
                }
            }
            if n == "cd" {
                cd_dir = t
                    .get(i + 1)
                    .filter(|d| !d.contains('$') && !d.starts_with('~'))
                    .cloned();
                continue;
            }
        }
        cd_dir = None;
    }
    None
}

/// True when `cmd` sends a successful `orca orchestration send --type worker_done`.
pub fn is_worker_done_success_command(cmd: &str) -> bool {
    split_shell_segments(cmd).into_iter().any(|seg| {
        let t = tokenize_shell(&seg);
        find_command_head(&t).is_some_and(|(i, n)| {
            let r = &t[i + 1..];
            let has = |s: &str| r.iter().any(|x| x == s);
            let pair = |f: &str, v: &str| {
                r.iter().enumerate().any(|(k, x)| {
                    x == &format!("{f}={v}") || (x == f && r.get(k + 1).is_some_and(|n| n == v))
                })
            };
            let orca = n == "orca" || n.ends_with("/orca");
            orca && has("orchestration")
                && has("send")
                && !pair("--outcome", "failed")
                && (r
                    .iter()
                    .any(|x| x.contains("worker_done") && x.contains("succeeded"))
                    || pair("--type", "worker_done") && pair("--outcome", "succeeded"))
        })
    })
}

pub(crate) fn check_git_segment(args: &[String], protected: &[String]) -> Option<HookDecision> {
    let (repo_dir, hookspath_config, subcmd_idx) = scan_git_globals(args);
    let idx = subcmd_idx?;
    let subcmd = args[idx].as_str();
    let rest = &args[idx + 1..];
    let d = |why: String| {
        Some(HookDecision::deny(
            "HG-NO-VERIFY-BYPASS",
            why,
            "Remove the bypass flag/override and pass the harness gates cleanly.".to_string(),
        ))
    };
    if hookspath_config && matches!(subcmd, "commit" | "push" | "merge") {
        return d("blocked 'git -c core.hooksPath=...' hook bypass".into());
    }
    if subcmd == "config" && rest.iter().any(|a| hookspath(a)) {
        let ro = [
            "--get",
            "--get-all",
            "--get-regexp",
            "--list",
            "-l",
            "--show-origin",
        ];
        if !rest.iter().any(|a| ro.contains(&a.as_str())) {
            return d("blocked mutating 'git config core.hooksPath'".into());
        }
    }
    if let Some(dir) = repo_dir {
        if path_hits_protected(&dir, protected) && !is_read_only_git_subcmd(subcmd, rest) {
            return Some(HookDecision::deny("HG-BRONZE-READONLY", format!("blocked mutating git subcommand '{subcmd}' on protected Bronze repo '{dir}'"), "Create a detached worktree outside Bronze (`git -C <bronze> worktree add --detach /tmp/...`).".to_string()));
        }
    }
    if matches!(subcmd, "commit" | "push" | "merge") {
        let mut skip = false;
        for arg in rest {
            if skip {
                skip = false;
                continue;
            }
            let a = arg.as_str();
            if a == "--" {
                break;
            }
            if subcmd == "commit"
                && matches!(
                    a,
                    "-m" | "-F" | "-C" | "-c" | "-t" | "-S" | "--message" | "--file"
                )
            {
                skip = true;
                continue;
            }
            if a == "--no-verify" {
                return d(format!(
                    "blocked 'git {subcmd} --no-verify' harness gate bypass"
                ));
            }
            if subcmd == "commit"
                && a.starts_with('-')
                && !a.starts_with("--")
                && short_cluster_has_n(&a[1..])
            {
                return d(format!(
                    "blocked 'git commit {a}' (--no-verify) harness gate bypass"
                ));
            }
        }
    }
    None
}

/// `-n` (`--no-verify`) inside a `git commit` short-flag cluster. Reading stops at options whose
/// attached text is a value (`-m"add thing"`, `-uno`, `-Fnotes.txt`), which may contain any letter.
fn short_cluster_has_n(cluster: &str) -> bool {
    for c in cluster.chars() {
        match c {
            'n' => return true,
            'm' | 'F' | 'C' | 'c' | 't' | 'S' | 'u' => return false,
            _ => {}
        }
    }
    false
}

fn is_read_only_git_subcmd(subcmd: &str, rest: &[String]) -> bool {
    if matches!(
        subcmd,
        "status"
            | "log"
            | "diff"
            | "show"
            | "branch"
            | "rev-parse"
            | "ls-files"
            | "grep"
            | "describe"
            | "tag"
    ) {
        return !(subcmd == "tag" && rest.iter().any(|a| a == "-d" || !a.starts_with('-')));
    }
    if subcmd == "worktree" {
        return matches!(
            rest.first().map(String::as_str),
            Some("list" | "add" | "remove" | "prune")
        );
    }
    false
}

pub(crate) fn check_protected_shell_mutation(
    cmd_name: &str,
    raw_segment: &str,
    tokens: &[String],
    protected: &[String],
) -> Option<HookDecision> {
    if INLINE_INTERPRETERS.contains(&cmd_name) {
        let raw_hit = protected
            .iter()
            .any(|p| segment_mentions_protected(raw_segment, p));
        let token_hit = tokens.iter().any(|t| path_hits_protected(t, protected));
        if raw_hit || token_hit {
            return Some(HookDecision::deny(
                "HG-BRONZE-READONLY",
                format!(
                    "blocked inline interpreter '{cmd_name}' referencing a protected Bronze path"
                ),
                "External Bronze sources are strictly READ-ONLY; operate only on isolated worktrees or .storage/.",
            ));
        }
    }
    let touches_protected = tokens.iter().any(|t| {
        let candidate = t
            .trim_start_matches('>')
            .trim_start_matches('<')
            .trim_matches(|c| c == '\'' || c == '"');
        !candidate.is_empty() && path_hits_protected(candidate, protected)
    });
    if !touches_protected {
        return None;
    }
    if cmd_name == "git" {
        return None;
    }
    let has_redirect_to_protected = tokens.windows(2).any(|w| {
        (w[0] == ">" || w[0] == ">>" || w[0] == ">|") && path_hits_protected(&w[1], protected)
    }) || tokens
        .iter()
        .any(|t| t.starts_with('>') && path_hits_protected(t.trim_start_matches('>'), protected));
    if has_redirect_to_protected {
        return Some(HookDecision::deny(
            "HG-BRONZE-READONLY",
            format!("blocked shell output redirection to protected Bronze path in '{cmd_name}'"),
            "External Bronze paths are strictly read-only; redirect outputs to .storage/ or /tmp/.",
        ));
    }
    let is_ro_cmd = match cmd_name {
        "ls" | "cat" | "head" | "tail" | "grep" | "rg" | "wc" | "stat" | "file" | "test" | "[" => {
            true
        }
        "sed" => !tokens.iter().any(|t| t == "-i" || t.starts_with("-i")),
        "find" => !tokens
            .iter()
            .any(|t| t == "-delete" || t == "-exec" || t == "-execdir"),
        "sqlite3" => tokens
            .iter()
            .any(|t| t == "-readonly" || t.contains("mode=ro")),
        _ => false,
    };
    if is_ro_cmd {
        None
    } else {
        Some(HookDecision::deny(
            "HG-BRONZE-READONLY",
            format!("blocked potentially mutating command '{cmd_name}' on protected Bronze path"),
            "External Bronze sources are strictly READ-ONLY; operate only on isolated worktrees or .storage/.",
        ))
    }
}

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

/// True only for `<anything>/.claude/projects/<project>/memory` and below.
pub fn is_agent_memory_path(path: &str) -> bool {
    if path.ends_with(".jsonl") {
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
    let project = parts.get(i + 2).copied().unwrap_or("");
    if project.is_empty() || matches!(project, "." | ".." | "memory" | "subagents") {
        return false;
    }
    parts.get(i + 3) == Some(&"memory")
}

/// True only for `hkit verify ... && git commit ...` with no other operator.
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
    if operators != 1 {
        return false;
    }
    let segments = split_shell_lists(cmd);
    if segments.len() != 2 {
        return false;
    }
    verify_segment_allowed(&tokenize_shell(&segments[0]))
        && commit_segment_allowed(&tokenize_shell(&segments[1]))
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
#[path = "shell_policy_tests.rs"]
mod policy_tests;

#[cfg(test)]
mod shell_policy_tests {
    use super::*;

    #[test]
    fn git_commit_target_dir_detects_explicit_and_cd_targets() {
        let cases = [
            ("git -C /a/b commit -m x", Some("/a/b")),
            ("cd /a/b && git commit -m x", Some("/a/b")),
            ("git --git-dir=/a/b/.git commit", Some("/a/b")),
            ("git commit -m x", None),
            ("cd $HOME && git commit", None),
            ("git -C /a/b status", None),
        ];
        for (cmd, want) in cases {
            assert_eq!(git_commit_target_dir(cmd).as_deref(), want, "{cmd}");
        }
    }
}
