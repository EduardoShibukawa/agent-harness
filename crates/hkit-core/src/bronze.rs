//! Bronze read-only shell check.

use crate::bronze_lex::{
    ancestor_of_entry, ancestor_of_root, collapse, expand_home, fd_redirect, glob_names_entry,
    glob_prefix, home_of, home_spellings, lex_segment, redirect_op, unquoted_redirect, LexToken,
    LexedSegment,
};
use crate::shell_policy::find_command_head;
use crate::{HookDecision, DEFAULT_PROTECTED_PATHS};

use crate::bronze_script::{extract_inline_script, inline_interpreter_deny, protected_trigger};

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
const READ_LIST_HINT: &str = "Read it with a read-list command and pipe the output: `cat <path> | <cmd>`; search directories with `grep -r`.";
const NAV_HINT: &str = "Use absolute paths with read-list commands (`ls <path>`, `cat <path>`, `grep -r <pat> <path>`, `find <path> …`); `cd` and loops into Bronze are not allowed.";
const ASSIGN_HINT: &str = "Do not store a Bronze path in a shell variable; put the absolute path inline in a read-list command (cat /abs/path, ls /abs/dir).";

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

/// True when a git remote url (plain path or `file://` path) names a protected root.
pub fn url_hits_protected(url: &str, protected: &[String]) -> bool {
    let url = url.trim();
    path_hits_protected(url.strip_prefix("file://").unwrap_or(url), protected)
}

pub(crate) fn path_hits_protected(candidate: &str, protected: &[String]) -> bool {
    let clean = candidate
        .trim()
        .trim_start_matches("./")
        .trim_end_matches('/');
    if clean.is_empty() {
        return false;
    }
    // `{a/b,c}/../../root` must be checked per alternative before collapsing.
    let mut variants = Vec::new();
    crate::bronze_lex::expand_braces(clean, &mut variants);
    if variants.len() > 1 {
        return variants.iter().any(|v| path_hits_protected(v, protected));
    }
    glob_names_root(clean, protected)
        || glob_names_entries(clean, protected)
        || protected.iter().any(|prot| {
            let p = prot.trim().trim_start_matches("./").trim_end_matches('/');
            if p.is_empty() {
                return false;
            }
            if p.starts_with('/') {
                let under = |root: &str| clean == root || clean.starts_with(&format!("{root}/"));
                // Home spellings are expanded to absolute BEFORE collapsing, so
                // `~/../<user>/...` cannot pop the home component away.
                let abs = if clean.starts_with('/') {
                    Some(collapse(clean))
                } else {
                    home_of(p)
                        .and_then(|home| expand_home(clean, home))
                        .map(|expanded| collapse(&expanded))
                };
                abs.is_some_and(|c| {
                    let matches = |root: &str| c == root || c.starts_with(&format!("{root}/"));
                    matches(p) || home_spellings(p).iter().any(|home| matches(home))
                }) || home_spellings(p).iter().any(|home| under(home))
            } else {
                clean == p
                    || clean.starts_with(&format!("{p}/"))
                    || clean.ends_with(&format!("/{p}"))
                    || clean.contains(&format!("/{p}/"))
            }
        })
}

/// Relative protected entries with the `./` and trailing `/` trimmed.
fn relative_entries(protected: &[String]) -> impl Iterator<Item = &str> {
    protected
        .iter()
        .map(|p| p.trim().trim_start_matches("./").trim_end_matches('/'))
        .filter(|p| !p.is_empty() && !p.starts_with('/'))
}

fn glob_names_entries(text: &str, protected: &[String]) -> bool {
    relative_entries(protected).any(|entry| glob_names_entry(text, entry))
}

/// A token that is an ancestor of a protected root (`~`, `/`, `~/.claude`): mutating it mutates Bronze.
pub(crate) fn names_ancestor(text: &str, protected: &[String]) -> bool {
    let roots = protected.iter().map(|p| p.trim().trim_end_matches('/'));
    roots
        .filter(|root| root.starts_with('/'))
        .any(|root| ancestor_of_root(text, root))
        || relative_entries(protected).any(|entry| ancestor_of_entry(text, entry))
}

