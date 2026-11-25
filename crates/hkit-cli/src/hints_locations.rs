//! Host-agnostic location extraction from PostToolUse tool outputs.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::{rel, renameable};
use serde_json::Value;
use std::path::Path;

/// Resolve Claude `filenames`/`content`, OpenCode `output`, and Pi `text` into
/// repo-relative renameable files with optional 1-based line numbers.
pub(crate) fn match_locations(repo: &Path, payload: &Value) -> Vec<(String, Option<u32>)> {
    let mut out = Vec::new();
    if let Some(response) = payload.get("tool_response") {
        if let Some(text) = response.as_str() {
            parse_output(repo, &mut out, text);
        }
        for name in response
            .get("filenames")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(name) = name.as_str() {
                push_location(repo, &mut out, name, None);
            }
        }
        if let Some(text) = response.get("content").and_then(Value::as_str) {
            parse_output(repo, &mut out, text);
        }
    }
    for key in ["content", "output", "text"] {
        if let Some(text) = payload.get(key).and_then(Value::as_str) {
            parse_output(repo, &mut out, text);
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    out.dedup();
    out
}

fn push_location(
    repo: &Path,
    out: &mut Vec<(String, Option<u32>)>,
    raw: &str,
    line: Option<u32>,
) -> Option<usize> {
    let raw = raw.trim().trim_matches(['"', '\'', '`']).replace('\\', "/");
    let path = Path::new(raw.trim_start_matches("./"));
    if !renameable(path) || (path.is_absolute() && path.strip_prefix(repo).is_err()) {
        return None;
    }
    let normalized = rel(repo, path);
    if let Some(pos) = out.iter().position(|(p, _)| p == &normalized) {
        if out[pos].1.is_none() {
            out[pos].1 = line;
        }
        Some(pos)
    } else {
        out.push((normalized, line));
        Some(out.len() - 1)
    }
}

fn parse_output(repo: &Path, out: &mut Vec<(String, Option<u32>)>, text: &str) {
    let mut last: Option<usize> = None;
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("file:").or_else(|| t.strip_prefix("File:")) {
            last = push_location(repo, out, rest.trim_end_matches(':'), None);
        } else if let Some(rest) = t.strip_prefix("Line ").or_else(|| t.strip_prefix("line ")) {
            let digits: String = rest
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let (Some(idx), Ok(n)) = (last, digits.parse::<u32>()) {
                if out[idx].1.is_none() {
                    out[idx].1 = Some(n);
                }
            }
        } else if t.ends_with(':') && !t.contains(char::is_whitespace) {
            if let Some(idx) = push_location(repo, out, t.trim_end_matches(':'), None) {
                last = Some(idx);
            }
        } else {
            for token in t.split_whitespace() {
                let (path, num) = split_path_line(token);
                if let Some(idx) = push_location(repo, out, path, num) {
                    if num.is_some() {
                        last = Some(idx);
                    }
                }
            }
        }
    }
}

fn split_path_line(token: &str) -> (&str, Option<u32>) {
    let t = token
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | ',' | '(' | ')' | '[' | ']'))
        .trim_end_matches(':');
    for (at, _) in t.match_indices(':') {
        let rest = &t[at + 1..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let boundary = rest.as_bytes().get(digits.len()) == Some(&b':');
        if !digits.is_empty() && (digits.len() == rest.len() || boundary) {
            if let Ok(line) = digits.parse::<u32>() {
                return (&t[..at], Some(line));
            }
        }
    }
    (t, None)
}
