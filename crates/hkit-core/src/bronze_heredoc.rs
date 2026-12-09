//! Owned heredoc extractor (SPEC-H43 R2/R2b): drops inert bodies from the shell text that the
//! Bronze checks read, and judges interpreter bodies with the non-shell scanner.
//! `strip_inert_heredoc` stays as is (frozen); this walks every line with a shell-state stack.

use crate::bronze_names::interpreter;
use crate::bronze_script::{protected_trigger, script_names_protected, Trigger, Verdict};
use crate::shell_policy::{
    find_command_head, scan_operator_line, split_shell_segments, tokenize_shell,
};

#[derive(Clone, Copy, PartialEq)]
enum Open {
    Paren,
    Brace,
    DollarParen,
    Single,
    Double,
    Ansi,
    Tick,
}

/// Result of scanning one line from a balanced state.
struct LineScan {
    balanced: bool,
    heredoc: bool,
}

/// Walk `line` with an empty stack; report whether it ends balanced and whether it holds an
/// unquoted `<<` (not `<<<`). Any stray closer or `<<` inside a group counts as unbalanced.
fn scan_line(line: &str) -> LineScan {
    let b = line.as_bytes();
    let (mut stack, mut heredoc, mut broken, mut i) = (Vec::<Open>::new(), false, false, 0);
    while i < b.len() {
        let c = b[i];
        let next = b.get(i + 1).copied();
        match stack.last().copied() {
            Some(Open::Single) => {
                if c == b'\'' {
                    stack.pop();
                }
            }
            Some(Open::Ansi) | Some(Open::Double) => {
                let top = stack.last().copied();
                if c == b'\\' {
                    i += 1;
                } else if (top == Some(Open::Ansi) && c == b'\'')
                    || (top == Some(Open::Double) && c == b'"')
                {
                    stack.pop();
                } else if top == Some(Open::Double) && c == b'$' && next == Some(b'(') {
                    stack.push(Open::DollarParen);
                    i += 1;
                } else if top == Some(Open::Double) && c == b'`' {
                    stack.push(Open::Tick);
                }
            }
            top => {
                let word_start =
                    i == 0 || matches!(b[i - 1], b' ' | b'\t' | b';' | b'&' | b'|' | b'(');
                match c {
                    b'\\' => i += 1,
                    b'#' if word_start => break,
                    b'\'' => stack.push(Open::Single),
                    b'"' => stack.push(Open::Double),
                    b'`' if top == Some(Open::Tick) => {
                        stack.pop();
                    }
                    b'`' => stack.push(Open::Tick),
                    b'$' if next == Some(b'(') => {
                        stack.push(Open::DollarParen);
                        i += 1;
                    }
                    b'$' if next == Some(b'\'') => {
                        stack.push(Open::Ansi);
                        i += 1;
                    }
                    b'(' => stack.push(Open::Paren),
                    b')' if matches!(top, Some(Open::Paren | Open::DollarParen)) => {
                        stack.pop();
                    }
                    b'{' => stack.push(Open::Brace),
                    b'}' if top == Some(Open::Brace) => {
                        stack.pop();
                    }
                    b')' | b'}' => broken = true,
                    b'<' if next == Some(b'<') => {
                        if b.get(i + 2) == Some(&b'<') {
                            i += 2;
                        } else {
                            broken |= top.is_some();
                            heredoc = true;
                            i += 1;
                        }
                    }
                    _ => {}
                }
            }
        }
        i += 1;
    }
    LineScan {
        balanced: stack.is_empty() && !broken && !line.ends_with('\\'),
        heredoc,
    }
}

enum Consumer {
    Sink,
    Script(crate::bronze_script::Lang),
    Other,
}

/// What consumes the heredoc: the one segment that holds the `<<` operator.
fn consumer(operator: &str) -> Consumer {
    let segments = split_shell_segments(operator);
    let mut holders = segments.iter().filter(|s| s.contains("<<"));
    let (Some(seg), None) = (holders.next(), holders.next()) else {
        return Consumer::Other;
    };
    let tokens = tokenize_shell(seg);
    let Some((idx, head)) = find_command_head(&tokens) else {
        return Consumer::Other;
    };
    let next = tokens.get(idx + 1).map(String::as_str);
    let sink = matches!(head, "cat" | "tee")
        || head == "gh" && matches!(next, Some("pr" | "issue"))
        || head == "git" && next == Some("commit");
    if sink {
        Consumer::Sink
    } else if let Some((lang, _)) = interpreter(&tokens[idx..]) {
        Consumer::Script(lang)
    } else {
        Consumer::Other
    }
}

