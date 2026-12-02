//! Protected-name detection for shell segments (split out of `bronze.rs` for the 750L cap).

use crate::bronze::{
    check_cd_ancestor, is_read_head, names_ancestor, path_hits_protected, INLINE_INTERPRETERS,
};
use crate::bronze_lex::{collapse, home_spellings, redirect_op, token_suffixes};
use crate::shell_policy::find_command_head;
use crate::{HookDecision, DEFAULT_PROTECTED_PATHS};

/// Trailing shell delimiters that can follow a path inside a token (`$(rm -rf ~)`).
fn trim_shell_delims(token: &str) -> &str {
    token.trim_end_matches([')', ';', '"', '\'', ']', '}'])
}

fn segment_mentions_protected(raw_segment: &str, prot: &str) -> bool {
    let p = prot.trim().trim_start_matches("./").trim_end_matches('/');
    if p.is_empty() {
        return false;
    }
    mentions_text(raw_segment, p)
        || home_spellings(p)
            .iter()
            .any(|home| mentions_text(raw_segment, home))
}

fn mentions_text(raw_segment: &str, p: &str) -> bool {
    let mut rest = raw_segment;
    while let Some(pos) = rest.find(p) {
        let before = rest[..pos].chars().last();
        let after = rest[pos + p.len()..].chars().next();
        let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        if p.starts_with(['/', '~', '$'])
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
    names_protected_depth(cmd_name, raw_segment, tokens, protected, 0)
}

/// Inline interpreter scripts (`bash -c "…"`, `eval …`, `sh -c`) and `env -S` hide
/// their commands inside one argument, so each script argument is re-split and checked.
fn nested_script_protected(tokens: &[String], protected: &[String], depth: usize) -> bool {
    if depth >= 3 {
        return false;
    }
    for script in script_arguments(tokens) {
        if analyze_script(&script, protected, depth) {
            return true;
        }
    }
    false
}

/// The string arguments that hold a command: `-c`, `-S`, `--split-string`, `-e`,
/// combined short flags carrying `c`/`e` (`sh -ec`, `node -e`), `eval`/`source`
/// positionals, and any token carrying a command substitution.
fn script_arguments(tokens: &[String]) -> Vec<String> {
    let base = |t: &str| t.rsplit('/').next().unwrap_or(t).to_string();
    // `-e` means "eval this string" only for interpreters, never for shells (errexit).
    let eval_flag = tokens.iter().any(|t| {
        matches!(
            base(t).as_str(),
            "node" | "deno" | "bun" | "perl" | "ruby" | "lua" | "php" | "python" | "python3"
        )
    });
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        let attached = t.strip_prefix("--split-string=").or_else(|| {
            (t.starts_with("-S") && t.len() > 2 && !t.starts_with("--")).then(|| &t[2..])
        });
        if let Some(rest) = attached {
            out.push(rest.to_string());
            i += 1;
            continue;
        }
        if matches!(t, "-c" | "-S" | "--split-string")
            || (eval_flag && matches!(t, "-e" | "--eval"))
        {
            if let Some(next) = tokens.get(i + 1) {
                out.push(next.clone());
            }
            i += 2;
            continue;
        }
        // Combined short flags: `sh -ec "…"` / `bash -lc "…"` / `node -e "…"`; a lone `e`
        // in a shell is errexit, so it never consumes the next argument.
        if t.starts_with('-') && !t.starts_with("--") && t.len() > 2 {
            let body = &t[1..];
            let carries_script = body.chars().all(|c| c.is_ascii_alphabetic())
                && (body.contains('c') || (eval_flag && body.contains('e')));
            if carries_script {
                if let Some(next) = tokens.get(i + 1) {
                    out.push(next.clone());
                }
                i += 2;
                continue;
            }
        }
        if matches!(base(t).as_str(), "eval" | "source" | "exec") {
            // `eval -- "a" "b"`: every following token is part of the script.
            let mut parts: Vec<String> = Vec::new();
            let mut j = i + 1;
            while j < tokens.len() {
                let arg = tokens[j].as_str();
                if arg != "--" {
                    parts.push(arg.to_string());
                }
                j += 1;
            }
            if !parts.is_empty() {
                out.push(parts.join(" "));
            }
            i = j;
            continue;
        }
        if t.contains("$(") || t.contains('`') {
            out.push(t.to_string());
        }
        i += 1;
    }
    out
}

fn analyze_script(script: &str, protected: &[String], depth: usize) -> bool {
    let script = script.trim_matches(['"', '\'']);
    let segments = crate::shell_policy::split_shell_segments(script);
    let last = segments.len().saturating_sub(1);
    for (index, segment) in segments.iter().enumerate() {
        let nested = crate::shell_policy::tokenize_shell(segment);
        let Some((cmd_idx, name)) = find_command_head(&nested) else {
            continue;
        };
        if check_cd_ancestor(&nested[cmd_idx..], index < last, protected).is_some() {
            return true;
        }
        if names_protected_depth(name, segment, &nested, protected, depth + 1) {
            return true;
        }
    }
    false
}

