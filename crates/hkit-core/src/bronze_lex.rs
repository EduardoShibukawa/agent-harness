//! Sans-IO lexing helpers for the closed Bronze shell check.

#[derive(Debug, Default)]
pub(crate) struct LexToken {
    pub text: String,
    pub quoted: Vec<bool>,
    pub single: Vec<bool>,
    pub escaped: Vec<bool>,
}

pub(crate) struct LexedSegment {
    pub tokens: Vec<LexToken>,
    pub plain: bool,
}

fn push_char(token: &mut LexToken, ch: char, quoted: bool, single: bool, escaped: bool) {
    token.text.push(ch);
    token.quoted.push(quoted);
    token.single.push(single);
    token.escaped.push(escaped);
}

pub(crate) fn lex_segment(segment: &str) -> LexedSegment {
    let (mut tokens, mut cur) = (Vec::new(), LexToken::default());
    let (mut in_single, mut in_double, mut escaped, mut had_token) = (false, false, false, false);
    for ch in segment.chars() {
        if escaped {
            push_char(&mut cur, ch, in_double, false, true);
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
            if had_token || !cur.text.is_empty() {
                tokens.push(std::mem::take(&mut cur));
                had_token = false;
            }
            continue;
        }
        push_char(&mut cur, ch, in_single || in_double, in_single, false);
        had_token = true;
    }
    if had_token || !cur.text.is_empty() {
        tokens.push(cur);
    }
    let plain = !in_single && !in_double && !escaped && tokens_are_plain(&tokens);
    LexedSegment { tokens, plain }
}

fn fd_redirect(text: &str) -> bool {
    let Some((head, tail)) = text.split_once(">&") else {
        return false;
    };
    head.chars().all(|c| c.is_ascii_digit())
        && !tail.is_empty()
        && (tail == "-" || tail.chars().all(|c| c.is_ascii_digit()))
}

fn tokens_are_plain(tokens: &[LexToken]) -> bool {
    tokens.iter().all(|token| {
        let op_len = unquoted_redirect(token).map(|(_, rest)| token.text.len() - rest.len());
        token
            .text
            .chars()
            .zip(token.quoted.iter().copied())
            .enumerate()
            .all(|(i, (ch, quoted))| {
                let literal = !quoted && !token.escaped[i];
                match ch {
                    '$' | '`' if !token.single[i] && !token.escaped[i] => false,
                    '(' | ')' | '{' | '}' if literal => false,
                    '#' if literal && i == 0 => false,
                    '&' if literal && !fd_redirect(&token.text) => false,
                    '<' | '>' if literal && op_len.is_none_or(|n| i >= n) => false,
                    _ => true,
                }
            })
    })
}

pub(crate) fn redirect_op(text: &str) -> Option<(&str, &str)> {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let rest = &text[digits..];
    // `&>`/`&>>` are redirects only without a leading fd number (`1&>` is not).
    if digits == 0 {
        for op in ["&>>", "&>"] {
            if let Some(after) = rest.strip_prefix(op) {
                return Some((op, after));
            }
        }
    }
    for op in ["<<<", "<<", ">>", ">|", ">&", "<>", ">", "<"] {
        if let Some(after) = rest.strip_prefix(op) {
            return Some((op, after));
        }
    }
    None
}

