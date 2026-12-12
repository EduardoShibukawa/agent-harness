//! Protected-name detection for shell segments (split out of `bronze.rs` for the 750L cap).

use crate::bronze::{
    check_cd_ancestor, is_read_head, names_ancestor, path_hits_protected, INLINE_INTERPRETERS,
};
use crate::bronze_lex::{
    collapse, grep_pattern_operands, home_spellings, in_shell_code, mask_grep_patterns,
    redirect_op, token_suffixes,
};
use crate::bronze_script::{script_names_protected, Lang, Verdict};
use crate::shell_policy::find_command_head;
use crate::{HookDecision, DEFAULT_PROTECTED_PATHS};

/// Trailing shell delimiters that can follow a path inside a token (`$(rm -rf ~)`).
fn trim_shell_delims(token: &str) -> &str {
    token.trim_end_matches([')', ';', '"', '\'', ']', '}'])
}

pub(crate) fn segment_mentions_protected(raw_segment: &str, prot: &str) -> bool {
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
fn nested_script_protected(
    tokens: &[String],
    protected: &[String],
    depth: usize,
) -> (bool, Option<usize>) {
    if depth >= 3 {
        return (false, None);
    }
    let mut exempt = None;
    if let Some((i, lang)) = own_script(tokens) {
        match script_names_protected(lang, &tokens[i], protected) {
            Verdict::Protected => return (true, None),
            Verdict::Clean => exempt = Some(i),
            Verdict::Unsure => {}
        }
    }
    let hit = script_arguments(tokens, exempt)
        .iter()
        .any(|script| analyze_script(script, protected, depth));
    (hit, exempt)
}

fn is_assignment(t: &str) -> bool {
    t.split_once('=').is_some_and(|(k, _)| {
        !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// The interpreter language and head index, resolved from `tokens[0]` through
/// `command`/`exec`/`env`/`uv run` with known flags only; anything else is `None`.
pub(crate) fn interpreter(tokens: &[String]) -> Option<(Lang, usize)> {
    let mut i = 0;
    loop {
        let t = tokens.get(i)?.as_str();
        match t.rsplit('/').next().unwrap_or(t) {
            "command" | "exec" => {
                i += 1;
                while let Some(o) = tokens.get(i).filter(|o| o.starts_with('-') && *o != "-") {
                    i += 1;
                    if o == "--" {
                        break;
                    }
                }
            }
            "env" => {
                i += 1;
                loop {
                    match tokens.get(i)?.as_str() {
                        "--" => {
                            i += 1;
                            break;
                        }
                        "-i" | "--ignore-environment" | "-0" | "--null" | "-v" | "--debug" => {
                            i += 1
                        }
                        "-u" | "--unset" | "-C" | "--chdir" => i += 2,
                        o if o.starts_with('-') && o != "-" => return None,
                        _ => break,
                    }
                }
                while tokens.get(i).is_some_and(|o| is_assignment(o)) {
                    i += 1;
                }
            }
            "uv" => {
                if tokens.get(i + 1)? != "run" {
                    return None;
                }
                i += 2;
                loop {
                    match tokens.get(i)?.as_str() {
                        "-q" | "--quiet" | "--no-sync" | "--frozen" | "--locked" | "--isolated"
                        | "--no-project" => i += 1,
                        o if o.starts_with('-') => return None,
                        _ => break,
                    }
                }
            }
            "python" | "python3" => return Some((Lang::Python, i)),
            n if n
                .strip_prefix("python3.")
                .is_some_and(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit())) =>
            {
                return Some((Lang::Python, i))
            }
            "node" | "deno" | "bun" => return Some((Lang::Js, i)),
            _ => return None,
        }
    }
}

/// Index and language of the resolved interpreter's own `-c` / `-e` / `--eval` script:
/// only dash-flags may sit between the head and the flag.
fn own_script(tokens: &[String]) -> Option<(usize, Lang)> {
    let (lang, head) = interpreter(tokens)?;
    let letter = if lang == Lang::Python { 'c' } else { 'e' };
    for (i, t) in tokens.iter().enumerate().skip(head + 1) {
        let body = t.strip_prefix('-').filter(|b| !b.starts_with('-'));
        let flag = (lang == Lang::Js && t == "--eval")
            || body.is_some_and(|b| {
                !b.is_empty() && b.chars().all(|c| c.is_ascii_alphabetic()) && b.contains(letter)
            });
        if flag {
            return tokens.get(i + 1).map(|_| (i + 1, lang));
        }
        if !t.starts_with('-') || t == "-" || t == "--" {
            return None;
        }
    }
    None
}

/// Token index of a script the non-shell scanner proved `Clean` (fully exempt).
fn clean_script(tokens: &[String], protected: &[String]) -> Option<usize> {
    let (i, lang) = own_script(tokens)?;
    (script_names_protected(lang, &tokens[i], protected) == Verdict::Clean).then_some(i)
}

/// The string arguments that hold a command: `-c`, `-S`, `--split-string`, `-e`,
/// combined short flags carrying `c`/`e` (`sh -ec`, `node -e`), `eval`/`source`
/// positionals, and any token carrying a command substitution.
fn script_arguments(tokens: &[String], skip: Option<usize>) -> Vec<String> {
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
            if let Some(next) = tokens.get(i + 1).filter(|_| skip != Some(i + 1)) {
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
                if let Some(next) = tokens.get(i + 1).filter(|_| skip != Some(i + 1)) {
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

pub(crate) fn analyze_script(script: &str, protected: &[String], depth: usize) -> bool {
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
    let mut exempt = None;
    if scriptish {
        let (hit, clean) = nested_script_protected(tokens, protected, depth);
        if hit {
            return true;
        }
        exempt = clean;
    }
    // A grep pattern is a regex, not a path or glob; literal mentions were checked above.
    let patterns: Vec<usize> = match find_command_head(tokens) {
        Some((h, "grep")) => grep_pattern_operands(&tokens[h + 1..])
            .into_iter()
            .map(|k| k + h + 1)
            .collect(),
        _ => Vec::new(),
    };
    // A `sed` substitution script is text: `s/a=//` is not the filesystem root.
    let sed_programs = sed_script_indices(tokens);
    // A lone `/` is only an ancestor a writer can reach; a read head just prints it
    // (`echo "… (6) / (3) …"`), and the compound fallback still checks real writers.
    let read_head = is_read_head(cmd_name, tokens.get(1..).unwrap_or_default(), &[]);
    for (index, token) in tokens.iter().enumerate() {
        if exempt == Some(index) || patterns.contains(&index) || sed_programs.contains(&index) {
            continue;
        }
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
        let root_only = |c: &&str| read_head && *c == "/";
        if candidates.iter().any(|c| {
            path_hits_protected(c, protected)
                || (!navigates && !root_only(c) && names_ancestor(c, protected))
        }) {
            return true;
        }
        for suffix in token_suffixes(token) {
            // Nested shells, command substitution and wrappers leave the path inside a
            // larger token (`$(rm -rf ~)`, `bash -c "rm -rf /u/fakebronze"`).
            let suffix = trim_shell_delims(suffix);
            let collapsed = collapse(suffix);
            // `ablation/.` is a name, not the root: a bare `/` after an identifier byte is inert.
            let at = suffix.as_ptr() as usize - token.as_ptr() as usize;
            let mid_word = collapsed == "/"
                && at > 0
                && (token.as_bytes()[at - 1].is_ascii_alphanumeric()
                    || matches!(token.as_bytes()[at - 1], b'_' | b'.'));
            if protected
                .iter()
                .any(|p| segment_mentions_protected(&collapsed, p))
                || path_hits_protected(suffix, protected)
                || (!navigates && suffix != "/" && !mid_word && names_ancestor(suffix, protected))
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

/// Indices of the script token of each `sed` head in the list, when it is one
/// substitution (`s<d>body<d>repl<d>`) with no `w`/`W` command and no expansion.
/// Those bytes are text: `s/a=//` is not the filesystem root.
fn sed_script_indices(tokens: &[String]) -> Vec<usize> {
    let mut out = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        if token.rsplit('/').next() != Some("sed") {
            continue;
        }
        let next = tokens
            .iter()
            .enumerate()
            .skip(i + 1)
            .find(|(_, arg)| !arg.starts_with('-'));
        if let Some((j, _)) = next.filter(|(_, arg)| is_sed_substitution(arg)) {
            out.push(j);
        }
    }
    out
}

fn is_sed_substitution(token: &str) -> bool {
    let chars: Vec<char> = token.chars().collect();
    let Some(&delim) = chars.get(1) else {
        return false;
    };
    // A glob char is not a sed delimiter: `s*/../../x/*` is a path, not a script.
    if chars.first() != Some(&'s')
        || delim.is_alphanumeric()
        || matches!(delim, '*' | '?' | '[' | ']')
        || delim == '\\'
        || delim.is_whitespace()
        || token.contains(['$', '{', '}', '`'])
        || chars.iter().filter(|c| **c == delim).count() != 3
    {
        return false;
    }
    let Some(last) = chars.iter().rposition(|c| *c == delim) else {
        return false;
    };
    chars[last + 1..]
        .iter()
        .all(|c| "gpiImM0123456789".contains(*c))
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
            for script in script_arguments(own, clean_script(own, protected)) {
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

/// Heads that never write on their own: Bronze read list, pipe filters, shell plumbing.
fn compound_reader(name: &str, args: &[String]) -> bool {
    // A `$(…)` split leaves a bare `$` line head; it is plumbing only without arguments.
    if name == "$" {
        return args.is_empty();
    }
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

/// First sub-command head (live text split at separators and grouping) that may write.
/// `git` reads only through `compound_git_reader`.
fn compound_writer(live: &str, protected: &[String]) -> Option<String> {
    let chars: Vec<char> = live.chars().collect();
    let split: String = chars
        .iter()
        .enumerate()
        .map(|(i, &c)| match c {
            // `2>&1` is a redirection; `&>`/`&>>` only at a word start, so `1&>` splits.
            '&' if i > 0 && matches!(chars[i - 1], '>' | '<') => ' ',
            '&' if chars.get(i + 1) == Some(&'>')
                && (i == 0
                    || matches!(
                        chars[i - 1],
                        ' ' | '\t' | '\n' | ';' | '|' | '(' | ')' | '{' | '}'
                    )) =>
            {
                ' '
            }
            ';' | '&' | '|' | '{' | '}' | '(' | ')' | '`' => '\n',
            _ => c,
        })
        .collect();
    for sub in split.lines() {
        let mut skip = false;
        let mut skip_is_target = false;
        let mut words: Vec<String> = Vec::new();
        for token in crate::shell_policy::tokenize_shell(sub) {
            if std::mem::take(&mut skip) {
                // An output redirect's separate target names Bronze just like an inline one.
                if std::mem::take(&mut skip_is_target)
                    && (path_hits_protected(&token, protected) || names_ancestor(&token, protected))
                {
                    return Some("redirect".to_string());
                }
                continue;
            }
            match redirect_op(&token) {
                Some((op, target)) => {
                    let output = !matches!(op, "<" | "<<" | "<<<");
                    if output
                        && !target.is_empty()
                        && (path_hits_protected(target, protected)
                            || names_ancestor(target, protected))
                    {
                        return Some("redirect".to_string());
                    }
                    skip = output && target.is_empty();
                    skip_is_target = skip;
                }
                None => words.push(token),
            }
        }
        let Some((idx, name)) = find_command_head(&words) else {
            continue;
        };
        let reader = if name == "git" {
            crate::bronze::bronze_git::compound_git_reader(sub, &words[idx..], protected)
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
    let mut chars = cmd.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => out.extend(chars.next().map(|(_, n)| n)),
            '\'' | '"' => {}
            // `$'...'` is ANSI-C quoting: its escaped `\'` is a quote character, not
            // a span, so the spelling must never re-open one for the checks downstream.
            '$' => match crate::shell_scan::ansi_c_span(cmd, i) {
                Some((body, end)) => {
                    out.push_str(&crate::shell_scan::ansi_c_neutral(body));
                    while chars.peek().is_some_and(|(j, _)| *j < end) {
                        chars.next();
                    }
                }
                None => out.push(c),
            },
            _ => out.push(c),
        }
    }
    out.chars()
        .map(|c| if "{}()`;&|\n".contains(c) { ' ' } else { c })
        .collect()
}

/// End of the quoted span opened at `open` (a quote byte index), honouring `\` in `"`.
fn quote_end(cmd: &str, open: usize) -> Option<usize> {
    let q = cmd.as_bytes()[open];
    let mut k = open + 1;
    while let Some(&b) = cmd.as_bytes().get(k) {
        if b == q {
            return Some(k);
        }
        k += if b == b'\\' && q == b'"' { 2 } else { 1 };
    }
    None
}

/// Language of a textual `<head> -flag … -c|-e` prefix: dash-flags only between head and
/// flag, and the word before the head must not be an option (`uv run --with python3 -c`).
fn textual_lang(before: &str, flag: &str) -> Option<Lang> {
    let mut words = before.split_whitespace().rev().peekable();
    while words.next_if(|w| w.starts_with('-')).is_some() {}
    let head = words
        .next()?
        .trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
    if words.next().is_some_and(|w| w.starts_with('-')) {
        return None;
    }
    let (lang, _) = interpreter(&[head.to_string()])?;
    ((lang == Lang::Python) == (flag == "-c")).then_some(lang)
}

/// `cmd` with each quoted `Clean` non-shell script blanked, so its `(6) / (3)` never reads
/// as shell. Works on the raw text, where nesting (`echo "$(python3 -c '…')"`) keeps quotes.
fn mask_clean_scripts(cmd: &str, protected: &[String]) -> String {
    let (mut out, mut from) = (String::new(), 0);
    let mut k = 0;
    while k < cmd.len() {
        // A multi-byte char has continuation bytes that must not be sliced through.
        if !cmd.is_char_boundary(k) {
            k += 1;
            continue;
        }
        let flag = ["--eval", "-c", "-e"]
            .into_iter()
            .find(|f| cmd[k..].starts_with(f) && (k == 0 || cmd.as_bytes()[k - 1] == b' '));
        // Only an unquoted flag can take a script: a closing quote after `-c` is not a `-c`.
        let (Some(flag), true) = (flag, in_shell_code(cmd, k)) else {
            k += 1;
            continue;
        };
        let after = cmd[k + flag.len()..].trim_start();
        let open = cmd.len() - after.len();
        let spaced = open > k + flag.len();
        let lang = textual_lang(&cmd[..k], if flag == "-c" { "-c" } else { "-e" });
        if let (true, true, Some(lang), Some(end)) = (
            spaced,
            after.starts_with(['\'', '"']),
            lang,
            (!after.is_empty()).then(|| quote_end(cmd, open)).flatten(),
        ) {
            let raw = &cmd[open + 1..end];
            // Only a double-quoted body escapes for the shell; inside '…' every byte is literal.
            let script = if cmd.as_bytes()[open] == b'"' {
                raw.replace("\\\"", "\"").replace("\\\\", "\\")
            } else {
                raw.to_string()
            };
            if script_names_protected(lang, &script, protected) == Verdict::Clean {
                out.push_str(&cmd[from..open + 1]);
                out.push(' ');
                from = end;
                k = end;
                continue;
            }
        }
        k += flag.len();
    }
    out.push_str(&cmd[from..]);
    out
}

fn compound_writer_deny(cmd: &str, protected: &[String], depth: usize) -> Option<HookDecision> {
    let masked = mask_clean_scripts(cmd, protected);
    let masked = mask_grep_patterns(&masked, &|w| {
        protected.iter().any(|p| segment_mentions_protected(w, p))
    });
    let cmd = masked.as_str();
    let live = crate::bronze_heredoc::live_text(cmd);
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
        for script in script_arguments(own, clean_script(own, protected)) {
            let script = script.trim_matches(['"', '\'']);
            if let Some(d) = compound_writer_deny(script, protected, depth + 1) {
                return Some(d);
            }
        }
    }
    None
}
