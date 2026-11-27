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
const READ_LIST_HINT: &str = "Read it with a read-list command and pipe the output: `cat <path> | <cmd>`; search directories with `grep -r`.";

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
        "status" | "rev-parse" | "ls-files" | "describe" | "ls-tree" | "rev-list"
        | "for-each-ref" | "show-ref" | "merge-base" | "shortlog" => true,
        "cat-file" => !long_banned(&["textconv", "filters"]),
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

const NO_CONDITION_READS: &[&str] = &[
    "ls",
    "cat",
    "head",
    "tail",
    "grep",
    "wc",
    "stat",
    "test",
    "[",
    "echo",
    "printf",
    "du",
    "cut",
    "tr",
    "paste",
    "nl",
    "od",
    "column",
    "comm",
    "cmp",
    "diff",
    "jq",
    "md5",
    "md5sum",
    "shasum",
    "sha256sum",
];

#[derive(Clone, Copy)]
struct ShortGrammar {
    flags: &'static str,
    value_flags: &'static str,
}

const SORT_GRAMMAR: ShortGrammar = ShortGrammar {
    flags: "bcCdfghiMnrRsuVz",
    value_flags: "kt",
};
const UNIQ_GRAMMAR: ShortGrammar = ShortGrammar {
    flags: "cdiu",
    value_flags: "fs",
};
const SED_GRAMMAR: ShortGrammar = ShortGrammar {
    flags: "nEr",
    value_flags: "",
};

/// Returns the positionals, or None when an option falls outside the grammar.
fn short_positionals(args: &[String], grammar: ShortGrammar) -> Option<Vec<&str>> {
    let mut positionals = Vec::new();
    let mut after_double_dash = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if after_double_dash {
            positionals.push(arg);
        } else if arg == "--" {
            after_double_dash = true;
        } else if arg == "-" || !arg.starts_with('-') {
            positionals.push(arg);
        } else if arg.starts_with("--") {
            return None;
        } else {
            let cluster = &arg[1..];
            for (offset, ch) in cluster.char_indices() {
                if grammar.value_flags.contains(ch) {
                    if cluster[offset + ch.len_utf8()..].is_empty() {
                        i += 1;
                        if i == args.len() {
                            return None;
                        }
                    }
                    break;
                }
                if !grammar.flags.contains(ch) {
                    return None;
                }
            }
        }
        i += 1;
    }
    Some(positionals)
}

fn file_allowed(args: &[String]) -> bool {
    let mut before_double_dash = true;
    for arg in args {
        let arg = arg.as_str();
        if arg == "--" {
            before_double_dash = false;
        } else if before_double_dash
            && (arg == "--compile"
                || arg.starts_with("--compile=")
                || (arg.starts_with('-') && !arg.starts_with("--") && arg.contains('C')))
        {
            return false;
        }
    }
    true
}

fn find_allowed(args: &[String]) -> bool {
    !args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "-delete"
                | "-exec"
                | "-execdir"
                | "-ok"
                | "-okdir"
                | "-fprint"
                | "-fprint0"
                | "-fprintf"
                | "-fls"
        )
    })
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

fn sed_address_ok(addr: &str) -> bool {
    addr == "$"
        || all_digits(addr)
        || addr
            .split_once(',')
            .is_some_and(|(start, end)| all_digits(start) && (end == "$" || all_digits(end)))
}

fn sed_program_ok(program: &str) -> bool {
    if let Some(n) = program.strip_suffix('q') {
        if all_digits(n) {
            return true;
        }
    }
    if let Some(rest) = program.strip_prefix('/') {
        return rest
            .strip_suffix("/p")
            .is_some_and(|pattern| !pattern.contains('/'));
    }
    program.strip_suffix('p').is_some_and(sed_address_ok)
}

const SQLITE_FLAGS: &[&str] = &[
    "-readonly",
    "-header",
    "-csv",
    "-json",
    "-line",
    "-column",
    "-list",
];
const SQLITE_WRITE_WORDS: &[&str] = &[
    "writefile",
    "edit",
    "load_extension",
    "attach",
    "vacuum",
    "backup",
];

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn contains_write_word(sql: &str) -> bool {
    let lower = sql.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    SQLITE_WRITE_WORDS.iter().any(|word| {
        let needle = word.as_bytes();
        bytes.windows(needle.len()).enumerate().any(|(i, window)| {
            window == needle
                && (i == 0 || !is_word_byte(bytes[i - 1]))
                && (i + needle.len() == bytes.len() || !is_word_byte(bytes[i + needle.len()]))
        })
    })
}