/// True when byte `at` of `cmd` is unquoted shell code. Quotes, escapes and `$(...)`/
/// backtick substitutions (which restart quoting, even inside `"…"`) are tracked, so a
/// closing quote can never be read as an opening one.
pub(crate) fn in_shell_code(cmd: &str, at: usize) -> bool {
    const SINGLE: u8 = b'\'';
    const DOUBLE: u8 = b'"';
    const TICK: u8 = b'`';
    const PAREN: u8 = b'(';
    let bytes = cmd.as_bytes();
    let mut stack: Vec<u8> = vec![0];
    // Per open `case`: a `)` may end a pattern (`case x in a)`) instead of closing `$(`.
    let mut patterns: Vec<bool> = Vec::new();
    let mut i = 0;
    while i < at {
        let top = *stack.last().unwrap_or(&0);
        if top == SINGLE {
            if bytes[i] == SINGLE {
                stack.pop();
            }
            i += 1;
            continue;
        }
        // A `#` at a word boundary starts a comment: no quote inside it counts.
        // In backticks the closing backtick still ends the substitution.
        if matches!(top, 0 | PAREN | TICK)
            && bytes[i] == b'#'
            && (i == 0
                || matches!(
                    bytes[i - 1],
                    b' ' | b'\t' | b'\n' | b';' | b'&' | b'|' | b'(' | b')' | b'{' | b'}' | b'`'
                ))
        {
            // A comment that still covers `at` (or never ends) hides it: not shell code.
            match bytes[i..]
                .iter()
                .position(|&b| b == b'\n' || (top == TICK && b == TICK))
            {
                Some(k) if i + k < at => i += k,
                _ => return false,
            }
            continue;
        }
        // Words drive `case`/`in`/`esac`: a pattern's `)` is not a group close.
        let word_start = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if matches!(top, 0 | PAREN | TICK) && bytes[i].is_ascii_alphabetic() && word_start {
            let end = i + bytes[i..]
                .iter()
                .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
                .count();
            match &bytes[i..end] {
                b"case" => patterns.push(false),
                b"in" => {
                    if let Some(pattern) = patterns.last_mut() {
                        *pattern = true;
                    }
                }
                b"esac" => {
                    patterns.pop();
                }
                _ => {}
            }
            i = end;
            continue;
        }
        match bytes[i] {
            b';' if matches!(bytes.get(i + 1), Some(b';') | Some(b'&')) => {
                if let Some(pattern) = patterns.last_mut() {
                    *pattern = true;
                }
                i += 2;
            }
            b'\\' => i += 2,
            SINGLE | DOUBLE => {
                // Inside `"…"` a `'` is literal and only `"` closes the quote.
                if top == DOUBLE {
                    if bytes[i] == DOUBLE {
                        stack.pop();
                    }
                } else {
                    stack.push(bytes[i]);
                }
                i += 1;
            }
            b'$' if top != TICK && bytes.get(i + 1) == Some(&PAREN) => {
                stack.push(PAREN);
                i += 2;
            }
            TICK if top == TICK => {
                stack.pop();
                i += 1;
            }
            TICK => {
                stack.push(TICK);
                i += 1;
            }
            // An inner subshell/arithmetic `(` must not close the outer `$(` on its `)`.
            b'(' if top == PAREN => {
                stack.push(PAREN);
                i += 1;
            }
            b')' if top == PAREN => {
                if patterns.last() == Some(&true) {
                    if let Some(pattern) = patterns.last_mut() {
                        *pattern = false;
                    }
                } else {
                    stack.pop();
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    stack.last() == Some(&0) || stack.last() == Some(&PAREN)
}

/// The redirect prefix only counts when its digits and operator are unquoted.
pub(crate) fn unquoted_redirect(token: &LexToken) -> Option<(&str, &str)> {
    let (op, rest) = redirect_op(&token.text)?;
    let n = token.text.len() - rest.len();
    (0..n)
        .all(|i| !token.quoted[i] && !token.escaped[i])
        .then_some((op, rest))
}

pub(crate) fn collapse(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for component in path.split('/') {
        if component.is_empty() || component == "." {
            continue;
        }
        if component == ".." {
            if parts.last().is_some_and(|last| *last != "..") {
                parts.pop();
            } else if !absolute {
                parts.push("..");
            }
        } else {
            parts.push(component);
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

/// Bash home spellings (`~/`, `~name/`, `$HOME/`, `${HOME}/`) of a protected root
/// under `/Users/<name>/` or `/home/<name>/`; empty for any other root. Never reads the env.
pub(crate) fn home_spellings(root: &str) -> Vec<String> {
    let Some(home) = home_of(root) else {
        return Vec::new();
    };
    home_forms(home)
        .iter()
        .map(|form| format!("{form}{}", &root[home.len()..]))
        .collect()
}

/// `/Users/<name>` or `/home/<name>` when `root` lies strictly below it.
pub(crate) fn home_of(root: &str) -> Option<&str> {
    let tail = root
        .strip_prefix("/Users/")
        .or_else(|| root.strip_prefix("/home/"))?;
    let (name, rest) = tail.split_once('/')?;
    if name.is_empty() || rest.is_empty() {
        return None;
    }
    Some(&root[..root.len() - tail.len() + name.len()])
}

fn home_forms(home: &str) -> [String; 4] {
    let name = home.rsplit('/').next().unwrap_or_default();
    [
        "~".to_string(),
        format!("~{name}"),
        "$HOME".into(),
        "${HOME}".into(),
    ]
}

/// Rewrites a leading home spelling (`~`, `~name`, `$HOME`, `${HOME}`) to `home`.
pub(crate) fn expand_home(text: &str, home: &str) -> Option<String> {
    home_forms(home).iter().find_map(|form| {
        let rest = text.strip_prefix(form.as_str())?;
        (rest.is_empty() || rest.starts_with('/')).then(|| format!("{home}{rest}"))
    })
}

/// Literal prefix before the first `*`, `?`, `[` or `{` (`${` is a variable); None without one.
pub(crate) fn glob_prefix(token: &str) -> Option<&str> {
    let mut prev = ' ';
    for (i, ch) in token.char_indices() {
        if matches!(ch, '*' | '?' | '[') || (ch == '{' && prev != '$') {
            return Some(&token[..i]);
        }
        prev = ch;
    }
    None
}

pub(crate) fn token_suffixes(token: &str) -> Vec<&str> {
    let mut suffixes = vec![token];
    for (byte, ch) in token.char_indices() {
        if ch == '/' {
            suffixes.push(&token[byte..]);
        }
        if !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' || ch == '-') {
            let next = byte + ch.len_utf8();
            if next < token.len() {
                suffixes.push(&token[next..]);
            }
        }
    }
    suffixes
}

fn path_components(path: &str) -> Vec<&str> {
    path.split('/').filter(|c| !c.is_empty()).collect()
}

/// `text` (home spellings expanded against the root's home, then collapsed) is `/`
/// or a whole-component proper prefix of the absolute `root`.
pub(crate) fn ancestor_of_root(text: &str, root: &str) -> bool {
    let abs = if text.starts_with('/') {
        text.to_string()
    } else if let Some(expanded) = home_of(root).and_then(|home| expand_home(text, home)) {
        expanded
    } else {
        return false;
    };
    let abs = collapse(&abs);
    abs == "/"
        || root
            .strip_prefix(abs.as_str())
            .is_some_and(|rest| rest.starts_with('/'))
}

/// The trailing components of `text` equal a proper leading part of the relative `entry`.
pub(crate) fn ancestor_of_entry(text: &str, entry: &str) -> bool {
    let collapsed = collapse(text);
    let (have, want) = (path_components(&collapsed), path_components(entry));
    (1..want.len()).any(|k| have.len() >= k && have[have.len() - k..] == want[..k])
}

const BRACE_CAP: usize = 256;

/// Bash `{a,b}` alternatives; `${…}` and comma-less groups stay literal.
pub(crate) fn expand_braces(text: &str, out: &mut Vec<String>) {
    if out.len() >= BRACE_CAP {
        return;
    }
    let chars: Vec<char> = text.chars().collect();
    for (open, &ch) in chars.iter().enumerate() {
        if ch != '{' || (open > 0 && chars[open - 1] == '$') {
            continue;
        }
        let (mut depth, mut commas) = (0, vec![open]);
        for (i, &c) in chars.iter().enumerate().skip(open) {
            match c {
                '{' => depth += 1,
                ',' if depth == 1 => commas.push(i),
                '}' => {
                    depth -= 1;
                    if depth == 0 && commas.len() > 1 {
                        commas.push(i);
                        let head: String = chars[..open].iter().collect();
                        let tail: String = chars[i + 1..].iter().collect();
                        for pair in commas.windows(2) {
                            let alt: String = chars[pair[0] + 1..pair[1]].iter().collect();
                            expand_braces(&format!("{head}{alt}{tail}"), out);
                        }
                        return;
                    }
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    out.push(text.to_string());
}

/// Minimal fnmatch over one path component: `*` (also a leading dot), `?`, `[…]`.
fn fnmatch(pattern: &[char], text: &[char]) -> bool {
    let Some((&first, rest)) = pattern.split_first() else {
        return text.is_empty();
    };
    match first {
        '*' => (0..=text.len()).any(|skip| fnmatch(rest, &text[skip..])),
        '?' => !text.is_empty() && fnmatch(rest, &text[1..]),
        '[' => match (text.first(), class_end(rest)) {
            (Some(&c), Some(end)) => {
                class_has(&rest[..end], c) && fnmatch(&rest[end + 1..], &text[1..])
            }
            (None, Some(_)) => false,
            (_, None) => text.first() == Some(&'[') && fnmatch(rest, &text[1..]),
        },
        lit => text.first() == Some(&lit) && fnmatch(rest, &text[1..]),
    }
}

/// Index of the `]` closing a class body (a leading `!`/`^` and one leading `]` are body).
fn class_end(body: &[char]) -> Option<usize> {
    let start = usize::from(matches!(body.first(), Some('!' | '^')));
    let start = start + usize::from(body.get(start) == Some(&']'));
    body.iter()
        .skip(start)
        .position(|&c| c == ']')
        .map(|i| i + start)
}

fn class_has(body: &[char], c: char) -> bool {
    let negated = matches!(body.first(), Some('!' | '^'));
    let items = &body[usize::from(negated)..];
    let mut hit = false;
    let mut i = 0;
    while i < items.len() {
        if items.get(i + 1) == Some(&'-') && i + 2 < items.len() {
            hit |= (items[i]..=items[i + 2]).contains(&c);
            i += 3;
        } else {
            hit |= items[i] == c;
            i += 1;
        }
    }
    hit != negated
}

fn comp_matches(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    fnmatch(&p, &t)
}

/// A glob/brace token names a relative protected `entry` when a window of its
/// components fnmatches the entry (or a leading part of it when the window ends
/// the token). A window of only wildcards never counts (`build/*`).
pub(crate) fn glob_names_entry(token: &str, entry: &str) -> bool {
    if !token.contains(['*', '?', '[', '{']) {
        return false;
    }
    let want = path_components(entry);
    let mut variants = Vec::new();
    expand_braces(token, &mut variants);
    if variants.len() >= BRACE_CAP {
        return true;
    }
    variants.iter().any(|variant| {
        let have = path_components(variant);
        (1..=want.len()).any(|k| {
            let ends = if k == want.len() {
                0..=have.len().saturating_sub(k)
            } else {
                have.len().saturating_sub(k)..=have.len().saturating_sub(k)
            };
            have.len() >= k
                && ends.into_iter().any(|start| {
                    let window = &have[start..start + k];
                    window
                        .iter()
                        .any(|c| c.chars().any(|ch| !matches!(ch, '*' | '?' | '[' | ']')))
                        && window
                            .iter()
                            .zip(&want[..k])
                            .all(|(p, t)| comp_matches(p, t))
                })
        })
    })
}

const GREP_FLAG_LETTERS: &str = "aEFGHIJLPRTUZVbchilnoqrsvwxyz0123456789";
const GREP_LONG_FLAGS: &[&str] = &[
    "recursive",
    "dereference-recursive",
    "ignore-case",
    "no-ignore-case",
    "invert-match",
    "word-regexp",
    "line-regexp",
    "count",
    "files-with-matches",
    "files-without-match",
    "only-matching",
    "quiet",
    "silent",
    "no-messages",
    "line-number",
    "with-filename",
    "no-filename",
    "text",
    "null",
    "extended-regexp",
    "fixed-strings",
    "basic-regexp",
    "perl-regexp",
    "byte-offset",
    "initial-tab",
    "null-data",
    "line-buffered",
];

/// Indices into `args` (the words after `grep`) of the pattern operand(s): every `-e` /
/// `--regexp=` value, else the first positional. `-f FILE` values and file operands are paths.
/// An unknown flag before the first positional may take a value, so no positional is exempt.
pub(crate) fn grep_pattern_operands(args: &[String]) -> Vec<usize> {
    let (mut out, mut first, mut explicit, mut unsure, mut i) = (vec![], None, false, false, 0);
    let mut after_dd = false;
    while i < args.len() {
        let a = args[i].as_str();
        // Redirections stay redirections after `--`; only their targets are not patterns.
        if let Some((_, rest)) = redirect_op(a) {
            i += 1 + usize::from(rest.is_empty());
            continue;
        }
        if !after_dd && a == "--" {
            after_dd = true;
            i += 1;
            continue;
        }
        if after_dd {
            first = first.or((!unsure).then_some(i));
            i += 1;
            continue;
        }
        if let Some(long) = a.strip_prefix("--") {
            let name = long.split('=').next().unwrap_or(long);
            let value = long.contains('=');
            match name {
                "regexp" if value => {
                    explicit = true;
                    out.push(i);
                }
                "regexp" => {
                    explicit = true;
                    out.extend((i + 1 < args.len()).then_some(i + 1));
                    i += 1;
                }
                "file" => {
                    explicit = true;
                    i += usize::from(!value);
                }
                _ if GREP_LONG_FLAGS.contains(&name) => {}
                _ => unsure |= first.is_none(),
            }
        } else if a.starts_with('-') && a.len() > 1 {
            let body = &a[1..];
            let found = body
                .find(|c: char| !GREP_FLAG_LETTERS.contains(c))
                .map(|p| (body.as_bytes()[p], p));
            let tail = |p: usize| usize::from(p + 1 == body.len());
            match found {
                None => {}
                Some((b'e', p)) => {
                    explicit = true;
                    if tail(p) == 1 {
                        out.extend((i + 1 < args.len()).then_some(i + 1));
                    } else {
                        out.push(i);
                    }
                    i += tail(p);
                }
                Some((b'f', p)) => {
                    explicit = true;
                    i += tail(p);
                }
                Some((b'm' | b'A' | b'B' | b'C' | b'd' | b'D', p)) => {
                    unsure |= first.is_none();
                    i += tail(p);
                }
                Some(_) => unsure |= first.is_none(),
            }
        } else {
            first = first.or((!unsure).then_some(i));
        }
        i += 1;
    }
    if explicit {
        out
    } else {
        first.into_iter().collect()
    }
}

type Word = (usize, usize, String);

/// Close the current sub-command: record the span of each `grep` pattern word.
fn end_sub(words: &mut Vec<Word>, spans: &mut Vec<(usize, usize)>, keep: &dyn Fn(&str) -> bool) {
    let texts: Vec<String> = words.iter().map(|w| w.2.clone()).collect();
    if let Some((h, "grep")) = crate::shell_policy::find_command_head(&texts) {
        for k in grep_pattern_operands(&texts[h + 1..]) {
            let w = &words[h + 1 + k];
            if !keep(&w.2) {
                spans.push((w.0, w.1));
            }
        }
    }
    words.clear();
}

/// `cmd` with each `grep` pattern word replaced by `PATTERN` (a regex is not a path or glob).
/// Sub-commands split on unquoted `|`, `;`, `&`, newlines, grouping, `$(` and backticks, with
/// quotes nesting. A word for which `keep` holds (a literal protected mention) stays.
pub(crate) fn mask_grep_patterns(cmd: &str, keep: &dyn Fn(&str) -> bool) -> String {
    let (mut stack, mut words, mut spans) = (Vec::<u8>::new(), Vec::<Word>::new(), vec![]);
    let mut cur: Option<(usize, String)> = None;
    let mut chars = cmd.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let next = chars.peek().map(|&(_, n)| n);
        let top = stack.last().copied();
        let in_dq = top == Some(b'"');
        let split = |cur: &mut Option<(usize, String)>, words: &mut Vec<Word>| {
            if let Some((start, text)) = cur.take() {
                words.push((start, at, text));
            }
        };
        if top == Some(b'\'') {
            if c == '\'' {
                stack.pop();
            } else if let Some(w) = cur.as_mut() {
                w.1.push(c);
            }
        } else if c == '\\' {
            let w = cur.get_or_insert((at, String::new()));
            w.1.extend(chars.next().map(|(_, n)| n));
        } else if in_dq && c == '"' {
            stack.pop();
        } else if (c == '$' && next == Some('(')) || (c == '`' && top != Some(b'`')) {
            if c == '$' {
                chars.next();
            }
            split(&mut cur, &mut words);
            end_sub(&mut words, &mut spans, keep);
            stack.push(if c == '$' { b'(' } else { b'`' });
        } else if in_dq {
            cur.get_or_insert((at, String::new())).1.push(c);
        } else if c == '\'' || c == '"' {
            cur.get_or_insert((at, String::new()));
            stack.push(c as u8);
        } else if c == ' ' || c == '\t' {
            split(&mut cur, &mut words);
        } else if (c == '&' && next == Some('>') && cur.is_none())
            || (matches!(c, '<' | '>') && next == Some('&'))
        {
            cur.get_or_insert((at, String::new())).1.push(c);
        } else if matches!(c, ';' | '&' | '|' | '\n' | '(' | ')' | '{' | '}' | '`') {
            split(&mut cur, &mut words);
            end_sub(&mut words, &mut spans, keep);
            match c {
                '(' => stack.push(b'('),
                ')' if top == Some(b'(') => {
                    stack.pop();
                }
                '`' => {
                    stack.pop();
                }
                _ => {}
            }
        } else {
            cur.get_or_insert((at, String::new())).1.push(c);
        }
    }
    if let Some((start, text)) = cur.take() {
        words.push((start, cmd.len(), text));
    }
    end_sub(&mut words, &mut spans, keep);
    let (mut out, mut from) = (String::new(), 0);
    for (s, e) in spans {
        out.push_str(&cmd[from..s]);
        out.push_str("PATTERN");
        from = e;
    }
    out.push_str(&cmd[from..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn grep_double_dash_skips_redirections_only() {
        assert_eq!(
            grep_pattern_operands(&args(&["--", ">[o]pencode.db", "/tmp/x"])),
            vec![2]
        );
        assert_eq!(
            grep_pattern_operands(&args(&["--", "pattern", "/tmp/f"])),
            vec![1]
        );
        assert_eq!(
            grep_pattern_operands(&args(&["-e", "x", "--", ">[o]pencode.db"])),
            vec![1]
        );
        assert_eq!(
            grep_pattern_operands(&args(&["--", ">/tmp/out"])),
            Vec::<usize>::new()
        );
    }

    #[test]
    fn amp_redirects_need_no_fd_number() {
        assert_eq!(redirect_op("&>out"), Some(("&>", "out")));
        assert_eq!(redirect_op("&>>out"), Some(("&>>", "out")));
        assert_eq!(redirect_op("1&>out"), None);
    }

    #[test]
    fn shell_code_tracking_restarts_quoting_in_substitutions() {
        let cmd = r#"echo "$(echo "python3 -c " ; rm -rf / ; echo "x")""#;
        assert!(cmd
            .find("python3 -c ")
            .is_some_and(|i| !in_shell_code(cmd, i + "python3 ".len())));
        let inner = r#"echo "$(python3 -c 'x')""#;
        assert!(inner.find("-c").is_some_and(|i| in_shell_code(inner, i)));
        assert!(!in_shell_code("echo 'a -c b'", 8));
    }

    #[test]
    fn and_and_is_not_a_grep_pattern() {
        let keep = |_w: &str| false;
        assert_eq!(
            mask_grep_patterns("{ grep && echo; }", &keep),
            "{ grep && echo; }"
        );
    }
}
