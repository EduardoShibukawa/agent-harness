//! Shell/guard policies for PreToolUse: segmentation, tokenization, git bypass
//! detection, and sleep polling.

use crate::HookDecision;
use std::path::Path;

pub use crate::allowlist::{is_agent_memory_path, is_verify_then_commit, recovery_allowed};
pub use crate::bronze::INLINE_INTERPRETERS;
pub(crate) use crate::bronze::{
    check_protected_shell_mutation, collect_protected_paths, path_hits_protected,
};

pub fn split_shell_segments(cmd: &str) -> Vec<String> {
    split_shell_with(cmd, true)
}

/// Split shell command into top-level chains (`;`, `&&`, `||`, `\n`) while
/// keeping `|` pipelines intact inside each item.
pub fn split_shell_lists(cmd: &str) -> Vec<String> {
    split_shell_with(cmd, false)
}

fn split_shell_with(cmd: &str, split_pipes: bool) -> Vec<String> {
    let (mut segments, mut cur) = (Vec::new(), String::new());
    let (mut in_single, mut in_double, mut escaped) = (false, false, false);
    let mut chars = cmd.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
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
        if !in_single && !in_double {
            // A `#` at a word start comments out the rest of its line, so what it
            // holds (`echo "` ... `rm -rf x`) never counts as one segment.
            if let Some(end) = crate::shell_scan::comment_end(cmd.as_bytes(), i, false) {
                push_segment(&mut segments, &mut cur);
                while chars.peek().is_some_and(|(j, _)| *j <= end) {
                    chars.next();
                }
                continue;
            }
            // `$'...'` is ANSI-C quoting: one word whose escapes never toggle a quote.
            if let Some((_, end)) = crate::shell_scan::ansi_c_span(cmd, i) {
                while chars.peek().is_some_and(|(j, _)| *j < end) {
                    chars.next();
                }
                cur.push_str(&cmd[i..end]);
                continue;
            }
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
            let next = chars.peek().map(|(_, c)| *c);
            match ch {
                ';' | '\n' => {
                    push_segment(&mut segments, &mut cur);
                    continue;
                }
                '&' if next == Some('&') => {
                    chars.next();
                    push_segment(&mut segments, &mut cur);
                    continue;
                }
                // `2>&1`/`<&` and a word-initial `&>`/`&>>` stay redirects; any other
                // single `&` runs the segment in the background (`1&>x` splits).
                '&' if amp_keeps_token(&cur, next) => {}
                '&' => {
                    push_segment(&mut segments, &mut cur);
                    continue;
                }
                '|' => {
                    if next == Some('|') {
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

fn amp_keeps_token(cur: &str, next: Option<char>) -> bool {
    let prev = cur.chars().next_back();
    matches!(prev, Some('>' | '<'))
        || (next == Some('>')
            && matches!(
                prev,
                None | Some(' ' | '\t' | '\n' | ';' | '|' | '(' | ')' | '{' | '}')
            ))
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
    let mut chars = seg.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if escaped {
            cur.push(ch);
            escaped = false;
            had_token = true;
            continue;
        }
        if ch == '\\' && !in_single {
            // Inside double quotes bash only escapes `"`, `\`, `$`, `` ` `` and newline.
            // Any other backslash is literal (`"\x2e"` reaches python as `..`), so keeping
            // it lets the lexical gate see the escape instead of the decoded text.
            if in_double
                && !chars
                    .peek()
                    .is_some_and(|&(_, n)| matches!(n, '"' | '\\' | '$' | '`' | '\n'))
            {
                cur.push('\\');
                had_token = true;
                continue;
            }
            escaped = true;
            had_token = true;
            continue;
        }
        // `$'...'` is ANSI-C quoting: one word whose escapes never toggle a quote.
        if !in_single && !in_double {
            if let Some((body, end)) = crate::shell_scan::ansi_c_span(seg, i) {
                cur.push('$');
                cur.push_str(&crate::shell_scan::ansi_c_word(body));
                while chars.peek().is_some_and(|(j, _)| *j < end) {
                    chars.next();
                }
                had_token = true;
                continue;
            }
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
    let mut idx = 0;
    while idx < tokens.len() {
        let t = tokens[idx].as_str();
        if matches!(
            t,
            "do" | "then"
                | "else"
                | "elif"
                | "if"
                | "!"
                | "{"
                | "command"
                | "builtin"
                | "exec"
                | "nohup"
                | "time"
        ) {
            // Skip the wrapper and its own options (`command -p cd`, `builtin cd`).
            idx += 1;
            while idx < tokens.len() {
                let option = tokens[idx].as_str();
                if option == "--" {
                    idx += 1;
                    break;
                }
                if option.starts_with('-') && option != "-" {
                    idx += 1;
                    continue;
                }
                break;
            }
            continue;
        }
        if t == "env" {
            let start = idx;
            let mut split_seen = false;
            idx += 1;
            while idx < tokens.len() {
                let option = tokens[idx].as_str();
                if option == "--" {
                    idx += 1;
                    break;
                }
                if !option.starts_with('-') || option == "-" {
                    break;
                }
                let attached = (option.starts_with("-S") && option.len() > 2)
                    || option.starts_with("--split-string=");
                split_seen |= attached || matches!(option, "-S" | "--split-string");
                let takes_value = attached
                    || matches!(
                        option,
                        "-u" | "--unset" | "-C" | "--chdir" | "-S" | "--split-string"
                    );
                idx += if takes_value { 2 } else { 1 };
            }
            // `env -S` holds the command in the script argument: keep `env` as the head
            // so the script is scanned, instead of resolving to one of its options.
            if split_seen {
                return Some((start, "env"));
            }
            continue;
        }
        if is_env_assignment(t) {
            idx += 1;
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

/// First line of a single inert heredoc command, or `cmd` unchanged. Keeping
/// only the operator line stops inert body text from being read as commands.
pub fn strip_inert_heredoc(cmd: &str) -> &str {
    let mut lines: Vec<&str> = cmd
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    let Some((closing, body)) = lines.split_last() else {
        return cmd;
    };
    if body.len() < 2 {
        return cmd;
    }
    let operator = body[0];
    let Some((word, tabs)) = scan_operator_line(operator) else {
        return cmd;
    };
    let matches = |line: &str| {
        let candidate = if tabs {
            line.trim_start_matches('\t')
        } else {
            line
        };
        candidate == word
    };
    if !matches(closing) || body[1..].iter().any(|line| matches(line)) {
        return cmd;
    }
    let segments = split_shell_segments(operator);
    let Some(last) = segments.last() else {
        return cmd;
    };
    let tokens = tokenize_shell(last);
    let Some((idx, head)) = find_command_head(&tokens) else {
        return cmd;
    };
    let next = tokens.get(idx + 1).map(String::as_str);
    let sink = matches!(head, "cat" | "tee")
        || head == "gh" && matches!(next, Some("pr" | "issue"))
        || head == "git" && next == Some("commit");
    if !sink {
        return cmd;
    }
    operator
}

/// Conditions 2 and 3: a clean operator line ending in a quoted delimiter.
/// Returns `(delimiter, <<- flag)`, with the delimiter borrowed from `line`.
pub(crate) fn scan_operator_line(line: &str) -> Option<(&str, bool)> {
    let b = line.as_bytes();
    let (mut in_single, mut in_double, mut escaped, mut heredoc) = (false, false, false, None);
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if escaped {
            escaped = false;
        } else if c == b'\\' && !in_single {
            escaped = true;
        } else if c == b'\'' && !in_double {
            in_single = !in_single;
        } else if c == b'"' && !in_single {
            in_double = !in_double;
        } else {
            if c == b'$' && !in_single {
                return None;
            }
            if !in_single && !in_double {
                if c == b'<' && b.get(i + 1) == Some(&b'<') {
                    if b.get(i + 2) == Some(&b'<') || heredoc.is_some() {
                        return None;
                    }
                    heredoc = Some(i + 2);
                    i += 2;
                    continue;
                }
                if matches!(c, b'|' | b'(' | b')' | b'{' | b'}' | b'`') {
                    return None;
                }
                if c == b'#' {
                    let comment =
                        i == 0 || b[i - 1].is_ascii_whitespace() || matches!(b[i - 1], b';' | b'&');
                    if comment {
                        return None;
                    }
                }
                if c == b'&' {
                    if b.get(i + 1) == Some(&b'&') {
                        i += 2;
                        continue;
                    }
                    if i == 0 || b[i - 1] != b'>' {
                        return None;
                    }
                }
            }
        }
        i += 1;
    }
    if in_single || in_double || escaped {
        return None;
    }
    let mut pos = heredoc?;
    let tabs = if b.get(pos) == Some(&b'-') {
        pos += 1;
        true
    } else {
        false
    };
    while b.get(pos).is_some_and(|c| *c == b' ' || *c == b'\t') {
        pos += 1;
    }
    let first = *b.get(pos)?;
    let (word, after) = if first == b'\'' || first == b'"' {
        let len = line[pos + 1..].find(first as char)?;
        (&line[pos + 1..pos + 1 + len], pos + len + 2)
    } else if first == b'\\' {
        pos += 1;
        let start = pos;
        while b
            .get(pos)
            .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(*c, b'_' | b'.' | b'-'))
        {
            pos += 1;
        }
        (&line[start..pos], pos)
    } else {
        return None;
    };
    let word_ok = !word.is_empty()
        && word
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'));
    let tail = b.get(after..).unwrap_or_default();
    if !word_ok || tail.iter().any(|c| *c != b' ' && *c != b'\t') {
        return None;
    }
    Some((word, tabs))
}

/// A `sleep` in a `while`/`until` body is an unbounded poll; in a bounded `for`
/// retry only a >= 2s watch blocks. A bare `sleep` outside loop bodies never blocks.
pub(crate) fn is_sleep_polling_loop(segments: &[String]) -> bool {
    use crate::shell_scan::FOR_WATCH_SLEEP_SECS;
    let mut loops: Vec<bool> = Vec::new(); // true = while/until (unbounded), false = for
    for seg in segments {
        let tokens = tokenize_shell(seg);
        if tokens
            .first()
            .is_some_and(|f| matches!(f.as_str(), "done" | "}"))
        {
            loops.pop();
            continue;
        }
        let Some((head, cmd)) = find_command_head(&tokens) else {
            continue;
        };
        if matches!(cmd, "while" | "until" | "for") {
            if cmd != "for" && tokens.iter().any(|t| t == "sleep") {
                return true;
            }
            loops.push(cmd != "for");
            continue;
        }
        if cmd == "sleep" && !loops.is_empty() {
            let secs = crate::shell_scan::sleep_arg_secs(&tokens, head);
            if loops.contains(&true) || secs.is_none_or(|s| s >= FOR_WATCH_SLEEP_SECS) {
                return true;
            }
        }
    }
    false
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

/// Worktree paths removed by `orca worktree rm --worktree path:<p>` or
/// `git [globals] worktree remove <p>`, one entry per matching shell segment.
pub fn worktree_removal_paths(cmd: &str) -> Vec<String> {
    split_shell_segments(cmd)
        .iter()
        .filter_map(|seg| {
            let tokens = tokenize_shell(seg);
            let (idx, head) = find_command_head(&tokens)?;
            let args = &tokens[idx + 1..];
            match head {
                "orca" => orca_removal_path(args),
                "git" => git_removal_path(args),
                _ => None,
            }
        })
        .collect()
}

fn orca_removal_path(args: &[String]) -> Option<String> {
    if args.first().map(String::as_str) != Some("worktree")
        || args.get(1).map(String::as_str) != Some("rm")
    {
        return None;
    }
    let mut i = 2;
    while i < args.len() {
        let value = if let Some(v) = args[i].strip_prefix("--worktree=") {
            Some(v)
        } else if args[i] == "--worktree" {
            i += 1;
            args.get(i).map(String::as_str)
        } else {
            None
        };
        if let Some(value) = value {
            let path = value.strip_prefix("path:")?;
            return (!path.is_empty()).then(|| path.to_string());
        }
        i += 1;
    }
    None
}

fn git_removal_path(args: &[String]) -> Option<String> {
    let (dir, _, sub) = scan_git_globals(args);
    let i = sub?;
    if args[i] != "worktree" || args.get(i + 1).map(String::as_str) != Some("remove") {
        return None;
    }
    let path = args[i + 2..]
        .iter()
        .find(|t| !matches!(t.as_str(), "-f" | "--force" | "--"))?;
    if Path::new(path).is_absolute() {
        return Some(path.clone());
    }
    Some(match dir {
        Some(dir) => Path::new(&dir).join(path).to_string_lossy().into_owned(),
        None => path.clone(),
    })
}

/// Denies a worktree removal whose target is not written out literally, since
/// only a literal path lets the removal's hook events be harvested first.
pub(crate) fn check_worktree_removal(head: &str, args: &[String]) -> Option<HookDecision> {
    let literal = |p: &str| !p.contains(['$', '`', '*', '?', '[']);
    let deny = || {
        Some(HookDecision::deny(
            "HG-WORKTREE-RM-LITERAL",
            "worktree removal target is not a literal path; its hook events would be lost"
                .to_string(),
            "Run one `orca worktree rm --worktree path:<absolute path>` (or `git worktree remove <path>`) per worktree, with the path written out.".to_string(),
        ))
    };
    if head == "orca" {
        if args.first().map(String::as_str) != Some("worktree")
            || args.get(1).map(String::as_str) != Some("rm")
            || args[2..]
                .iter()
                .any(|a| matches!(a.as_str(), "--help" | "-h"))
        {
            return None;
        }
        return match orca_removal_path(args) {
            Some(path) if literal(&path) => None,
            _ => deny(),
        };
    }
    if head == "git" {
        return match git_removal_path(args) {
            Some(path) if !literal(&path) => deny(),
            _ => None,
        };
    }
    None
}

pub(crate) fn check_git_segment(args: &[String]) -> Option<HookDecision> {
    let (_, hookspath_config, subcmd_idx) = scan_git_globals(args);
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
