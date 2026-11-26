//! Bronze read-only shell check.

use crate::bronze_lex::{collapse, lex_segment, redirect_op, token_suffixes, unquoted_redirect};
use crate::shell_policy::find_command_head;
use crate::{HookDecision, DEFAULT_PROTECTED_PATHS};

/// Interpreter/runner command heads that can execute arbitrary inline code and
/// must never be allowed to touch a protected Bronze path via an inline script.
pub const INLINE_INTERPRETERS: &[&str] = &[
    "python", "python3", "node", "bash", "sh", "zsh", "ruby", "perl", "uv", "deno", "bun", "pwsh",
    "eval", "exec", "source", "dash", "ksh", "fish", "csh", "tcsh", "ash", "mksh",
];

const READ_ONLY_HINT: &str =
    "External Bronze sources are strictly READ-ONLY; operate only on isolated worktrees or .storage/.";
const REDIRECT_HINT: &str =
    "External Bronze paths are strictly read-only; redirect outputs to .storage/ or /tmp/.";
const GIT_HINT: &str = "Bronze is read-only: use a read-only git subcommand, or `git -C <bronze> worktree add --detach /tmp/<dir>` and work there.";
const INTERPRETER_HINT: &str = "Read the file with the Read tool, or pipe a read-only command into the interpreter (`cat <path> | python3 -c ...`), or put the code in a script outside the protected path.";

fn deny(reason: impl Into<String>, hint: &str) -> HookDecision {
    HookDecision::deny("HG-BRONZE-READONLY", reason, hint)
}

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

/// A protected path is named literally by a token, a raw segment, a collapsed
/// token suffix, or (for sed) by a `w`/`W` command over the path.
pub(crate) fn names_protected(
    cmd_name: &str,
    raw_segment: &str,
    tokens: &[String],
    protected: &[String],
) -> bool {
    if protected
        .iter()
        .any(|p| segment_mentions_protected(raw_segment, p))
    {
        return true;
    }
    for token in tokens {
        let mut candidates = vec![token.as_str()];
        if let Some((_, rest)) = redirect_op(token) {
            candidates.push(rest);
        }
        if let Some((_, rest)) = token.split_once('=') {
            candidates.push(rest);
        }
        if token.starts_with('-') && !token.starts_with("--") {
            let body = &token[1..];
            let letters = body.len()
                - body
                    .trim_start_matches(|c: char| c.is_ascii_alphabetic())
                    .len();
            candidates.push(body);
            for cut in 1..=letters {
                candidates.push(&body[cut..]);
            }
        }
        if candidates
            .iter()
            .any(|c| path_hits_protected(&collapse(c), protected))
        {
            return true;
        }
        for suffix in token_suffixes(token) {
            let collapsed = collapse(suffix);
            if protected
                .iter()
                .any(|p| segment_mentions_protected(&collapsed, p))
            {
                return true;
            }
            if cmd_name == "sed"
                && protected.iter().any(|p| {
                    let name = p.trim().trim_start_matches("./").trim_end_matches('/');
                    !name.is_empty()
                        && (collapsed.contains(&format!("w{name}"))
                            || collapsed.contains(&format!("W{name}")))
                })
            {
                return true;
            }
        }
    }
    false
}

fn is_banned_long_option(arg: &str, banned: &[&str]) -> bool {
    let Some(name) = arg.strip_prefix("--") else {
        return false;
    };
    let name = name.split('=').next().unwrap_or(name);
    !name.is_empty() && banned.iter().any(|banned| banned.starts_with(name))
}

fn git_worktree_allowed(args: &[&str], protected: &[String]) -> bool {
    match args.first().copied() {
        Some("list") => args[1..].iter().all(|arg| *arg == "--porcelain"),
        Some("add") => {
            let Some(target) = args.get(2).copied() else {
                return false;
            };
            args.get(1).copied() == Some("--detach")
                && target.starts_with('/')
                && !path_hits_protected(&collapse(target), protected)
                && args.get(3).is_none_or(|commit| !commit.starts_with('-'))
                && args.len() <= 4
        }
        _ => false,
    }
}

