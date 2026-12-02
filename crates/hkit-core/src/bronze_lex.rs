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
    for op in ["<<<", "<<", ">>", ">|", ">&", "<>", ">", "<"] {
        if let Some(after) = rest.strip_prefix(op) {
            return Some((op, after));
        }
    }
    None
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