fn sqlite3_sql_ok(sql: &str) -> bool {
    if let Some(name) = sql.strip_prefix(".schema ") {
        return name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !name.is_empty();
    }
    if sql == ".schema" || sql == ".tables" {
        return true;
    }
    !sql.starts_with('.') && !contains_write_word(sql)
}

fn sqlite3_sql(args: &[String]) -> Option<&str> {
    let mut positionals: Vec<&str> = Vec::new();
    let mut after_double_dash = false;
    let mut readonly = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if after_double_dash {
            positionals.push(arg);
        } else if arg == "--" {
            after_double_dash = true;
        } else if arg == "-" || !arg.starts_with('-') {
            positionals.push(arg);
        } else if arg.starts_with("--") {
            return None;
        } else if arg == "-separator" {
            i += 1;
            if i == args.len() {
                return None;
            }
        } else if SQLITE_FLAGS.contains(&arg) {
            readonly |= arg == "-readonly";
        } else {
            return None;
        }
        i += 1;
    }
    if !readonly || positionals.len() != 2 {
        return None;
    }
    let sql = positionals[1];
    sqlite3_sql_ok(sql).then_some(sql)
}

fn read_list_deny(cmd_name: &str) -> HookDecision {
    deny(
        format!("blocked command '{cmd_name}' outside the Bronze read list"),
        READ_LIST_HINT,
    )
}

/// A protected name inside a known program's text flag value is inert shell
/// text, so it is removed before the mention check is recomputed.
fn text_flags_only_mention(
    cmd_name: &str,
    heads: &[String],
    lexed: &[crate::bronze_lex::LexToken],
    cmd_idx: usize,
    protected: &[String],
) -> bool {
    let mut idx = cmd_idx;
    match heads.get(idx).map(String::as_str) {
        Some("uv" | "poetry") if heads.get(idx + 1).map(String::as_str) == Some("run") => idx += 2,
        Some("python" | "python3") if heads.get(idx + 1).map(String::as_str) == Some("-m") => {
            idx += 2;
        }
        Some("npx" | "bunx" | "uvx") => idx += 1,
        _ => {}
    }
    let Some(program) = heads.get(idx).and_then(|token| token.rsplit('/').next()) else {
        return false;
    };
    let flags: &[&str] = match program {
        "pytest" => &["-k", "-m"],
        "vitest" => &["-t", "--testNamePattern"],
        "cargo" => &["-F", "--features"],
        "gh" if matches!(heads.get(idx + 1).map(String::as_str), Some("pr" | "issue")) => {
            &["-t", "--title", "-b", "--body"]
        }
        _ => return false,
    };
    let window_end = heads[idx + 1..]
        .iter()
        .position(|token| token == "--")
        .map_or(heads.len(), |offset| idx + 1 + offset);
    let mut marked = vec![false; heads.len()];
    let mut i = idx + 1;
    while i < window_end {
        let head = heads[i].as_str();
        if flags.contains(&head) && i + 1 < window_end && unquoted_redirect(&lexed[i + 1]).is_none()
        {
            marked[i + 1] = true;
            i += 2;
            continue;
        }
        let attached = flags.iter().any(|flag| {
            head.strip_prefix(flag).is_some_and(|rest| {
                if flag.starts_with("--") {
                    rest.starts_with('=')
                } else {
                    !rest.is_empty()
                }
            })
        });
        if attached && unquoted_redirect(&lexed[i]).is_none() {
            marked[i] = true;
        }
        i += 1;
    }
    if !marked.iter().any(|hit| *hit) {
        return false;
    }
    let reduced: Vec<String> = heads
        .iter()
        .enumerate()
        .filter(|(i, _)| !marked[*i])
        .map(|(_, token)| token.clone())
        .collect();
    !names_protected(cmd_name, &reduced.join(" "), &reduced, protected)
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
    if text_flags_only_mention(cmd_name, &heads, &lexed.tokens, cmd_idx, protected) {
        return None;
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
    let args: &[String] = tokens.split_first().map_or(&[], |(_, rest)| rest);
    let allowed = if NO_CONDITION_READS.contains(&cmd_name) {
        true
    } else {
        match cmd_name {
            "file" => file_allowed(args),
            "find" => find_allowed(args),
            "sort" => short_positionals(args, SORT_GRAMMAR).is_some(),
            "uniq" => short_positionals(args, UNIQ_GRAMMAR).is_some_and(|p| p.len() <= 1),
            "sed" => short_positionals(args, SED_GRAMMAR)
                .and_then(|p| p.first().copied())
                .is_some_and(sed_program_ok),
            "sqlite3" => sqlite3_sql(args).is_some(),
            _ => false,
        }
    };
    if allowed {
        None
    } else {
        Some(read_list_deny(cmd_name))
    }
}

#[cfg(test)]
#[path = "bronze_tests.rs"]
mod bronze_tests;