/// A glob/brace path whose absolute or home-form literal prefix is a prefix of a protected absolute root.
fn glob_names_root(text: &str, protected: &[String]) -> bool {
    let Some(prefix) = glob_prefix(text) else {
        return false;
    };
    protected.iter().any(|prot| {
        let root = prot.trim().trim_end_matches('/');
        if prefix.starts_with('/') {
            // `/*` has only a wildcard component: it must not name every absolute root.
            let literal = prefix.trim_end_matches('/');
            return !literal.is_empty() && root.starts_with(&collapse(literal));
        }
        // Expand the home spelling first, then collapse, so `~/../<user>/…` is not
        // flattened into a relative path before the comparison.
        home_of(root)
            .and_then(|home| expand_home(prefix, home))
            .map(|expanded| collapse(&expanded))
            .is_some_and(|expanded| root.starts_with(expanded.as_str()))
    })
}

fn cd_reaches_root(target: &str, protected: &[String]) -> bool {
    protected.iter().any(|prot| {
        let root = prot.trim().trim_end_matches('/');
        let home = home_of(root);
        let abs = if target.starts_with('/') {
            Some(target.to_string())
        } else if target.is_empty() {
            home.map(str::to_string)
        } else {
            home.and_then(|h| expand_home(target, h))
        };
        abs.is_some_and(|t| {
            let t = collapse(&t);
            root.starts_with('/') && (t == "/" || root == t || root.starts_with(&format!("{t}/")))
        })
    })
}

/// `cd`/`pushd` into an ancestor of a protected root, with a later segment that
/// can resolve relative paths against it, is denied.
pub(crate) fn check_cd_ancestor(
    tokens: &[String],
    later_segment: bool,
    protected: &[String],
) -> Option<HookDecision> {
    let head = tokens.first()?.as_str();
    if !later_segment || !matches!(head, "cd" | "pushd") {
        return None;
    }
    let target = cd_target(&tokens[1..]).unwrap_or("");
    cd_reaches_root(target, protected).then(|| {
        deny(
            format!("blocked '{head}' into an ancestor of a protected Bronze path"),
            NAV_HINT,
        )
    })
}

/// The directory argument of `cd`/`pushd`: skip every option before `--`, including
/// combined (`-LP`) and obscure (`-e`, `-@`) forms, then take the first positional.
fn cd_target(args: &[String]) -> Option<&str> {
    let mut after_dd = false;
    for arg in args {
        let arg = arg.as_str();
        if !after_dd {
            if arg == "--" {
                after_dd = true;
                continue;
            }
            if arg.starts_with('-') && arg != "-" {
                continue;
            }
        }
        return Some(arg);
    }
    None
}

pub(crate) use crate::bronze_names::names_protected;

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
    "delete",
    "insert",
    "update",
    "drop",
    "create",
    "alter",
    "replace",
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
    // A newline lets a second line start with a dot-command (`.shell`, `.output`,
    // `.once`), which bypasses the `starts_with('.')` check on the first byte.
    if sql.contains(['\n', '\r']) {
        return false;
    }
    if let Some(name) = sql.strip_prefix(".schema ") {
        return name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !name.is_empty();
    }
    if sql == ".schema" || sql == ".tables" {
        return true;
    }
    !sql.starts_with('.') && !contains_write_word(sql)
}

fn sqlite3_sql<'a>(args: &[&'a str]) -> Option<&'a str> {
    let mut positionals: Vec<&str> = Vec::new();
    let mut after_double_dash = false;
    let mut readonly = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i];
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