fn names_protected_depth(
    cmd_name: &str,
    raw_segment: &str,
    tokens: &[String],
    protected: &[String],
    depth: usize,
) -> bool {
    if protected
        .iter()
        .any(|p| segment_mentions_protected(raw_segment, p))
    {
        return true;
    }
    // `env -S "…"`, `env … cmd`, and inline interpreters hide their command in one
    // token; with `-S`/`--split-string` the head itself is a flag, so include it.
    let scriptish = INLINE_INTERPRETERS.contains(&cmd_name)
        || matches!(cmd_name, "env" | "-S" | "--split-string")
        || tokens
            .iter()
            .any(|t| matches!(t.as_str(), "-S" | "--split-string"));
    if scriptish && nested_script_protected(tokens, protected, depth) {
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
        let navigates = matches!(cmd_name, "cd" | "pushd");
        if candidates.iter().any(|c| {
            path_hits_protected(c, protected) || (!navigates && names_ancestor(c, protected))
        }) {
            return true;
        }
        for suffix in token_suffixes(token) {
            // Nested shells, command substitution and wrappers leave the path inside a
            // larger token (`$(rm -rf ~)`, `bash -c "rm -rf /u/fakebronze"`).
            let suffix = trim_shell_delims(suffix);
            let collapsed = collapse(suffix);
            if protected
                .iter()
                .any(|p| segment_mentions_protected(&collapsed, p))
                || path_hits_protected(suffix, protected)
                || (!navigates && suffix != "/" && names_ancestor(suffix, protected))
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

/// Read-only filters that may consume the output of a stage naming Bronze.
const PIPE_FILTERS: &[&str] = &[
    "grep", "head", "tail", "wc", "sort", "uniq", "cut", "tr", "cat", "less", "jq",
];

/// A `|` pipeline whose stage names Bronze (or an ancestor) may only feed read-only
/// filters downstream: `find <bronze> | xargs rm` turns listed names into writes. Only
/// absolute and default entries count, so relative extras (`data/`) keep their
/// `cat data/x | python3 -c ...` reads. Inline `-c` scripts are checked recursively.
pub(crate) fn check_pipeline_writers(list: &str, protected: &[String]) -> Option<HookDecision> {
    pipeline_writer_deny(list, &absolute_entries(protected), 0)
}

fn absolute_entries(protected: &[String]) -> Vec<String> {
    protected
        .iter()
        .filter(|p| p.starts_with('/') || DEFAULT_PROTECTED_PATHS.contains(&p.as_str()))
        .cloned()
        .collect()
}

fn pipeline_writer_deny(list: &str, protected: &[String], depth: usize) -> Option<HookDecision> {
    let mut named = false;
    for stage in crate::shell_policy::split_shell_segments(list) {
        let tokens = crate::shell_policy::tokenize_shell(&stage);
        let head = find_command_head(&tokens);
        let name = head.map_or("", |(_, name)| name);
        if named && !PIPE_FILTERS.contains(&name) {
            return Some(HookDecision::deny(
                "HG-BRONZE-READONLY",
                format!("blocked pipeline feeding '{name}' with output naming a protected Bronze path"),
                "Read with a read-only filter (`grep`, `head`, `wc`, ...) or use absolute-path read commands.",
            ));
        }
        let own = head.map_or(&tokens[..], |(idx, _)| &tokens[idx..]);
        if depth < 3 {
            for script in script_arguments(own) {
                let script = script.trim_matches(['"', '\'']);
                for inner in crate::shell_policy::split_shell_lists(script) {
                    if let Some(d) = pipeline_writer_deny(&inner, protected, depth + 1) {
                        return Some(d);
                    }
                }
            }
        }
        named |= names_protected(name, &stage, own, protected);
    }
    None
}

/// What bash would still execute: single-quoted spans vanish; inside double quotes only
/// `$(…)` and backtick spans stay.
fn live_text(cmd: &str) -> String {
    enum Q {
        Dq,
        Sub,
        Tick,
    }
    let (mut stack, mut out, mut chars) = (Vec::new(), String::new(), cmd.chars().peekable());
    while let Some(c) = chars.next() {
        let dq = matches!(stack.last(), Some(Q::Dq));
        let sub_open = c == '$' && chars.peek() == Some(&'(');
        match c {
            '\\' => {
                chars.next();
                out.push(' ');
            }
            '"' if dq => {
                stack.pop();
            }
            '"' => {
                stack.push(Q::Dq);
                out.push(' ');
            }
            _ if sub_open => {
                chars.next();
                stack.push(Q::Sub);
                out.push_str("$(");
            }
            '`' if !dq && matches!(stack.last(), Some(Q::Tick)) => {
                stack.pop();
                out.push(c);
            }
            '`' => {
                stack.push(Q::Tick);
                out.push(c);
            }
            _ if dq => {}
            '\'' => {
                chars.by_ref().find(|&n| n == '\'');
                out.push(' ');
            }
            '(' => {
                if !stack.is_empty() {
                    stack.push(Q::Sub);
                }
                out.push(c);
            }
            ')' => {
                if matches!(stack.last(), Some(Q::Sub)) {
                    stack.pop();
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Heads that never write on their own: Bronze read list, pipe filters, shell plumbing.
fn compound_reader(name: &str, args: &[String]) -> bool {
    let sqlite_args: Vec<&str> = args.iter().map(String::as_str).collect();
    is_read_head(name, args, &sqlite_args)
        || PIPE_FILTERS.contains(&name)
        || matches!(
            name,
            "cd" | "pushd"
                | "popd"
                | "true"
                | "false"
                | "done"
                | "fi"
                | "esac"
                | "for"
                | "case"
                | "read"
        )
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
fn compound_git_reader(sub: &str, words: &[String], protected: &[String]) -> bool {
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

/// First sub-command head (live text split at separators and grouping) that may write.
/// `git` reads only through `compound_git_reader`.
fn compound_writer(live: &str, protected: &[String]) -> Option<String> {
    let chars: Vec<char> = live.chars().collect();
    let split: String = chars
        .iter()
        .enumerate()
        .map(|(i, &c)| match c {
            // `2>&1` and `&>f` are redirections, not command separators.
            '&' if i > 0 && matches!(chars[i - 1], '>' | '<') => ' ',
            '&' if chars.get(i + 1) == Some(&'>') => ' ',
            ';' | '&' | '|' | '{' | '}' | '(' | ')' | '`' => '\n',
            _ => c,
        })
        .collect();
    for sub in split.lines() {
        let mut skip = false;
        let mut words: Vec<String> = Vec::new();
        for token in crate::shell_policy::tokenize_shell(sub) {
            if std::mem::take(&mut skip) {
                continue;
            }
            match redirect_op(&token) {
                Some((_, target)) => skip = target.is_empty(),
                None => words.push(token),
            }
        }
        let Some((idx, name)) = find_command_head(&words) else {
            continue;
        };
        let reader = if name == "git" {
            compound_git_reader(sub, &words[idx..], protected)
        } else {
            compound_reader(name, &words[idx + 1..])
        };
        if !reader {
            return Some(name.to_string());
        }
    }
    None
}

/// Conservative whole-command fallback for grouping and substitution syntax the splitters
/// do not nest (`{ …; } | xargs rm`, `echo "$(cd ~ && rm -rf x)"`): when the live text
/// groups or substitutes, names Bronze (or an ancestor), and any sub-command is not a
/// reader, deny. Inline `-c` bodies are checked again recursively.
pub(crate) fn check_compound_writers(cmd: &str, protected: &[String]) -> Option<HookDecision> {
    compound_writer_deny(cmd, &absolute_entries(protected), 0)
}

/// `cmd` with backslash escapes (escaped char kept), quotes and the `$` of `$'` removed, and
/// grouping/separators spaced: `Proj'etos'` and `.cl\aude` name the paths they spell.
fn unquoted_view(cmd: &str) -> String {
    let mut out = String::new();
    let mut chars = cmd.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            '\'' | '"' => {}
            '$' if chars.peek() == Some(&'\'') => {}
            _ => out.push(c),
        }
    }
    out.chars()
        .map(|c| if "{}()`;&|\n".contains(c) { ' ' } else { c })
        .collect()
}

fn compound_writer_deny(cmd: &str, protected: &[String], depth: usize) -> Option<HookDecision> {
    let live = live_text(cmd);
    if live.contains(['{', '}', '(', ')', '`']) {
        // Quotes stay here: a quoted path still names Bronze.
        let spaced: String = cmd
            .chars()
            .map(|c| if "{}()`;&|\n".contains(c) { ' ' } else { c })
            .collect();
        let names = |text: &str| {
            let tokens = crate::shell_policy::tokenize_shell(text);
            names_protected("", text, &tokens, protected)
        };
        if names(&spaced) || names(&unquoted_view(cmd)) {
            if let Some(head) = compound_writer(&live, protected) {
                return Some(HookDecision::deny(
                    "HG-BRONZE-READONLY",
                    format!("blocked compound or substituted command that names a protected Bronze path and runs '{head}'"),
                    "Rewrite as a simple command with absolute paths (no grouping or $(...)); Bronze is read-only.",
                ));
            }
        }
    }
    if depth >= 3 {
        return None;
    }
    for seg in crate::shell_policy::split_shell_segments(cmd) {
        let tokens = crate::shell_policy::tokenize_shell(&seg);
        let own = find_command_head(&tokens).map_or(&tokens[..], |(idx, _)| &tokens[idx..]);
        for script in script_arguments(own) {
            let script = script.trim_matches(['"', '\'']);
            if let Some(d) = compound_writer_deny(script, protected, depth + 1) {
                return Some(d);
            }
        }
    }
    None
}
