//! SPEC-H58: `os.path.join` is a marker only when a call can hide a protected path.
//! Split out of `bronze_script.rs` for the 750-line cap.

use super::path_piece;

/// A `MARKERS` entry that still hides a path: `os.path.join` is inert when every call
/// joins a bare name with safe relative components, and a temp base inerts env access.
pub(super) fn marker_hit(m: &str, script: &str, temp: bool, protected: &[String]) -> bool {
    if !script.contains(m) || (temp && matches!(m, "environ" | "getenv")) {
        return false;
    }
    m != "os.path.join" || !safe_join_script(script, protected)
}

/// `os.path.join(a, 'b.csv')` names no protected path: every argument is a bare name
/// or one safe relative literal, at least one is a literal, and no `..` appears.
fn safe_join_script(script: &str, protected: &[String]) -> bool {
    if script.contains("..") {
        return false;
    }
    let c: Vec<char> = script.chars().collect();
    let needle: Vec<char> = "os.path.join".chars().collect();
    let (mut i, mut seen) = (0, false);
    while i + needle.len() <= c.len() {
        if c[i..i + needle.len()] != needle[..] {
            i += 1;
            continue;
        }
        seen = true;
        let mut j = i + needle.len();
        while c.get(j) == Some(&' ') {
            j += 1;
        }
        if c.get(j) != Some(&'(') {
            return false;
        }
        let Some((args, end)) = join_args(&c, j + 1) else {
            return false;
        };
        if !args.iter().all(|a| join_arg_ok(a, protected))
            || !args.iter().any(|a| a.starts_with(['\'', '"']))
        {
            return false;
        }
        i = end;
    }
    seen
}

/// Top-level arguments of one call, from the char after `(`; returns the args and the
/// index after the closing `)`.
fn join_args(c: &[char], from: usize) -> Option<(Vec<String>, usize)> {
    let (mut args, mut cur, mut quote, mut depth) = (Vec::new(), String::new(), None, 0usize);
    for (k, &ch) in c.iter().enumerate().skip(from) {
        match (quote, ch) {
            (Some(_), _) if Some(ch) == quote => {
                quote = None;
                cur.push(ch);
            }
            (Some(_), _) => cur.push(ch),
            (None, '\'' | '"') => {
                quote = Some(ch);
                cur.push(ch);
            }
            (None, '(') => {
                depth += 1;
                cur.push(ch);
            }
            (None, ')') if depth == 0 => {
                args.push(cur.trim().to_string());
                return Some((args, k + 1));
            }
            (None, ')') => {
                depth -= 1;
                cur.push(ch);
            }
            (None, ',') if depth == 0 => {
                args.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    None
}

/// A bare name, or one quoted literal with no separator, `~`, `$` or protected
/// component. `'alti'`, `'/tmp'` and `'../x'` are none of those.
fn join_arg_ok(arg: &str, protected: &[String]) -> bool {
    if !arg.is_empty() && arg.chars().all(|ch| ch.is_alphanumeric() || ch == '_') {
        return true;
    }
    if arg.len() < 2 || !arg.starts_with(['\'', '"']) || !arg.ends_with(['\'', '"']) {
        return false;
    }
    let body = &arg[1..arg.len() - 1];
    // An empty literal joins a bare separator: `os.path.join(inp, '')` is `inp/`, so the
    // call names the protected directory itself instead of a safe child of it.
    if body.is_empty() {
        return false;
    }
    // A quote inside the argument is implicit concatenation (`'.' '.'` is `..` in python).
    !body.contains(['/', '\\', '~', '$', '\'', '"'])
        && !path_piece(body, protected)
        && !protected.iter().any(|p| {
            p.split(['/', '\\'])
                .any(|part| !part.is_empty() && part.trim().eq_ignore_ascii_case(body))
        })
}