/// The command text the Bronze checks read, with each qualifying inert body removed; `true`
/// when a non-shell interpreter body names a protected path. Extraction stops at the first
/// unbalanced construct or non-qualifying `<<`: the rest stays verbatim.
pub(crate) fn extract_heredocs(cmd: &str, protected: &[String]) -> (String, Option<Trigger>) {
    let lines: Vec<&str> = cmd.split('\n').collect();
    let mut out: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let plain = line.strip_suffix('\r').unwrap_or(line);
        let scan = scan_line(plain);
        let qualified = scan
            .balanced
            .then(|| scan.heredoc.then(|| scan_operator_line(plain)).flatten())
            .flatten();
        let Some((word, tabs)) = qualified else {
            if !scan.balanced || scan.heredoc {
                out.extend(&lines[i..]);
                break;
            }
            out.push(line);
            i += 1;
            continue;
        };
        let closes = |l: &str| {
            let l = l.strip_suffix('\r').unwrap_or(l);
            (if tabs { l.trim_start_matches('\t') } else { l }) == word
        };
        let Some(end) = (i + 1..lines.len()).find(|&j| closes(lines[j])) else {
            out.extend(&lines[i..]);
            break;
        };
        out.push(line);
        let drop_body = match consumer(plain) {
            Consumer::Sink => true,
            Consumer::Script(lang) => {
                let body = lines[i + 1..end].join("\n");
                match script_names_protected(lang, &body, protected) {
                    Verdict::Protected => {
                        return (
                            String::new(),
                            protected_trigger(lang, &body, protected).or(Some(Trigger::Literal)),
                        )
                    }
                    Verdict::Clean => true,
                    Verdict::Unsure => false,
                }
            }
            Consumer::Other => false,
        };
        if !drop_body {
            out.extend(&lines[i + 1..=end]);
        }
        i = end + 1;
    }
    (out.join("\n"), None)
}

/// What bash would still execute: single-quoted spans vanish; inside double quotes only
/// `$(...)` and backtick spans stay.
pub(crate) fn live_text(cmd: &str) -> String {
    enum Q {
        Dq,
        Sub,
        Tick,
    }
    let (mut stack, mut out) = (Vec::new(), String::new());
    let mut chars = cmd.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let dq = matches!(stack.last(), Some(Q::Dq));
        let next = chars.peek().map(|(_, n)| *n);
        match c {
            '\\' => {
                chars.next();
                out.push(' ');
            }
            // `$'...'` is ANSI-C quoting: its content is live, but only unquoted:
            // inside `"..."` it is a literal `$` and `'`.
            '$' => match crate::shell_scan::ansi_c_span(cmd, i).filter(|_| !dq) {
                Some((body, end)) => {
                    out.push_str(&crate::shell_scan::ansi_c_word(body));
                    while chars.peek().is_some_and(|(j, _)| *j < end) {
                        chars.next();
                    }
                }
                None if next == Some('(') => {
                    chars.next();
                    stack.push(Q::Sub);
                    out.push_str("$(");
                }
                None if dq => {}
                None => out.push(c),
            },
            '"' if dq => {
                stack.pop();
            }
            '"' => {
                stack.push(Q::Dq);
                out.push(' ');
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
                // A word-joined span (`>'open'code.db`, `~/.cl'a'ude`) is part of one word,
                // so its content stays live; a standalone `'...'` is inert text.
                let delim = |c: char| " \t\n;&|(){}<>`".contains(c);
                let glued = out.chars().last().is_some_and(|p| !delim(p));
                let start = out.len();
                let mut closed = false;
                for (_, n) in chars.by_ref() {
                    if n == '\'' {
                        closed = true;
                        break;
                    }
                    out.push(n);
                }
                let joins = glued || chars.peek().is_some_and(|(_, n)| !delim(*n));
                let kept: String = out[start..]
                    .chars()
                    .map(|c| if delim(c) { '_' } else { c })
                    .collect();
                out.truncate(start);
                if closed && joins {
                    out.push_str(&kept);
                } else {
                    out.push(' ');
                }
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
