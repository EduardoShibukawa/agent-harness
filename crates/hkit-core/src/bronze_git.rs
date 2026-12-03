//! Read-only git forms allowed on Bronze (SPEC-H18 §2.1).

use crate::bronze::path_hits_protected;
use crate::bronze_lex::{unquoted_redirect, LexToken};
use crate::HookDecision;

const GIT_HINT: &str = "Bronze is read-only: use a read-only git subcommand, or `git clone --shared <bronze> /tmp/<dir>` and work there; never push back. A `git gc`/`prune` in the source can break an old --shared clone, so re-clone.";
const CONFIG_WRITE_OPTIONS: &[&str] = &[
    "add",
    "append",
    "unset",
    "unset-all",
    "replace-all",
    "rename-section",
    "remove-section",
    "edit",
    "file",
    "blob",
    "global",
    "system",
    "worktree",
];

fn is_banned_long_option(arg: &str, banned: &[&str]) -> bool {
    let Some(name) = arg.strip_prefix("--") else {
        return false;
    };
    let name = name.split('=').next().unwrap_or(name);
    !name.is_empty() && banned.iter().any(|banned| banned.starts_with(name))
}

/// A short cluster like `-zf` that asks git config to read a file or use an editor.
fn short_cluster_writes(arg: &str) -> bool {
    arg.strip_prefix('-')
        .filter(|body| !body.starts_with('-'))
        .is_some_and(|body| body.contains('e') || body.contains('f'))
}

fn git_worktree_allowed(args: &[&str]) -> bool {
    match args.first().copied() {
        Some("list") => args[1..].iter().all(|arg| *arg == "--porcelain"),
        _ => false,
    }
}

/// `git clone (--shared|-s) [-q|--quiet] [-n|--no-checkout] <src> <abs dst>` and nothing else.
fn git_clone_shared_allowed(args: &[&str], protected: &[String]) -> bool {
    let (mut shared, mut positional) = (false, Vec::new());
    for arg in args {
        match *arg {
            "--shared" | "-s" => shared = true,
            "-q" | "--quiet" | "-n" | "--no-checkout" => {}
            other if other.starts_with('-') => return false,
            other => positional.push(other),
        }
    }
    let [_, dst] = positional[..] else {
        return false;
    };
    shared
        && dst.starts_with('/')
        && !path_hits_protected(dst, protected)
        && !crate::bronze::names_ancestor(dst, protected)
}

fn git_branch_list_only(args: &[&str]) -> bool {
    let mut listing = false;
    let mut positional = false;
    for arg in args {
        match *arg {
            "--list" | "-l" => listing = true,
            "-a" | "--all" | "-r" | "--remotes" | "-v" | "-vv" | "--verbose" | "--show-current"
            | "--no-color" => {}
            other if other.starts_with("--format=") => {}
            other if other.starts_with('-') => return false,
            _ => positional = true,
        }
    }
    listing || !positional
}

fn git_config_read_only(args: &[&str]) -> bool {
    let mut start = 0;
    while let Some(arg) = args.get(start) {
        if !matches!(*arg, "--local" | "--show-origin" | "--null" | "-z") {
            break;
        }
        start += 1;
    }
    if !matches!(
        args.get(start).copied(),
        Some("--get" | "--get-all" | "--get-regexp" | "--list" | "-l")
    ) {
        return false;
    }
    args.iter()
        .all(|arg| !is_banned_long_option(arg, CONFIG_WRITE_OPTIONS) && !short_cluster_writes(arg))
}

fn git_remote_get_url(args: &[&str]) -> bool {
    let names: Vec<&str> = args
        .iter()
        .copied()
        .filter(|arg| !matches!(*arg, "--all" | "--push"))
        .collect();
    names.len() == 1 && !names[0].starts_with('-')
}

/// `rest` without unquoted redirect tokens; a detached target (`2> /dev/null`) drops the next token too.
pub(super) fn git_args(tokens: &[LexToken]) -> Vec<&str> {
    let mut args = Vec::new();
    let mut skip_target = false;
    for token in tokens {
        if skip_target {
            skip_target = false;
            continue;
        }
        match unquoted_redirect(token) {
            Some((_, target)) => skip_target = target.is_empty(),
            None => args.push(token.text.as_str()),
        }
    }
    args
}

/// A relative value with a `..` component cannot be resolved without the cwd, so it counts as Bronze.
fn names_bronze_repo(value: &str, protected: &[String]) -> bool {
    path_hits_protected(value, protected)
        || crate::bronze::names_ancestor(value, protected)
        || (!value.starts_with('/') && value.split('/').any(|part| part == ".."))
}