/// Bronze read-list heads whose arguments pass their per-command grammar.
pub(crate) fn is_read_head(cmd_name: &str, args: &[String], sqlite_args: &[&str]) -> bool {
    NO_CONDITION_READS.contains(&cmd_name)
        || match cmd_name {
            "file" => file_allowed(args),
            "find" => find_allowed(args),
            "sort" => short_positionals(args, SORT_GRAMMAR).is_some(),
            "uniq" => short_positionals(args, UNIQ_GRAMMAR).is_some_and(|p| p.len() <= 1),
            "sed" => short_positionals(args, SED_GRAMMAR)
                .and_then(|p| p.first().copied())
                .is_some_and(sed_program_ok),
            "sqlite3" => sqlite3_sql(sqlite_args).is_some(),
            _ => false,
        }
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

/// True when a token's only non-plain chars are parameter expansions (`$HOME`,
/// `${HOME}`): no command substitution (`$(`), no backticks, no grouping braces,
/// no unquoted `&`/`#`, and no stray redirect characters. Such a token can only
/// expand into a word — it can never run a sub-command — so read-only heads may
/// safely use it (`echo $HOME`, `HOME=$HOME/.cht cmd …`).
fn token_expansion_only(token: &LexToken) -> bool {
    let chars: Vec<char> = token.text.chars().collect();
    let mut param_depth = 0usize;
    chars.iter().enumerate().all(|(i, &ch)| {
        let single = token.single.get(i).copied().unwrap_or(false);
        let escaped = token.escaped.get(i).copied().unwrap_or(false);
        if single || escaped {
            return true;
        }
        if ch == '$' {
            // `$(...)` is command substitution and runs a sub-command.
            if chars.get(i + 1) == Some(&'(') {
                return false;
            }
            if chars.get(i + 1) == Some(&'{') {
                param_depth += 1;
            }
            return true;
        }
        let quoted = token.quoted.get(i).copied().unwrap_or(false);
        let literal = !quoted && !escaped;
        let op_len = unquoted_redirect(token).map(|(_, rest)| token.text.len() - rest.len());
        match ch {
            '`' => false,
            '{' if literal => param_depth > 0,
            '}' if literal => {
                if param_depth > 0 {
                    param_depth -= 1;
                    true
                } else {
                    false
                }
            }
            '(' | ')' if literal => false,
            '#' if literal && i == 0 => false,
            '&' if literal && !fd_redirect(&token.text) => false,
            '<' | '>' if literal && op_len.is_none_or(|n| i >= n) => false,
            _ => true,
        }
    })
}

/// True when every token of a lexed segment is at most a parameter expansion.
fn segment_expansion_only(lexed: &LexedSegment) -> bool {
    lexed.tokens.iter().all(token_expansion_only)
}

/// `KEY=value` with an identifier key, as `find_command_head` recognizes it.
fn is_env_assignment_token(t: &str) -> bool {
    let Some((k, _)) = t.split_once('=') else {
        return false;
    };
    !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A segment with no command head (bare `KEY=value`) that names Bronze could
/// feed a later segment through a variable. Pure assignments cannot run or
/// redirect anything, so they are allowed unless a value is itself a protected
/// Bronze path (e.g. `X=~/Projetos/alti`); the target being a mere ancestor
/// spelling (`HOME=$HOME`) is harmless because no mutation can follow in-segment.
pub(crate) fn check_headless_mention(
    raw_segment: &str,
    tokens: &[String],
    protected: &[String],
) -> Option<HookDecision> {
    if !tokens.is_empty()
        && tokens.iter().all(|t| is_env_assignment_token(t))
        && !tokens.iter().any(|t| {
            let value = t.split_once('=').map_or(t.as_str(), |(_, v)| v);
            path_hits_protected(value, protected) || path_hits_protected(t, protected)
        })
    {
        return None;
    }
    names_protected("", raw_segment, tokens, protected).then(|| {
        deny(
            "blocked shell segment naming a protected Bronze path with no command head",
            ASSIGN_HINT,
        )
    })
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
    if matches!(cmd_name, "cd" | "pushd" | "for") {
        return Some(deny(
            format!("blocked '{cmd_name}' naming a protected Bronze path"),
            NAV_HINT,
        ));
    }
    let lexed = lex_segment(raw_segment);
    // A segment whose only non-plain chars are parameter expansions (`$HOME`,
    // `${HOME}`) can never run a sub-command: let it through to the redirect and
    // read-list checks below, which still deny writers and Bronze redirects.
    if !lexed.plain && !segment_expansion_only(&lexed) {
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
                && path_hits_protected(rest, protected)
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
        if target.is_some_and(|t| path_hits_protected(t, protected)) {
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
        if collapsed.contains('/') && path_hits_protected(head, protected) {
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
        return bronze_git::check_read_only_git(cmd_name, &lexed.tokens, cmd_idx, protected);
    }
    if INLINE_INTERPRETERS.contains(&cmd_name) {
        let trigger = if let Some((script, lang)) =
            extract_inline_script(cmd_name, &lexed.tokens[cmd_idx..])
        {
            protected_trigger(lang, &script, protected)
        } else {
            None
        };
        let (reason, remediation) = inline_interpreter_deny(cmd_name, trigger);
        return Some(HookDecision::deny(
            "HG-BRONZE-READONLY",
            reason,
            remediation,
        ));
    }
    let args: &[String] = tokens.split_first().map_or(&[], |(_, rest)| rest);
    let sqlite_args = bronze_git::git_args(&lexed.tokens[cmd_idx + 1..]);
    let allowed = is_read_head(cmd_name, args, &sqlite_args);
    if allowed {
        None
    } else {
        Some(read_list_deny(cmd_name))
    }
}

#[path = "bronze_git.rs"]
pub(crate) mod bronze_git;

#[cfg(test)]
#[path = "bronze_tests.rs"]
mod bronze_tests;
