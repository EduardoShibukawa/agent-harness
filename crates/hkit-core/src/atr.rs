//! Sans-IO ATR gate parsing: table rows, document ids and test citations.

use crate::contract::{get_str, parse_frontmatter};

/// True for `ATR-` followed by ASCII uppercase letters and digits only.
fn is_gate_id(token: &str) -> bool {
    let Some(rest) = token.strip_prefix("ATR-") else {
        return false;
    };
    let letters = rest.bytes().take_while(|b| b.is_ascii_uppercase()).count();
    let digits = rest[letters..]
        .bytes()
        .take_while(|b| b.is_ascii_digit())
        .count();
    letters > 0 && digits > 0 && letters + digits == rest.len()
}

/// Gate IDs declared by bold ATR table rows, deduplicated in first-seen order.
pub fn atr_gates(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix('|') else {
            continue;
        };
        let Some(rest) = rest.trim().strip_prefix("**") else {
            continue;
        };
        let Some(rest) = rest.trim().strip_prefix("ATR-") else {
            continue;
        };
        let Some(end) = rest.find("**") else {
            continue;
        };
        let id = format!("ATR-{}", rest[..end].trim());
        if is_gate_id(&id) && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

fn front_id(text: &str) -> Option<String> {
    parse_frontmatter(text)
        .and_then(|front| get_str(&front, "id"))
        .filter(|id| !id.is_empty())
}

/// The `ATR-<digits>` prefix of an ATR file name.
fn atr_file_id(path: &str) -> Option<String> {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.strip_suffix(".md").unwrap_or(file);
    let rest = stem.strip_prefix("ATR-")?;
    let end = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    (end > 0).then(|| format!("ATR-{}", &rest[..end]))
}

/// An ATR id from frontmatter, else the file-name `ATR-<digits>` prefix.
pub fn atr_doc_id(path: &str, text: &str) -> Option<String> {
    front_id(text).or_else(|| atr_file_id(path))
}

/// An ATR's id and gates, or a one-line reason it cannot be trusted.
pub fn parse_atr_document(path: &str, text: &str) -> Result<(String, Vec<String>), String> {
    let front = front_id(text);
    let file = atr_file_id(path);
    if let (Some(id), Some(name)) = (&front, &file) {
        if id != name {
            return Err(format!("{path} id {id} differs from file name {name}"));
        }
    }
    let id = front.or(file).ok_or_else(|| format!("{path} has no id"))?;
    let gates = atr_gates(text);
    if gates.is_empty() {
        return Err(format!("{path} has no gates"));
    }
    Ok((id, gates))
}

fn push_unique(found: &mut Vec<String>, id: &str) {
    if !found.iter().any(|item| item == id) {
        found.push(id.to_string());
    }
}

/// Expand a range suffix into gate ids, or `None` when only the literal counts.
fn expand_range(
    text: &str,
    start: usize,
    letters: &str,
    digits: &str,
) -> Option<(usize, Vec<String>)> {
    let bytes = text.as_bytes();
    let mut pos = if text[start..].starts_with(" through ") {
        start + 9
    } else if text[start..].starts_with("..") {
        start + 2
    } else if bytes.get(start) == Some(&b'-') {
        start + 1
    } else {
        return None;
    };
    if text[pos..].starts_with("ATR-") {
        pos += 4;
    }
    let letters_at = pos;
    while pos < bytes.len() && bytes[pos].is_ascii_uppercase() {
        pos += 1;
    }
    let end_letters = &text[letters_at..pos];
    let digits_at = pos;
    while pos < bytes.len() && bytes[pos].is_ascii_digit() {
        pos += 1;
    }
    let end_digits = &text[digits_at..pos];
    if end_digits.is_empty()
        || bytes
            .get(pos)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
    {
        return None;
    }
    let id_letters = if end_letters.is_empty() {
        letters
    } else {
        end_letters
    };
    if id_letters != letters || end_digits.len() != digits.len() {
        return None;
    }
    let first: u64 = digits.parse().ok()?;
    let last: u64 = end_digits.parse().ok()?;
    if first > last || last - first > 50 {
        return None;
    }
    let width = digits.len();
    let ids = (first..=last)
        .map(|n| format!("ATR-{letters}{n:0width$}"))
        .collect();
    Some((pos, ids))
}

/// Gates cited by `test_atr_<letters><digits>` function names.
fn test_name_gates(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut found = Vec::new();
    for (start, _) in lower.match_indices("test_atr_") {
        let mut pos = start + 9;
        let letters_at = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_lowercase() {
            pos += 1;
        }
        if pos == letters_at {
            continue;
        }
        let digits_at = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        if pos == digits_at || bytes.get(pos).is_some_and(u8::is_ascii_alphanumeric) {
            continue;
        }
        let id = format!(
            "ATR-{}{}",
            lower[letters_at..digits_at].to_ascii_uppercase(),
            &lower[digits_at..pos]
        );
        push_unique(&mut found, &id);
    }
    found
}

/// Every gate cited by a test file: literals, valid ranges and test names.
pub fn gate_citations(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let joined = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    let mut found = Vec::new();
    let mut pos = 0;
    while let Some(rel) = text[pos..].find("ATR-") {
        let start = pos + rel;
        let mut end = start + 4;
        let letters_at = end;
        while end < bytes.len() && bytes[end].is_ascii_uppercase() {
            end += 1;
        }
        if end == letters_at {
            pos = start + 4;
            continue;
        }
        let digits_at = end;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end == digits_at {
            pos = start + 4;
            continue;
        }
        if start > 0 && joined(bytes[start - 1]) {
            pos = end;
            continue;
        }
        if bytes.get(end).is_some_and(|b| joined(*b) && *b != b'-') {
            pos = end;
            continue;
        }
        push_unique(&mut found, &text[start..end]);
        pos = expand_range(
            text,
            end,
            &text[letters_at..digits_at],
            &text[digits_at..end],
        )
        .map(|(next, ids)| {
            for id in ids {
                push_unique(&mut found, &id);
            }
            next
        })
        .unwrap_or(end);
    }
    for id in test_name_gates(text) {
        push_unique(&mut found, &id);
    }
    found
}

#[cfg(test)]
#[path = "atr_tests.rs"]
mod tests;