pub(crate) fn check_read_only_git(
    cmd_name: &str,
    tokens: &[LexToken],
    cmd_idx: usize,
    protected: &[String],
) -> Option<HookDecision> {
    let git_deny = || {
        HookDecision::deny(
            "HG-BRONZE-READONLY",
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
                bronze_repo |= names_bronze_repo(&dir.text, protected);
                i += 2;
            }
            "--git-dir" | "--work-tree" => {
                let Some(dir) = tokens.get(i + 1) else {
                    return Some(git_deny());
                };
                bronze_repo |= names_bronze_repo(&dir.text, protected);
                i += 2;
            }
            arg if arg.starts_with("--git-dir=") || arg.starts_with("--work-tree=") => {
                let value = arg.split_once('=').map_or("", |(_, v)| v);
                bronze_repo |= names_bronze_repo(value, protected);
                i += 1;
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
    let rest = git_args(&tokens[i..]);
    let long_banned = |names: &[&str]| rest.iter().any(|arg| is_banned_long_option(arg, names));
    let short_o = rest
        .iter()
        .take_while(|arg| **arg != "--")
        .any(|arg| arg.starts_with('-') && !arg.starts_with("--") && arg.contains('O'));
    let allowed = match subcommand {
        "status" | "rev-parse" | "ls-files" | "describe" | "ls-tree" | "rev-list"
        | "for-each-ref" | "show-ref" | "merge-base" | "shortlog" => true,
        "cat-file" => !long_banned(&["textconv", "filters"]),
        "blame" => !long_banned(&["textconv"]),
        "log" | "diff" | "show" => !long_banned(&["ext-diff", "textconv", "output"]),
        "grep" => !long_banned(&["textconv", "open-files-in-pager"]) && !short_o,
        // Staging a Bronze path mutates that repo's index even without -C.
        "add" => !rest.iter().any(|arg| {
            !arg.starts_with('-')
                && (arg.starts_with('/') || arg.starts_with('~') || arg.starts_with('$'))
                && path_hits_protected(arg, protected)
        }),
        "commit" => true,
        "clone" => git_clone_shared_allowed(&rest, protected),
        "worktree" => git_worktree_allowed(&rest),
        "count-objects" => true,
        "branch" => git_branch_list_only(&rest),
        "remote" => match rest.first().copied() {
            None => true,
            Some(_) if rest.iter().all(|arg| matches!(*arg, "-v" | "--verbose")) => true,
            Some("get-url") => git_remote_get_url(&rest[1..]),
            Some(_) => false,
        },
        "config" => git_config_read_only(&rest),
        _ => false,
    };
    if allowed {
        None
    } else {
        Some(git_deny())
    }
}

/// Subcommands `check_read_only_git` accepts unconditionally (never `add`, `commit`, `worktree`, ...).
fn is_read_only_git_subcommand(sub: &str) -> bool {
    matches!(
        sub,
        "status"
            | "rev-parse"
            | "ls-files"
            | "describe"
            | "ls-tree"
            | "rev-list"
            | "for-each-ref"
            | "show-ref"
            | "merge-base"
            | "shortlog"
            | "count-objects"
            | "cat-file"
            | "blame"
            | "log"
            | "diff"
            | "show"
            | "grep"
    )
}

/// `git` is a reader in the compound fallback only for an always-read subcommand after known
/// global options, and when the regular Bronze segment check accepts it. Unclear means writer.
pub(crate) fn compound_git_reader(sub: &str, words: &[String], protected: &[String]) -> bool {
    let mut i = 1;
    let subcommand = loop {
        let Some(word) = words.get(i) else {
            return false;
        };
        match word.as_str() {
            "--no-pager" => i += 1,
            "-C" | "--git-dir" | "--work-tree" => i += 2,
            arg if arg.starts_with("--git-dir=") || arg.starts_with("--work-tree=") => i += 1,
            arg if arg.starts_with('-') => return false,
            arg => break arg,
        }
    };
    is_read_only_git_subcommand(subcommand)
        && crate::bronze::check_protected_shell_mutation("git", sub, words, protected).is_none()
}

#[cfg(test)]
mod tests {
    use crate::{evaluate_pre_tool_use, Decision, PreToolInput};

    const ALTI: &str = "/Users/shibuka/Projetos/alti";

    fn decision(cmd: &str) -> Result<Decision, String> {
        let input: PreToolInput =
            serde_json::from_value(serde_json::json!({"tool_name": "Bash", "command": cmd}))
                .map_err(|e| e.to_string())?;
        Ok(evaluate_pre_tool_use(&input).decision)
    }

    #[test]
    fn relative_dotdot_repo_denies_add_and_commit() -> Result<(), String> {
        for cmd in [
            format!("git -C ../..{ALTI} commit -m x"),
            format!("git -C /tmp --git-dir=..{ALTI}/.git commit -m x"),
            format!("git --git-dir=../..{ALTI}/.git commit -m x"),
            format!("git --work-tree=../..{ALTI} add ."),
        ] {
            assert_eq!(decision(&cmd)?, Decision::Deny, "cmd={cmd}");
        }
        Ok(())
    }

    #[test]
    fn relative_dotdot_repo_keeps_read_subcommands() -> Result<(), String> {
        let cmd = format!("git --git-dir=..{ALTI}/.git log");
        assert_eq!(decision(&cmd)?, Decision::Allow, "cmd={cmd}");
        Ok(())
    }
}