fn check_read_only_git(
    cmd_name: &str,
    tokens: &[crate::bronze_lex::LexToken],
    cmd_idx: usize,
    protected: &[String],
) -> Option<HookDecision> {
    let git_deny = || {
        deny(
            format!("blocked non-read-only git form in '{cmd_name}'"),
            GIT_HINT,
        )
    };
    let bare = tokens.first().is_some_and(|token| {
        token.text == "git"
            && token.quoted.first().is_none_or(|quoted| !quoted)
            && token.escaped.first().is_none_or(|escaped| !escaped)
    });
    if !bare {
        return Some(git_deny());
    }
    let (mut i, mut seen_c, mut bronze_repo) = (cmd_idx + 1, false, false);
    let mut subcommand = None;
    while let Some(token) = tokens.get(i) {
        match token.text.as_str() {
            "--no-pager" => i += 1,
            "-C" => {
                if seen_c {
                    return Some(git_deny());
                }
                seen_c = true;
                let Some(dir) = tokens.get(i + 1) else {
                    return Some(git_deny());
                };
                bronze_repo = path_hits_protected(&collapse(&dir.text), protected);
                i += 2;
            }
            arg if arg.starts_with('-') => return Some(git_deny()),
            arg => {
                subcommand = Some(arg);
                i += 1;
                break;
            }
        }
    }
    let Some(subcommand) = subcommand else {
        return Some(git_deny());
    };
    if bronze_repo && matches!(subcommand, "add" | "commit") {
        return Some(git_deny());
    }
    let rest: Vec<&str> = tokens[i..]
        .iter()
        .map(|token| token.text.as_str())
        .collect();
    let long_banned = |names: &[&str]| rest.iter().any(|arg| is_banned_long_option(arg, names));
    let short_o = rest
        .iter()
        .take_while(|arg| **arg != "--")
        .any(|arg| arg.starts_with('-') && !arg.starts_with("--") && arg.contains('O'));
    let allowed = match subcommand {
        "status" | "rev-parse" | "ls-files" | "describe" => true,
        "blame" => !long_banned(&["textconv"]),
        "log" | "diff" | "show" => !long_banned(&["ext-diff", "textconv", "output"]),
        "grep" => !long_banned(&["textconv", "open-files-in-pager"]) && !short_o,
        "add" | "commit" => true,
        "worktree" => git_worktree_allowed(&rest, protected),
        _ => false,
    };
    if allowed {
        None
    } else {
        Some(git_deny())
    }
}

pub(crate) fn check_protected_shell_mutation(
    cmd_name: &str,
    raw_segment: &str,
    tokens: &[String],
    protected: &[String],
) -> Option<HookDecision> {
    if !names_protected(cmd_name, raw_segment, tokens, protected) {
        return None;
    }
    let lexed = lex_segment(raw_segment);
    if !lexed.plain {
        return Some(deny(
            format!(
                "blocked non-plain shell segment naming a protected Bronze path in '{cmd_name}'"
            ),
            READ_ONLY_HINT,
        ));
    }
    let heads: Vec<String> = lexed
        .tokens
        .iter()
        .map(|token| token.text.clone())
        .collect();
    let Some((cmd_idx, _)) = find_command_head(&heads) else {
        return Some(deny(
            "blocked shell segment naming a protected Bronze path with no command head",
            READ_ONLY_HINT,
        ));
    };
    if lexed
        .tokens
        .iter()
        .take(cmd_idx + 1)
        .any(|token| unquoted_redirect(token).is_some())
    {
        return Some(deny(
            format!(
                "blocked redirect in shell head naming a protected Bronze path in '{cmd_name}'"
            ),
            READ_ONLY_HINT,
        ));
    }
    for (i, token) in lexed.tokens.iter().enumerate() {
        if let Some((_, rest)) = redirect_op(&token.text) {
            let prefix = token.text.len() - rest.len();
            if !rest.is_empty()
                && unquoted_redirect(token).is_none()
                && (0..prefix).any(|i| token.quoted[i] || token.escaped[i])
                && path_hits_protected(&collapse(rest), protected)
            {
                return Some(deny(
                    format!(
                        "blocked quoted redirect target to protected Bronze path in '{cmd_name}'"
                    ),
                    REDIRECT_HINT,
                ));
            }
        }
        let Some((op, rest)) = unquoted_redirect(token) else {
            continue;
        };
        if matches!(op, "<" | "<<" | "<<<") {
            continue;
        }
        let target = if rest.is_empty() {
            lexed.tokens.get(i + 1).map(|next| next.text.as_str())
        } else {
            Some(rest)
        };
        if target.is_some_and(|t| path_hits_protected(&collapse(t), protected)) {
            return Some(deny(
                format!(
                    "blocked shell output redirection to protected Bronze path in '{cmd_name}'"
                ),
                REDIRECT_HINT,
            ));
        }
    }
    if let Some(head) = tokens.first() {
        let collapsed = collapse(head);
        if collapsed.contains('/') && path_hits_protected(&collapsed, protected) {
            return Some(deny(
                format!("blocked executable under a protected Bronze path in '{cmd_name}'"),
                READ_ONLY_HINT,
            ));
        }
    }
    if cmd_name == "git" {
        return check_read_only_git(cmd_name, &lexed.tokens, cmd_idx, protected);
    }
    if INLINE_INTERPRETERS.contains(&cmd_name) {
        return Some(HookDecision::deny(
            "HG-BRONZE-READONLY",
            format!("blocked inline interpreter '{cmd_name}' referencing a protected Bronze path"),
            INTERPRETER_HINT,
        ));
    }
    let is_ro_cmd = match cmd_name {
        "ls" | "cat" | "head" | "tail" | "grep" | "rg" | "wc" | "stat" | "file" | "test" | "["
        | "cut" | "tr" | "paste" | "nl" | "od" | "column" | "comm" | "cmp" | "diff" | "jq"
        | "md5" | "md5sum" | "shasum" | "sha256sum" => true,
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
        Some(deny(
            format!("blocked potentially mutating command '{cmd_name}' on protected Bronze path"),
            READ_ONLY_HINT,
        ))
    }
}

#[cfg(test)]
#[path = "bronze_tests.rs"]
mod bronze_tests;
