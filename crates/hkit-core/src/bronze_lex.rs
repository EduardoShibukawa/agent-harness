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
    let tail = root
        .strip_prefix("/Users/")
        .or_else(|| root.strip_prefix("/home/"));
    let Some((name, rest)) = tail.and_then(|t| t.split_once('/')) else {
        return Vec::new();
    };
    if name.is_empty() || rest.is_empty() {
        return Vec::new();
    }
    [
        "~".to_string(),
        format!("~{name}"),
        "$HOME".into(),
        "${HOME}".into(),
    ]
    .iter()
    .map(|home| format!("{home}/{rest}"))
    .collect()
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
