//! The two shell spans every Bronze text tracker must read the same way: a
//! word-boundary `#` comment and an ANSI-C `$'…'` body. Each tracker keeps its
//! own structure and output; none of them keeps its own copy of these rules.

/// The comment starting at `at`, when `#` there begins one (word boundary): the
/// index of its `\n`, of the closing backtick when `ticks`, else `cmd.len()`.
pub(crate) fn comment_end(bytes: &[u8], at: usize, ticks: bool) -> Option<usize> {
    if bytes.get(at) != Some(&b'#') || (at > 0 && !b" \t\n;&|(){}`".contains(&bytes[at - 1])) {
        return None;
    }
    Some(
        bytes[at + 1..]
            .iter()
            .position(|&b| b == b'\n' || (ticks && b == b'`'))
            .map_or(bytes.len(), |k| at + 1 + k),
    )
}

/// Raw body of the ANSI-C `$'…'` span whose `$` is at `at`, and the index one past
/// its closing quote. `\` escapes the next byte, so `\'` never closes the span.
/// `None` when `at` is not an opener or the span never closes.
pub(crate) fn ansi_c_span(cmd: &str, at: usize) -> Option<(&str, usize)> {
    let bytes = cmd.as_bytes();
    if bytes.get(at) != Some(&b'$') || bytes.get(at + 1) != Some(&b'\'') {
        return None;
    }
    let (start, mut i) = (at + 2, at + 2);
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\\' => i += 2,
            b'\'' => return Some((&cmd[start..i], i + 1)),
            _ => i += 1,
        }
    }
    None
}

/// `$'…'` content as the word bash builds it: an escape keeps its escaped char.
pub(crate) fn ansi_c_word(body: &str) -> String {
    let mut out = String::new();
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            out.extend(chars.next());
        } else {
            out.push(c);
        }
    }
    out
}

/// `ansi_c_word` with quotes neutralized: the span is already closed, so its
/// literal quote characters must never open one for a tracker reading the result.
pub(crate) fn ansi_c_neutral(body: &str) -> String {
    ansi_c_word(body)
        .chars()
        .map(|c| if matches!(c, '\'' | '"') { '_' } else { c })
        .collect()
}

/// In a bounded `for` retry loop only a sleep at least this long counts as a
/// watch/polling loop; shorter ones are readiness pauses.
pub(crate) const FOR_WATCH_SLEEP_SECS: f64 = 2.0;

/// Parse the duration argument following a `sleep` command head (`1`, `0.5`, `2s`, `1m`).
pub(crate) fn sleep_arg_secs(tokens: &[String], head: usize) -> Option<f64> {
    let raw = tokens.get(head + 1)?;
    let (digits, mult) = match raw.as_bytes().last() {
        Some(b'm') => (&raw[..raw.len() - 1], 60.0),
        Some(b'h') => (&raw[..raw.len() - 1], 3600.0),
        Some(b'd') => (&raw[..raw.len() - 1], 86400.0),
        Some(b's') => (&raw[..raw.len() - 1], 1.0),
        _ => (raw.as_str(), 1.0),
    };
    digits.parse::<f64>().ok().map(|v| v * mult)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comment_needs_a_word_start_and_ends_at_its_line() {
        let b = b"x#y # z\nnext";
        assert_eq!(comment_end(b, 1, false), None);
        assert_eq!(comment_end(b, 4, false), Some(7));
        assert_eq!(comment_end(b, 4, true), Some(7));
        assert_eq!(comment_end(b"`# \n`", 1, false), Some(3));
        assert_eq!(comment_end(b"`# x`", 1, true), Some(4));
        assert_eq!(comment_end(b"`# x`", 1, false), Some(5));
        assert_eq!(comment_end(b"# tail", 0, false), Some(6));
    }

    #[test]
    fn ansi_c_span_honours_escaped_quotes() {
        assert_eq!(ansi_c_span("$'a'", 0), Some(("a", 4)));
        assert_eq!(ansi_c_span("$'\\''", 0), Some(("\\'", 5)));
        assert_eq!(ansi_c_span("$\"a\"", 0), None);
        assert_eq!(ansi_c_span("$'a", 0), None);
        assert_eq!(ansi_c_word("\\'"), "'");
        assert_eq!(ansi_c_neutral("\\'"), "_");
    }
}
