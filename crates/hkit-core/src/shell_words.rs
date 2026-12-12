//! POSIX-ish word splitting for one shell segment, split out of `shell_policy.rs`
//! for the 750-line cap.

/// Splits one segment into words. Quotes are dropped; a backslash escapes the next
/// char, except inside double quotes where only `"`, `\`, `$`, `` ` `` and newline are
/// escapable. That last rule keeps `"\x2e"` visible as an escape, not as `..`.
pub fn tokenize_shell(seg: &str) -> Vec<String> {
    let (mut tokens, mut cur) = (Vec::new(), String::new());
    let (mut in_single, mut in_double, mut escaped, mut had_token) = (false, false, false, false);
    let mut chars = seg.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if escaped {
            cur.push(ch);
            escaped = false;
            had_token = true;
            continue;
        }
        if ch == '\\' && !in_single {
            let dq_escape = in_double
                && chars
                    .peek()
                    .is_some_and(|&(_, n)| matches!(n, '"' | '\\' | '$' | '`' | '\n'));
            if in_double && !dq_escape {
                cur.push('\\');
                had_token = true;
                continue;
            }
            escaped = true;
            had_token = true;
            continue;
        }
        // `$'...'` is ANSI-C quoting: one word whose escapes never toggle a quote.
        if !in_single && !in_double {
            if let Some((body, end)) = crate::shell_scan::ansi_c_span(seg, i) {
                cur.push('$');
                cur.push_str(&crate::shell_scan::ansi_c_word(body));
                while chars.peek().is_some_and(|(j, _)| *j < end) {
                    chars.next();
                }
                had_token = true;
                continue;
            }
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
            if had_token || !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
                had_token = false;
            }
            continue;
        }
        cur.push(ch);
        had_token = true;
    }
    if had_token || !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}
