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
        let Some(rest) = line.trim().strip_prefix("| **ATR-") else {
            continue;
        };
        let Some(end) = rest.find("**") else {
            continue;
        };
        let id = format!("ATR-{}", &rest[..end]);
        if is_gate_id(&id) && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// An ATR id from frontmatter, else the file-name `ATR-<digits>` prefix.
pub fn atr_doc_id(path: &str, text: &str) -> Option<String> {
    if let Some(front) = parse_frontmatter(text) {
        if let Some(id) = get_str(&front, "id").filter(|s| !s.is_empty()) {
            return Some(id);
        }
    }
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.strip_suffix(".md").unwrap_or(file);
    let rest = stem.strip_prefix("ATR-")?;
    let end = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    (end > 0).then(|| format!("ATR-{}", &rest[..end]))
}

/// Every bare `ATR-<letters><digits>` token in a test file.
pub fn gate_citations(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let joined = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    let mut found = Vec::new();
    for (start, _) in text.match_indices("ATR-") {
        let mut pos = start + 4;
        let letters = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_uppercase() {
            pos += 1;
        }
        if pos == letters {
            continue;
        }
        let digits = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        if pos == digits {
            continue;
        }
        if start > 0 && joined(bytes[start - 1]) {
            continue;
        }
        if pos < bytes.len() && joined(bytes[pos]) {
            continue;
        }
        let token = &text[start..pos];
        if !found.iter().any(|t| t == token) {
            found.push(token.to_string());
        }
    }
    found
}

#[cfg(test)]
#[path = "atr_tests.rs"]
mod tests;
